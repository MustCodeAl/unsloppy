//! Schema definition, initialization, repository DB path resolution, and typed row decoders.

use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use turso::{Connection, Row, Value};
use unsloppy_schema::config::env_flag;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{Lang, Layer, Severity};

use crate::StoreError;

/// Schema kind identifier stamped in `meta(key = 'kind')`.
pub const SCHEMA_KIND: &str = "unsloppy-store";

/// Current schema version stamped in `meta(key = 'version')`.
pub const SCHEMA_VERSION: i64 = 2;

/// Maximum number of recent verification runs retained per repository store.
pub const MAX_RETAINED_RUNS: usize = 50;

const META_TABLE_DDL: &str =
    "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);";

const SCHEMA_DDL: &str = "
CREATE TABLE IF NOT EXISTS runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    created_at TEXT NOT NULL,
    scope TEXT NOT NULL,
    verdict TEXT NOT NULL,
    score INTEGER NOT NULL,
    errors INTEGER NOT NULL,
    warnings INTEGER NOT NULL,
    waived INTEGER NOT NULL,
    files_scanned INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    git_sha TEXT,
    tainted INTEGER NOT NULL,
    receipt_json TEXT
);
CREATE TABLE IF NOT EXISTS findings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    run_id INTEGER NOT NULL,
    rule_id TEXT NOT NULL,
    lang TEXT NOT NULL,
    layer TEXT NOT NULL,
    severity TEXT NOT NULL,
    file TEXT NOT NULL,
    line INTEGER NOT NULL,
    what TEXT NOT NULL,
    why TEXT NOT NULL,
    fix TEXT NOT NULL,
    snippet TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_findings_run_rule ON findings (run_id, rule_id);
CREATE INDEX IF NOT EXISTS idx_findings_run_file ON findings (run_id, file);
CREATE INDEX IF NOT EXISTS idx_findings_run_sev ON findings (run_id, severity);
CREATE TABLE IF NOT EXISTS companion_cache (
    tool TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL,
    findings_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
";

const V2_CACHE_TABLES_DDL: &str = "
CREATE TABLE IF NOT EXISTS file_scan_cache (
    bucket TEXT NOT NULL,
    rel_path TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (bucket, rel_path)
);
CREATE TABLE IF NOT EXISTS tool_probe_cache (
    tool TEXT PRIMARY KEY,
    binary_fingerprint TEXT NOT NULL,
    version_text TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
";

/// Returns the per-repository Turso database file path outside the repository working tree.
///
/// Resolves base directory via `$XDG_CACHE_HOME`, falling back to `dirs::cache_dir()`,
/// and finally [`std::env::temp_dir`]. The database file is stored at
/// `<base>/unsloppy/store/<fnv1a_64_hex(canonical_root)>.db`.
#[must_use]
pub fn repo_db_path(root: &Path) -> PathBuf {
    let canonical = match std::fs::canonicalize(root) {
        Ok(path) => path,
        Err(err) if err.kind() == ErrorKind::NotFound => root.to_path_buf(),
        Err(err) => {
            debug_store_io(root, &err);
            root.to_path_buf()
        }
    };
    let repo_key = fnv1a_64_hex(canonical.to_string_lossy().as_bytes());
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::cache_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("unsloppy")
        .join("store")
        .join(format!("{repo_key}.db"))
}

/// Controls whether `PRAGMA journal_mode = WAL` is requested when configuring a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JournalWalMode {
    /// Enable WAL journal mode for persistent file-backed stores.
    Enable,
    /// Skip WAL mode (for ephemeral in-memory stores or already-initialized databases).
    Skip,
}

/// Applies WAL and low-latency durability/temp-storage PRAGMAs to a Turso connection.
pub(crate) async fn apply_connection_pragmas(
    conn: &Connection,
    wal_mode: JournalWalMode,
) -> Result<(), StoreError> {
    if wal_mode == JournalWalMode::Enable {
        conn.pragma_update("journal_mode", "WAL").await?;
    }
    conn.pragma_update("synchronous", "NORMAL").await?;
    conn.pragma_update("temp_store", "MEMORY").await?;
    Ok(())
}

/// Initializes a new store database or validates/migrates an existing store's `kind` and `version`.
pub(crate) async fn prepare_schema(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(META_TABLE_DDL).await?;
    match (
        meta_value(conn, "kind").await?,
        meta_value(conn, "version").await?,
    ) {
        (None, None) => {
            conn.execute_batch(SCHEMA_DDL).await?;
            conn.execute_batch(V2_CACHE_TABLES_DDL).await?;
            conn.execute(
                "INSERT OR IGNORE INTO meta (key, value) VALUES ('kind', ?1)",
                [SCHEMA_KIND],
            )
            .await?;
            conn.execute(
                "INSERT OR IGNORE INTO meta (key, value) VALUES ('version', ?1)",
                [SCHEMA_VERSION.to_string()],
            )
            .await?;
            verify_meta(conn).await
        }
        (Some(found), Some(stored)) => {
            let version = validate_meta_values(&found, &stored)?;
            if version < SCHEMA_VERSION {
                migrate_schema(conn, version).await?;
                verify_meta(conn).await?;
            }
            Ok(())
        }
        _ => Err(StoreError::SchemaMismatch {
            details: "store metadata table is incomplete (missing kind or version)".to_owned(),
        }),
    }
}

async fn migrate_schema(conn: &Connection, from_version: i64) -> Result<(), StoreError> {
    if from_version == 1 {
        conn.execute_batch(V2_CACHE_TABLES_DDL).await?;
        conn.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'version'",
            [SCHEMA_VERSION.to_string()],
        )
        .await?;
        return Ok(());
    }
    Err(StoreError::SchemaMismatch {
        details: format!(
            "unsupported store schema migration from version {from_version} to {SCHEMA_VERSION}"
        ),
    })
}

async fn verify_meta(conn: &Connection) -> Result<(), StoreError> {
    match (
        meta_value(conn, "kind").await?,
        meta_value(conn, "version").await?,
    ) {
        (Some(found), Some(stored)) => {
            let _version = validate_meta_values(&found, &stored)?;
            Ok(())
        }
        _ => Err(StoreError::SchemaMismatch {
            details: "store metadata could not be verified after initialization".to_owned(),
        }),
    }
}

fn validate_meta_values(found: &str, stored: &str) -> Result<i64, StoreError> {
    if found != SCHEMA_KIND {
        return Err(StoreError::SchemaMismatch {
            details: format!("database kind is '{found}', expected '{SCHEMA_KIND}'"),
        });
    }
    let version = stored
        .parse::<i64>()
        .map_err(|source| StoreError::InvalidSchemaVersion {
            stored: stored.to_owned(),
            source,
        })?;
    if version < 1 {
        return Err(StoreError::SchemaMismatch {
            details: format!("database schema version {version} is invalid"),
        });
    }
    if version > SCHEMA_VERSION {
        return Err(StoreError::SchemaMismatch {
            details: format!(
                "database schema version {version} is newer than supported version {SCHEMA_VERSION}; upgrade unsloppy"
            ),
        });
    }
    Ok(version)
}

async fn meta_value(conn: &Connection, key: &str) -> Result<Option<String>, StoreError> {
    let mut rows = conn
        .query("SELECT value FROM meta WHERE key = ?1", [key])
        .await?;
    match rows.next().await? {
        Some(row) => Ok(Some(col_text(&row, 0)?)),
        None => Ok(None),
    }
}

/// Formats the current UTC timestamp as `YYYY-MM-DDTHH:MM:SSZ`.
pub(crate) fn now_utc_iso8601() -> String {
    Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

pub(crate) fn usize_to_i64(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn u64_to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn opt_text_value(value: Option<&str>) -> Value {
    match value {
        Some(text) => Value::Text(text.to_owned()),
        None => Value::Null,
    }
}

pub(crate) fn col_text(row: &Row, idx: usize) -> Result<String, StoreError> {
    match row.get_value(idx)? {
        Value::Text(text) => Ok(text),
        other => Err(unexpected_value(idx, "text", &other)),
    }
}

pub(crate) fn col_optional_text(row: &Row, idx: usize) -> Result<Option<String>, StoreError> {
    match row.get_value(idx)? {
        Value::Null => Ok(None),
        Value::Text(text) => Ok(Some(text)),
        other => Err(unexpected_value(idx, "text or null", &other)),
    }
}

pub(crate) fn col_i64(row: &Row, idx: usize) -> Result<i64, StoreError> {
    match row.get_value(idx)? {
        Value::Integer(n) => Ok(n),
        other => Err(unexpected_value(idx, "integer", &other)),
    }
}

pub(crate) fn col_usize(row: &Row, idx: usize) -> Result<usize, StoreError> {
    let raw = col_i64(row, idx)?;
    usize::try_from(raw).map_err(|source| StoreError::IntRange {
        column: idx,
        value: raw,
        target_type: "usize",
        source,
    })
}

pub(crate) fn col_u32(row: &Row, idx: usize) -> Result<u32, StoreError> {
    let raw = col_i64(row, idx)?;
    u32::try_from(raw).map_err(|source| StoreError::IntRange {
        column: idx,
        value: raw,
        target_type: "u32",
        source,
    })
}

pub(crate) fn col_u64(row: &Row, idx: usize) -> Result<u64, StoreError> {
    let raw = col_i64(row, idx)?;
    u64::try_from(raw).map_err(|source| StoreError::IntRange {
        column: idx,
        value: raw,
        target_type: "u64",
        source,
    })
}

pub(crate) fn col_flag(row: &Row, idx: usize) -> Result<bool, StoreError> {
    match col_i64(row, idx)? {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(StoreError::CorruptRow {
            column: idx,
            details: format!("expected 0 or 1 for boolean column, found {other}"),
        }),
    }
}

pub(crate) fn parse_lang(raw: &str, column: usize) -> Result<Lang, StoreError> {
    Lang::parse(raw).ok_or_else(|| StoreError::CorruptRow {
        column,
        details: format!("unknown language value '{raw}'"),
    })
}

pub(crate) fn parse_layer(raw: &str, column: usize) -> Result<Layer, StoreError> {
    match raw {
        "D0-static" => Ok(Layer::StaticD0),
        "D1-build" => Ok(Layer::BuildD1),
        "D2-runtime" => Ok(Layer::RuntimeD2),
        "A1-ai" => Ok(Layer::AiAuditA1),
        _ => Err(StoreError::CorruptRow {
            column,
            details: format!("unknown layer value '{raw}'"),
        }),
    }
}

pub(crate) fn parse_severity(raw: &str, column: usize) -> Result<Severity, StoreError> {
    match raw {
        "error" => Ok(Severity::Error),
        "warning" => Ok(Severity::Warning),
        _ => Err(StoreError::CorruptRow {
            column,
            details: format!("unknown severity value '{raw}'"),
        }),
    }
}

fn unexpected_value(column: usize, expected: &str, found: &Value) -> StoreError {
    let observed = match found {
        Value::Null => "null",
        Value::Integer(_) => "integer",
        Value::Real(_) => "real",
        Value::Text(_) => "text",
        Value::Blob(_) => "blob",
    };
    StoreError::CorruptRow {
        column,
        details: format!("expected {expected}, found {observed}"),
    }
}

fn debug_store_io(path: &Path, err: &std::io::Error) {
    if env_flag("DEBUG_STORE") {
        let mut stderr = std::io::stderr().lock();
        if stderr
            .write_all(
                format!(
                    "unsloppy-store: canonicalize('{}') failed ({err}); falling back to input path\n",
                    path.display()
                )
                .as_bytes(),
            )
            .is_err()
        {
            // Ignore secondary stderr write errors while logging optional diagnostics.
        }
    }
}

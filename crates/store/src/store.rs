//! Async embedded Turso SQL store implementation.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use turso::transaction::TransactionBehavior;
use turso::{Builder, Connection, Database, Row, Rows, Value};
use unsloppy_schema::types::{AuditSummary, Finding, Status, VerificationReceipt};

use crate::pool::{get_pooled_db, insert_pooled_db};
use crate::schema::{
    JournalWalMode, MAX_RETAINED_RUNS, apply_connection_pragmas, col_flag, col_i64,
    col_optional_text, col_text, col_u32, col_u64, col_usize, now_utc_iso8601, opt_text_value,
    parse_lang, parse_layer, parse_severity, prepare_schema, u64_to_i64, usize_to_i64,
};
use crate::{StoreError, repo_db_path};

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Summary record of a persisted `check` or `gate` verification run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredRun {
    /// Monotonic SQLite row identifier.
    pub id: i64,
    /// UTC ISO-8601 timestamp (`YYYY-MM-DDTHH:MM:SSZ`).
    pub created_at: String,
    /// Run scope label (for example `"full"`, `"changed"`, or `"gate"`).
    pub scope: String,
    /// Outcome verdict (`"pass"`, `"fail"`, or `"degraded"`).
    pub verdict: String,
    /// Audit health score from `0` to `100`.
    pub score: u32,
    /// Active error count.
    pub errors: usize,
    /// Active warning count.
    pub warnings: usize,
    /// Waived findings count.
    pub waived: usize,
    /// Number of scanned files.
    pub files_scanned: usize,
    /// Elapsed execution duration in milliseconds.
    pub duration_ms: u64,
    /// Optional git HEAD commit SHA.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git_sha: Option<String>,
    /// True if verification was weakened (waivers, skipped steps, missing tools, dirty tree).
    pub tainted: bool,
    /// Optional serialized [`VerificationReceipt`] JSON (populated for gate runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_json: Option<String>,
}

/// Async embedded Turso SQL store for verification runs, indexed findings, and companion caches.
///
/// Cloning is cheap and shares the underlying [`Database`] handle. Each operation opens its own
/// connection with a 5-second busy timeout so concurrent readers and writers serialize safely.
#[derive(Debug, Clone)]
pub struct UnsloppyStore {
    db: Database,
}

impl UnsloppyStore {
    /// Opens (creating if absent) the per-repository store database at [`repo_db_path`].
    ///
    /// # Errors
    /// Returns [`StoreError`] if the cache directory cannot be created, the path is not valid
    /// UTF-8, the database cannot be opened, or the existing schema does not match.
    pub async fn open_for_repo(root: &Path) -> Result<Self, StoreError> {
        let path = repo_db_path(root);
        if let Some(db) = get_pooled_db(&path).await {
            return Ok(Self { db });
        }
        let store = Self::open_file(&path).await?;
        insert_pooled_db(path, store.db.clone()).await;
        Ok(store)
    }

    /// Opens (creating if absent) a Turso store database at `path`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the parent directory cannot be created, `path` is not valid
    /// UTF-8, Turso fails to open the file, or the existing schema is incompatible.
    pub async fn open_file(path: &Path) -> Result<Self, StoreError> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            tokio::fs::create_dir_all(parent).await?;
        }
        let path_str = path.to_str().ok_or_else(|| StoreError::InvalidPath {
            path: path.to_path_buf(),
        })?;
        let db = Builder::new_local(path_str).build().await?;
        Self::init(db, JournalWalMode::Enable).await
    }

    /// Opens an ephemeral in-memory Turso store discarded when all handles are dropped.
    ///
    /// # Errors
    /// Returns [`StoreError`] if Turso fails to initialize the in-memory database or schema.
    pub async fn open_memory() -> Result<Self, StoreError> {
        let db = Builder::new_local(":memory:").build().await?;
        Self::init(db, JournalWalMode::Skip).await
    }

    async fn init(db: Database, wal_mode: JournalWalMode) -> Result<Self, StoreError> {
        let store = Self { db };
        let conn = store.connect()?;
        prepare_schema(&conn).await?;
        apply_connection_pragmas(&conn, wal_mode).await?;
        Ok(store)
    }

    pub(crate) fn connect(&self) -> Result<Connection, StoreError> {
        let conn = self.db.connect()?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        Ok(conn)
    }

    pub(crate) async fn connect_configured(&self) -> Result<Connection, StoreError> {
        let conn = self.connect()?;
        apply_connection_pragmas(&conn, JournalWalMode::Skip).await?;
        Ok(conn)
    }

    /// Persists a `check` run together with its findings and prunes runs beyond the latest 50.
    ///
    /// Returns the newly inserted run's SQLite row ID.
    ///
    /// # Errors
    /// Returns [`StoreError`] if starting or committing the transaction or inserting rows fails.
    pub async fn record_check_run(
        &self,
        scope: &str,
        summary: &AuditSummary,
        findings: &[Finding],
        git_sha: Option<&str>,
    ) -> Result<i64, StoreError> {
        let created_at = now_utc_iso8601();
        let verdict = if summary.errors > 0 {
            Status::Fail.as_str()
        } else {
            Status::Pass.as_str()
        };
        let tainted = i64::from(summary.waived_count > 0 || summary.stale_waivers > 0);

        let mut conn = self.connect_configured().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        tx.execute(
            "INSERT INTO runs (
                created_at, scope, verdict, score, errors, warnings, waived,
                files_scanned, duration_ms, git_sha, tainted, receipt_json
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            vec![
                Value::Text(created_at),
                Value::Text(scope.to_owned()),
                Value::Text(verdict.to_owned()),
                Value::Integer(i64::from(summary.score)),
                Value::Integer(usize_to_i64(summary.errors)),
                Value::Integer(usize_to_i64(summary.warnings)),
                Value::Integer(usize_to_i64(summary.waived_count)),
                Value::Integer(usize_to_i64(summary.files_scanned)),
                Value::Integer(u64_to_i64(summary.duration_ms)),
                opt_text_value(git_sha),
                Value::Integer(tainted),
                Value::Null,
            ],
        )
        .await?;
        let run_id = tx.last_insert_rowid();

        for finding in findings {
            tx.execute(
                "INSERT INTO findings (
                    run_id, rule_id, lang, layer, severity, file, line, what, why, fix, snippet
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                vec![
                    Value::Integer(run_id),
                    Value::Text(finding.rule_id.clone()),
                    Value::Text(finding.lang.as_str().to_owned()),
                    Value::Text(finding.layer.as_str().to_owned()),
                    Value::Text(finding.severity.as_str().to_owned()),
                    Value::Text(finding.file.clone()),
                    Value::Integer(usize_to_i64(finding.line)),
                    Value::Text(finding.what.clone()),
                    Value::Text(finding.why.clone()),
                    Value::Text(finding.fix.clone()),
                    Value::Text(finding.snippet.clone()),
                ],
            )
            .await?;
        }

        prune_old_runs(&tx, MAX_RETAINED_RUNS).await?;
        tx.commit().await?;
        Ok(run_id)
    }

    /// Persists a `gate` [`VerificationReceipt`] as a run entry and prunes runs beyond the latest 50.
    ///
    /// Returns the newly inserted run's SQLite row ID.
    ///
    /// # Errors
    /// Returns [`StoreError`] if serializing the receipt or writing to the database fails.
    pub async fn record_gate_receipt(
        &self,
        receipt: &VerificationReceipt,
    ) -> Result<i64, StoreError> {
        let receipt_json = serde_json::to_string(receipt)?;
        let created_at = if receipt.generated_at.trim().is_empty() {
            now_utc_iso8601()
        } else {
            receipt.generated_at.clone()
        };

        let mut conn = self.connect_configured().await?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .await?;
        tx.execute(
            "INSERT INTO runs (
                created_at, scope, verdict, score, errors, warnings, waived,
                files_scanned, duration_ms, git_sha, tainted, receipt_json
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            vec![
                Value::Text(created_at),
                Value::Text("gate".to_owned()),
                Value::Text(receipt.status.as_str().to_owned()),
                Value::Integer(i64::from(receipt.audit.score)),
                Value::Integer(usize_to_i64(receipt.audit.errors)),
                Value::Integer(usize_to_i64(receipt.audit.warnings)),
                Value::Integer(usize_to_i64(receipt.audit.waived_count)),
                Value::Integer(usize_to_i64(receipt.audit.files_scanned)),
                Value::Integer(u64_to_i64(receipt.audit.duration_ms)),
                opt_text_value(receipt.git_head.as_deref()),
                Value::Integer(i64::from(receipt.tainted)),
                Value::Text(receipt_json),
            ],
        )
        .await?;
        let run_id = tx.last_insert_rowid();
        prune_old_runs(&tx, MAX_RETAINED_RUNS).await?;
        tx.commit().await?;
        Ok(run_id)
    }

    /// Returns up to `limit` most recent verification runs, newest first.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying or decoding stored run rows fails.
    pub async fn recent_runs(&self, limit: usize) -> Result<Vec<StoredRun>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT id, created_at, scope, verdict, score, errors, warnings, waived,
                        files_scanned, duration_ms, git_sha, tainted, receipt_json
                 FROM runs
                 ORDER BY id DESC
                 LIMIT ?1",
                [usize_to_i64(limit)],
            )
            .await?;
        let mut out = Vec::new();
        while let Some(row) = rows.next().await? {
            out.push(decode_run_row(&row)?);
        }
        Ok(out)
    }

    /// Returns the raw serialized JSON of the most recent stored gate receipt, if any.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying or decoding the receipt column fails.
    pub async fn latest_gate_receipt_json(&self) -> Result<Option<String>, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT receipt_json FROM runs WHERE receipt_json IS NOT NULL ORDER BY id DESC LIMIT 1",
                (),
            )
            .await?;
        match rows.next().await? {
            Some(row) => col_optional_text(&row, 0),
            None => Ok(None),
        }
    }

    /// Returns indexed [`Finding`] rows from the latest check run, optionally filtered by exact
    /// `rule_filter` and/or `file_substr` substring match, capped at `limit`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying or decoding finding rows fails.
    pub async fn latest_findings(
        &self,
        rule_filter: Option<&str>,
        file_substr: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Finding>, StoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let conn = self.connect()?;
        let mut run_rows = conn
            .query(
                "SELECT id FROM runs WHERE receipt_json IS NULL ORDER BY id DESC LIMIT 1",
                (),
            )
            .await?;
        let Some(run_row) = run_rows.next().await? else {
            return Ok(Vec::new());
        };
        let run_id = col_i64(&run_row, 0)?;
        drop(run_rows);

        let rule = rule_filter.map(str::trim).filter(|s| !s.is_empty());
        let file_pat = file_substr.map(str::trim).filter(|s| !s.is_empty());

        let mut sql = String::from(
            "SELECT rule_id, lang, layer, severity, file, line, what, why, fix, snippet \
             FROM findings WHERE run_id = ?1",
        );
        let mut params = vec![Value::Integer(run_id)];
        if let Some(rule_id) = rule {
            params.push(Value::Text(rule_id.to_owned()));
            let _ = write!(sql, " AND rule_id = ?{}", params.len());
        }
        if let Some(substr) = file_pat {
            params.push(Value::Text(substr.to_owned()));
            let _ = write!(sql, " AND instr(file, ?{}) > 0", params.len());
        }
        params.push(Value::Integer(usize_to_i64(limit)));
        let _ = write!(sql, " ORDER BY id ASC LIMIT ?{}", params.len());

        let rows = conn.query(&sql, params).await?;
        collect_finding_rows(rows).await
    }

    /// Loads all cached companion tool entries keyed by tool name as `(fingerprint, findings)`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying the `companion_cache` table or parsing JSON fails.
    pub async fn load_companion_cache(
        &self,
    ) -> Result<BTreeMap<String, (String, Vec<Finding>)>, StoreError> {
        let conn = self.connect()?;
        let mut rows = conn
            .query(
                "SELECT tool, fingerprint, findings_json FROM companion_cache ORDER BY tool ASC",
                (),
            )
            .await?;
        let mut out = BTreeMap::new();
        while let Some(row) = rows.next().await? {
            let tool = col_text(&row, 0)?;
            let fingerprint = col_text(&row, 1)?;
            let findings_json = col_text(&row, 2)?;
            let findings: Vec<Finding> = serde_json::from_str(&findings_json)?;
            out.insert(tool, (fingerprint, findings));
        }
        Ok(out)
    }

    /// Atomically inserts or updates a single companion tool's cached fingerprint and findings.
    ///
    /// Uses SQL `INSERT ... ON CONFLICT(tool) DO UPDATE` so concurrent processes updating
    /// different tools never overwrite each other's entries.
    ///
    /// # Errors
    /// Returns [`StoreError`] if serializing `findings` or executing the SQL upsert fails.
    pub async fn upsert_companion_entry(
        &self,
        tool: &str,
        fingerprint: &str,
        findings: &[Finding],
    ) -> Result<(), StoreError> {
        let findings_json = serde_json::to_string(findings)?;
        let updated_at = now_utc_iso8601();
        let conn = self.connect_configured().await?;
        conn.execute(
            "INSERT INTO companion_cache (tool, fingerprint, findings_json, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(tool) DO UPDATE SET
                 fingerprint = excluded.fingerprint,
                 findings_json = excluded.findings_json,
                 updated_at = excluded.updated_at",
            vec![
                Value::Text(tool.to_owned()),
                Value::Text(fingerprint.to_owned()),
                Value::Text(findings_json),
                Value::Text(updated_at),
            ],
        )
        .await?;
        Ok(())
    }
}

async fn prune_old_runs(conn: &Connection, retain: usize) -> Result<(), StoreError> {
    let probe_limit = usize_to_i64(retain.saturating_add(1));
    let mut rows = conn
        .query(
            "SELECT id FROM runs ORDER BY id DESC LIMIT ?1",
            [probe_limit],
        )
        .await?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await? {
        ids.push(col_i64(&row, 0)?);
    }
    drop(rows);
    if let Some(&cutoff) = ids.get(retain) {
        conn.execute("DELETE FROM findings WHERE run_id <= ?1", [cutoff])
            .await?;
        conn.execute("DELETE FROM runs WHERE id <= ?1", [cutoff])
            .await?;
    }
    Ok(())
}

fn decode_run_row(row: &Row) -> Result<StoredRun, StoreError> {
    Ok(StoredRun {
        id: col_i64(row, 0)?,
        created_at: col_text(row, 1)?,
        scope: col_text(row, 2)?,
        verdict: col_text(row, 3)?,
        score: col_u32(row, 4)?,
        errors: col_usize(row, 5)?,
        warnings: col_usize(row, 6)?,
        waived: col_usize(row, 7)?,
        files_scanned: col_usize(row, 8)?,
        duration_ms: col_u64(row, 9)?,
        git_sha: col_optional_text(row, 10)?,
        tainted: col_flag(row, 11)?,
        receipt_json: col_optional_text(row, 12)?,
    })
}

pub(crate) async fn collect_finding_rows(mut rows: Rows) -> Result<Vec<Finding>, StoreError> {
    let mut findings = Vec::new();
    while let Some(row) = rows.next().await? {
        findings.push(decode_finding_row(&row)?);
    }
    Ok(findings)
}

pub(crate) fn decode_finding_row(row: &Row) -> Result<Finding, StoreError> {
    let lang_raw = col_text(row, 1)?;
    let layer_raw = col_text(row, 2)?;
    let sev_raw = col_text(row, 3)?;
    Ok(Finding {
        rule_id: col_text(row, 0)?,
        lang: parse_lang(&lang_raw, 1)?,
        layer: parse_layer(&layer_raw, 2)?,
        severity: parse_severity(&sev_raw, 3)?,
        file: col_text(row, 4)?,
        line: col_usize(row, 5)?,
        what: col_text(row, 6)?,
        why: col_text(row, 7)?,
        fix: col_text(row, 8)?,
        snippet: col_text(row, 9)?,
    })
}

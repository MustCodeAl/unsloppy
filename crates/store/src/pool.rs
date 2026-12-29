//! Process-wide pool of open Turso [`Database`] handles keyed by canonical database path.
//!
//! Avoids reopening Turso databases and re-running schema verification DDL repeatedly within a
//! single CLI invocation or long-lived MCP server while detecting external file deletion/replacement.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use turso::Database;
use unsloppy_schema::config::env_flag;

const MAX_POOLED_STORES: usize = 64;

struct PooledDatabase {
    #[cfg(unix)]
    file_id: Option<(u64, u64)>,
    db: Database,
}

static REPO_DB_POOL: OnceLock<Mutex<HashMap<PathBuf, PooledDatabase>>> = OnceLock::new();

fn log_pool_debug(op: &str, err: &dyn std::fmt::Display) {
    if env_flag("DEBUG_STORE") {
        let mut stderr = std::io::stderr().lock();
        if writeln!(stderr, "[unsloppy-store] pool {op} failed: {err}").is_err() {
            // Best-effort diagnostic logging only.
        }
    }
}

#[cfg(unix)]
async fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::io::ErrorKind;
    use std::os::unix::fs::MetadataExt;
    match tokio::fs::metadata(path).await {
        Ok(meta) => Some((meta.dev(), meta.ino())),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            log_pool_debug("metadata", &err);
            None
        }
    }
}

#[cfg(not(unix))]
async fn file_exists(path: &Path) -> bool {
    match tokio::fs::try_exists(path).await {
        Ok(exists) => exists,
        Err(err) => {
            log_pool_debug("try_exists", &err);
            false
        }
    }
}

fn pool() -> &'static Mutex<HashMap<PathBuf, PooledDatabase>> {
    REPO_DB_POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Returns a cloned pooled [`Database`] if `db_path` is already open and its on-disk inode is unchanged.
pub(crate) async fn get_pooled_db(db_path: &Path) -> Option<Database> {
    #[cfg(unix)]
    let current_id = file_identity(db_path).await;
    #[cfg(not(unix))]
    let exists = file_exists(db_path).await;

    let mut guard = match pool().lock() {
        Ok(guard) => guard,
        Err(err) => {
            log_pool_debug("lock", &err);
            return None;
        }
    };
    let entry = guard.get(db_path)?;
    #[cfg(unix)]
    let still_valid = entry.file_id.is_some() && current_id == entry.file_id;
    #[cfg(not(unix))]
    let still_valid = exists;

    if still_valid {
        return Some(entry.db.clone());
    }
    guard.remove(db_path);
    None
}

/// Caches an initialized [`Database`] for `db_path`, evicting if the pool cap is exceeded.
pub(crate) async fn insert_pooled_db(db_path: PathBuf, db: Database) {
    #[cfg(unix)]
    let file_id = file_identity(&db_path).await;

    let mut guard = match pool().lock() {
        Ok(guard) => guard,
        Err(err) => {
            log_pool_debug("lock", &err);
            return;
        }
    };
    if guard.len() >= MAX_POOLED_STORES && !guard.contains_key(&db_path) {
        guard.clear();
    }
    guard.insert(
        db_path,
        PooledDatabase {
            #[cfg(unix)]
            file_id,
            db,
        },
    );
}

//! Synchronous facade over [`UnsloppyStore`] that safely bridges both plain sync callers
//! and Tokio runtime contexts (`spawn_blocking`, multi-thread workers, and current-thread runtimes).

use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use tokio::runtime::{Handle, Runtime, RuntimeFlavor};
use unsloppy_schema::types::{AuditSummary, Finding, VerificationReceipt};

use crate::{StoreError, StoredRun, UnsloppyStore};

static SHARED_RUNTIME: OnceLock<Result<Runtime, Arc<std::io::Error>>> = OnceLock::new();

fn shared_runtime() -> Result<&'static Runtime, StoreError> {
    let entry = SHARED_RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("unsloppy-store")
            .enable_all()
            .build()
            .map_err(Arc::new)
    });
    match entry {
        Ok(rt) => Ok(rt),
        Err(source) => Err(StoreError::RuntimeInit {
            source: Arc::clone(source),
        }),
    }
}

fn block_on_sync<F, T>(future: F) -> Result<T, StoreError>
where
    F: Future<Output = Result<T, StoreError>> + Send,
    T: Send,
{
    match Handle::try_current() {
        Err(_) => shared_runtime()?.block_on(future),
        Ok(handle) if handle.runtime_flavor() == RuntimeFlavor::MultiThread => {
            tokio::task::block_in_place(|| handle.block_on(future))
        }
        Ok(_) => std::thread::scope(|scope| {
            match scope
                .spawn(move || shared_runtime()?.block_on(future))
                .join()
            {
                Ok(res) => res,
                Err(_panic_payload) => Err(StoreError::BridgePanicked),
            }
        }),
    }
}

/// Synchronous handle to [`UnsloppyStore`] safe to call from CLI commands, `std::thread::scope`
/// workers, and Tokio `spawn_blocking` tasks without panicking on nested runtime entry.
#[derive(Debug, Clone)]
pub struct SyncStore {
    inner: UnsloppyStore,
}

impl SyncStore {
    /// Opens (creating if absent) the per-repository Turso store database synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the database cannot be opened or the sync bridge runtime fails.
    pub fn open_for_repo(root: &Path) -> Result<Self, StoreError> {
        let inner = block_on_sync(UnsloppyStore::open_for_repo(root))?;
        Ok(Self { inner })
    }

    /// Opens (creating if absent) a Turso store database at `path` synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the database cannot be opened or the sync bridge runtime fails.
    pub fn open_file(path: &Path) -> Result<Self, StoreError> {
        let inner = block_on_sync(UnsloppyStore::open_file(path))?;
        Ok(Self { inner })
    }

    /// Opens an ephemeral in-memory Turso store synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if the database cannot be initialized or the sync bridge runtime fails.
    pub fn open_memory() -> Result<Self, StoreError> {
        let inner = block_on_sync(UnsloppyStore::open_memory())?;
        Ok(Self { inner })
    }

    /// Unwraps the underlying async [`UnsloppyStore`].
    #[must_use]
    pub fn into_async(self) -> UnsloppyStore {
        self.inner
    }

    /// Persists a `check` run and its findings synchronously, pruning runs beyond the latest 50.
    ///
    /// # Errors
    /// Returns [`StoreError`] if persisting the run fails.
    pub fn record_check_run(
        &self,
        scope: &str,
        summary: &AuditSummary,
        findings: &[Finding],
        git_sha: Option<&str>,
    ) -> Result<i64, StoreError> {
        block_on_sync(
            self.inner
                .record_check_run(scope, summary, findings, git_sha),
        )
    }

    /// Persists a `gate` [`VerificationReceipt`] synchronously, pruning runs beyond the latest 50.
    ///
    /// # Errors
    /// Returns [`StoreError`] if persisting the receipt fails.
    pub fn record_gate_receipt(&self, receipt: &VerificationReceipt) -> Result<i64, StoreError> {
        block_on_sync(self.inner.record_gate_receipt(receipt))
    }

    /// Returns up to `limit` most recent verification runs synchronously, newest first.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying stored runs fails.
    pub fn recent_runs(&self, limit: usize) -> Result<Vec<StoredRun>, StoreError> {
        block_on_sync(self.inner.recent_runs(limit))
    }

    /// Returns the raw JSON of the latest stored gate receipt synchronously, if any.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying the latest gate receipt fails.
    pub fn latest_gate_receipt_json(&self) -> Result<Option<String>, StoreError> {
        block_on_sync(self.inner.latest_gate_receipt_json())
    }

    /// Returns filtered findings from the latest check run synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying stored findings fails.
    pub fn latest_findings(
        &self,
        rule_filter: Option<&str>,
        file_substr: Option<&str>,
        limit: usize,
    ) -> Result<Vec<Finding>, StoreError> {
        block_on_sync(self.inner.latest_findings(rule_filter, file_substr, limit))
    }

    /// Loads all cached companion tool entries synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if loading or decoding the companion cache fails.
    pub fn load_companion_cache(
        &self,
    ) -> Result<BTreeMap<String, (String, Vec<Finding>)>, StoreError> {
        block_on_sync(self.inner.load_companion_cache())
    }

    /// Atomically inserts or updates a single companion tool's cache entry synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if serializing or upserting the entry fails.
    pub fn upsert_companion_entry(
        &self,
        tool: &str,
        fingerprint: &str,
        findings: &[Finding],
    ) -> Result<(), StoreError> {
        block_on_sync(
            self.inner
                .upsert_companion_entry(tool, fingerprint, findings),
        )
    }

    /// Atomically upserts multiple companion tool cache entries in one SQL transaction synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if serializing findings or committing the transaction fails.
    pub fn upsert_companion_entries(
        &self,
        entries: &[(&str, &str, &[Finding])],
    ) -> Result<(), StoreError> {
        block_on_sync(self.inner.upsert_companion_entries(entries))
    }

    /// Returns up to `limit` stored [`Finding`] rows for a specific `run_id` synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying or decoding stored findings fails.
    pub fn findings_for_run(&self, run_id: i64, limit: usize) -> Result<Vec<Finding>, StoreError> {
        block_on_sync(self.inner.findings_for_run(run_id, limit))
    }

    /// Loads cached per-file D0 scan entries for `bucket` synchronously as `rel_path -> (fingerprint, payload_json)`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying `file_scan_cache` fails.
    pub fn load_file_scan_cache(
        &self,
        bucket: &str,
    ) -> Result<BTreeMap<String, (String, String)>, StoreError> {
        block_on_sync(self.inner.load_file_scan_cache(bucket))
    }

    /// Atomically upserts `(rel_path, fingerprint, payload_json)` entries for `bucket` synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if executing or committing the SQL transaction fails.
    pub fn save_file_scan_entries(
        &self,
        bucket: &str,
        entries: &[(String, String, String)],
    ) -> Result<(), StoreError> {
        block_on_sync(self.inner.save_file_scan_entries(bucket, entries))
    }

    /// Removes stale cached entries for `bucket` whose paths are absent from `keep_paths` synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if pruning stale rows fails.
    pub fn prune_file_scan_cache(
        &self,
        bucket: &str,
        keep_paths: &BTreeSet<String>,
    ) -> Result<(), StoreError> {
        block_on_sync(self.inner.prune_file_scan_cache(bucket, keep_paths))
    }

    /// Loads all cached external tool provenance probes synchronously as `tool -> (binary_fingerprint, version_text)`.
    ///
    /// # Errors
    /// Returns [`StoreError`] if querying `tool_probe_cache` fails.
    pub fn load_tool_probe_cache(&self) -> Result<BTreeMap<String, (String, String)>, StoreError> {
        block_on_sync(self.inner.load_tool_probe_cache())
    }

    /// Atomically upserts `(tool, binary_fingerprint, version_text)` entries synchronously.
    ///
    /// # Errors
    /// Returns [`StoreError`] if executing or committing the SQL transaction fails.
    pub fn save_tool_probe_entries(
        &self,
        entries: &[(String, String, String)],
    ) -> Result<(), StoreError> {
        block_on_sync(self.inner.save_tool_probe_entries(entries))
    }
}

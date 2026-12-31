//! Shared cache policies, metadata stamps, fingerprinting, and pruning helpers for Turso D0 caches.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::config::env_flag;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_store::{SyncStore, repo_db_path};

/// Controls whether `run_check` reads and updates the Turso per-file D0 scan cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CachePolicy {
    /// Use the Turso cache unless `UNSLOPPY_NO_CACHE=1` is set or no repository cache anchor exists.
    #[default]
    Auto,
    /// Always bypass reading and writing `file_scan_cache` (used by `selftest` and cold checks).
    Disabled,
}

/// Controls whether full-repo scans prune deleted file paths from `file_scan_cache`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PrunePolicy {
    /// Leave existing entries untouched (used for `--changed`, `--lang`, and explicit `files` scans).
    KeepExisting,
    /// Remove cached entries for paths no longer present in the full repository scan.
    PruneDeleted,
}

/// Controls whether repository-level topology rules (`CORE_WIDE_DIRECTORY`, `CORE_BOUNDARY_DAG`) run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RepoLevelScope {
    /// Run repository-level rules alongside per-file rules.
    Run,
    /// Skip repository-level rules (used when scanning an explicit subset of exact `files`).
    Skip,
}

/// Per-file D0 cache statistics emitted on [`crate::runner::CheckReport`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheStats {
    /// True when Turso per-file caching was active for this run.
    pub enabled: bool,
    /// Number of per-file scan payloads served directly from `file_scan_cache`.
    pub file_hits: usize,
    /// Number of per-file scans that missed cache and were parsed fresh.
    pub file_misses: usize,
}

impl CacheStats {
    /// Accumulates hit and miss counts from another bucket into `self`.
    pub(crate) fn merge(&mut self, other: Self) {
        self.enabled |= other.enabled;
        self.file_hits = self.file_hits.saturating_add(other.file_hits);
        self.file_misses = self.file_misses.saturating_add(other.file_misses);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EnvNoCacheState {
    NotSet,
    Active,
}

/// Returns a fast `len:mtime_ns` metadata stamp for `path`, or `"missing"` if inaccessible.
#[must_use]
pub fn file_metadata_stamp(path: &Path) -> String {
    let Ok(meta) = fs::metadata(path) else {
        return "missing".to_string();
    };
    let len = meta.len();
    let nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0u128, |d| d.as_nanos());
    format!("{len}:{nanos}")
}

/// Returns a lazily cached `len:mtime_ns` metadata stamp for `file`, issuing at most one
/// `fs::metadata` syscall per discovered file across companion, core, tag, and pack caches.
#[must_use]
pub fn file_metadata_stamp_cached(file: &ScannedFile) -> &str {
    file.cached_meta_stamp
        .get_or_init(|| file_metadata_stamp(&file.abs_path))
        .as_str()
}

/// Returns `true` when Turso native D0 caching should be used for `root`.
#[must_use]
pub fn is_native_cache_enabled(root: &Path, policy: CachePolicy) -> bool {
    let env_state = if env_flag("NO_CACHE") {
        EnvNoCacheState::Active
    } else {
        EnvNoCacheState::NotSet
    };
    is_native_cache_enabled_with_env(root, policy, env_state)
}

pub(crate) fn is_native_cache_enabled_with_env(
    root: &Path,
    policy: CachePolicy,
    env_state: EnvNoCacheState,
) -> bool {
    if policy == CachePolicy::Disabled || env_state == EnvNoCacheState::Active {
        return false;
    }
    root.join(".git").exists()
        || root.join("unsloppy.toml").is_file()
        || repo_db_path(root).is_file()
}

/// Opens the per-repository Turso store for caching if caching is enabled and accessible.
#[must_use]
pub(crate) fn open_cache_store(root: &Path, policy: CachePolicy) -> Option<SyncStore> {
    if !is_native_cache_enabled(root, policy) {
        return None;
    }
    SyncStore::open_for_repo(root).ok()
}

/// Computes content-independent cache fingerprints from file metadata stamps and `engine_epoch`.
pub(crate) fn compute_file_fingerprints(
    files: &[&ScannedFile],
    engine_epoch: &str,
    salt: &str,
) -> Vec<String> {
    let build = |file: &&ScannedFile| {
        let stamp = file_metadata_stamp_cached(file);
        let raw = format!(
            "{engine_epoch}|{salt}|{}|{:?}|{}|{stamp}",
            file.rel_path, file.scope, file.is_manifest
        );
        fnv1a_64_hex(raw.as_bytes())
    };
    if files.len() >= 8 {
        files.par_iter().map(build).collect()
    } else {
        files.iter().map(build).collect()
    }
}

/// Removes cached entries in `bucket` whose relative paths are not present in `live_files`.
pub(crate) fn prune_stale_cache_entries(
    store: &SyncStore,
    bucket: &str,
    cached: &BTreeMap<String, (String, String)>,
    live_files: &[&ScannedFile],
) {
    if cached.is_empty() {
        return;
    }
    let keep_refs: BTreeSet<&str> = live_files.iter().map(|f| f.rel_path.as_str()).collect();
    if cached.keys().any(|k| !keep_refs.contains(k.as_str())) {
        let keep: BTreeSet<String> = keep_refs.into_iter().map(str::to_owned).collect();
        let _ = store.prune_file_scan_cache(bucket, &keep);
    }
}

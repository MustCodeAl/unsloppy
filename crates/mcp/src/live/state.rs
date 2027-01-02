//! Persistent in-memory live diagnostic workspace (`LiveWorkspace`) with virtual document
//! overlays, content-hash incremental buffer caching, and peer subscription tracking.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use rmcp::service::{Peer, RoleServer};
use unsloppy_engine::native_cache::file_metadata_stamp;
use unsloppy_engine::pack::LanguagePack;
use unsloppy_schema::config::load_repo_config;
use unsloppy_schema::types::RepoConfig;

use super::analyzer::{
    BufferDelta, LiveDiagnostic, analyze_buffer_in_memory, compute_config_hash, diff_diagnostics,
    hash_content, normalize_rel_path,
};
use super::params::BufferOverlayAction;

/// MCP resource URI exposing the live workspace diagnostic summary.
pub const LIVE_SUMMARY_URI: &str = "unsloppy://live/summary";

/// MCP resource URI prefix for per-file live diagnostics (`unsloppy://live/diagnostics/<path>`).
pub const LIVE_DIAGNOSTICS_URI_PREFIX: &str = "unsloppy://live/diagnostics/";

const MAX_BUFFER_CACHE_ENTRIES: usize = 512;

/// Unsaved draft buffer registered in memory without writing to disk.
#[derive(Debug, Clone)]
pub struct VirtualDocument {
    /// Repository-relative POSIX path.
    pub rel_path: String,
    /// Full UTF-8 buffer contents.
    pub content: String,
    /// FNV-1a-64 content hash.
    pub content_hash: String,
    /// Monotonic edit version counter.
    pub version: u64,
    /// Cached live diagnostics for this overlay under `config_hash`.
    pub diagnostics: Vec<LiveDiagnostic>,
    /// Config hash active when `diagnostics` was computed.
    pub config_hash: String,
}

#[derive(Debug, Clone)]
pub(crate) struct DiskCacheEntry {
    pub(crate) disk_stamp: String,
    pub(crate) content_hash: String,
    pub(crate) config_hash: String,
    pub(crate) diagnostics: Vec<LiveDiagnostic>,
}

#[derive(Debug, Default)]
pub(crate) struct RepoLiveState {
    pub(crate) config: RepoConfig,
    pub(crate) config_hash: String,
    pub(crate) config_stamp: String,
    pub(crate) overlays: BTreeMap<String, VirtualDocument>,
    pub(crate) disk_cache: BTreeMap<String, DiskCacheEntry>,
    pub(crate) buffer_cache: BTreeMap<String, Vec<LiveDiagnostic>>,
    pub(crate) cache_hits: u64,
    pub(crate) cache_misses: u64,
    pub(crate) reparsed_files: u64,
    pub(crate) last_refresh_ms: u64,
}

#[derive(Default)]
pub(crate) struct LiveWorkspaceInner {
    pub(crate) primary_root: Option<PathBuf>,
    pub(crate) repos: BTreeMap<PathBuf, RepoLiveState>,
    pub(crate) subscribed_uris: BTreeSet<String>,
    pub(crate) peer: Option<Peer<RoleServer>>,
}

/// Result returned by [`LiveWorkspace::check_buffer`].
#[derive(Debug, Clone)]
pub struct BufferCheckOutcome {
    pub path: String,
    pub overlay_active: bool,
    pub cache_hit: bool,
    pub elapsed_ms: u64,
    pub diagnostics: Vec<LiveDiagnostic>,
    pub delta: BufferDelta,
    pub changed_uris: Vec<String>,
}

/// Query filters passed to [`LiveWorkspace::query_diagnostics`].
#[derive(Debug, Clone, Default)]
pub struct LiveDiagnosticsQuery {
    pub path: Option<String>,
    pub line_start: Option<usize>,
    pub line_end: Option<usize>,
    pub severity: Option<String>,
    pub rule_id: Option<String>,
    pub changed_only: bool,
    pub max_diagnostics: usize,
}

/// Result returned by [`LiveWorkspace::query_diagnostics`].
#[derive(Debug, Clone)]
pub struct LiveDiagnosticsOutcome {
    pub total_diagnostics: usize,
    pub diagnostics: Vec<LiveDiagnostic>,
    pub errors: usize,
    pub warnings: usize,
    pub cache_hits: u64,
    pub reparsed_files: u64,
    pub dirty_overlays: Vec<String>,
    pub elapsed_ms: u64,
}

/// Summary of an incremental disk refresh pass.
#[derive(Debug, Clone, Default)]
pub struct IncrementalRefreshResult {
    pub cache_hits: u64,
    pub reparsed_files: u64,
    pub changed_paths: Vec<String>,
    pub elapsed_ms: u64,
}

/// Errors returned by [`LiveWorkspace`] incremental buffer and workspace operations.
#[derive(Debug, thiserror::Error)]
pub enum LiveWorkspaceError {
    /// `unsloppy.toml` or layered repository configuration failed to load.
    #[error("invalid repository config: {0}")]
    Config(#[from] unsloppy_schema::config::ConfigError),
    /// Filesystem I/O failed while reading or canonicalizing a path.
    #[error("I/O error for '{path}': {source}")]
    Io {
        /// Path associated with the failing I/O call.
        path: String,
        /// Underlying OS error.
        #[source]
        source: std::io::Error,
    },
    /// Internal workspace lock was poisoned by a panicked worker.
    #[error("live workspace lock poisoned")]
    LockPoisoned,
}

/// Thread-safe, persistent in-memory live diagnostic workspace shared across MCP tool calls,
/// MCP resources, and the background file watcher.
#[derive(Clone, Default)]
pub struct LiveWorkspace {
    pub(crate) inner: Arc<RwLock<LiveWorkspaceInner>>,
}

impl std::fmt::Debug for LiveWorkspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.inner.read().map_or(0, |g| g.repos.len());
        f.debug_struct("LiveWorkspace")
            .field("tracked_repos", &count)
            .finish_non_exhaustive()
    }
}

impl LiveWorkspace {
    /// Creates an empty live workspace.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Stores the active MCP server peer so background updates can push `notifications/resources/updated`.
    pub fn register_peer(&self, peer: Peer<RoleServer>) {
        if let Ok(mut guard) = self.inner.write() {
            guard.peer = Some(peer);
        }
    }

    /// Returns a cloned MCP server peer handle if one has been registered.
    #[must_use]
    pub fn peer(&self) -> Option<Peer<RoleServer>> {
        self.inner.read().ok().and_then(|g| g.peer.clone())
    }

    /// Records a client subscription for `uri`.
    pub fn subscribe(&self, uri: String) {
        if let Ok(mut guard) = self.inner.write() {
            guard.subscribed_uris.insert(uri);
        }
    }

    /// Removes a client subscription for `uri`.
    pub fn unsubscribe(&self, uri: &str) {
        if let Ok(mut guard) = self.inner.write() {
            guard.subscribed_uris.remove(uri);
        }
    }

    /// Returns all currently subscribed live resource URIs.
    #[must_use]
    pub fn subscribed_uris(&self) -> Vec<String> {
        self.inner.read().map_or_else(
            |_| Vec::new(),
            |g| g.subscribed_uris.iter().map(String::from).collect(),
        )
    }

    /// Returns subscribed URIs that intersect `candidate_uris`.
    #[must_use]
    pub fn filter_subscribed(&self, candidate_uris: &[String]) -> Vec<String> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        candidate_uris
            .iter()
            .filter(|uri| guard.subscribed_uris.contains(uri.as_str()))
            .map(String::from)
            .collect()
    }

    /// Evaluates an unsaved draft buffer completely in memory, updates/closes its virtual overlay,
    /// and returns diagnostics plus delta against the last saved on-disk version.
    ///
    /// # Errors
    /// Returns [`LiveWorkspaceError`] if `unsloppy.toml` is malformed, root canonicalization fails,
    /// or the workspace lock is poisoned.
    pub fn check_buffer(
        &self,
        root: &Path,
        rel_path: &str,
        content: &str,
        action: BufferOverlayAction,
        packs: &[&dyn LanguagePack],
    ) -> Result<BufferCheckOutcome, LiveWorkspaceError> {
        let start = Instant::now();
        let canonical_root = canonicalize_root(root)?;
        let normalized = normalize_rel_path(&canonical_root, rel_path);
        let (config, config_hash, config_stamp) = load_fresh_config(&canonical_root)?;

        let disk_diags = self.load_or_analyze_disk_file(
            &canonical_root,
            &normalized,
            &config,
            &config_hash,
            &config_stamp,
            packs,
        )?;

        let content_hash = hash_content(content);
        let cache_key = format!("{normalized}\0{content_hash}\0{config_hash}");
        let cached_hit = self.inner.read().ok().and_then(|g| {
            g.repos
                .get(&canonical_root)?
                .buffer_cache
                .get(&cache_key)
                .map(|diags| diags.to_vec())
        });

        let (buffer_diags, cache_hit) = match cached_hit {
            Some(hit) => (hit, true),
            None => {
                let analyzed =
                    analyze_buffer_in_memory(&canonical_root, &normalized, content, &config, packs);
                (analyzed.diagnostics, false)
            }
        };

        let delta = diff_diagnostics(&disk_diags, &buffer_diags);
        let (overlay_active, changed_uris) = self.commit_buffer_state(
            canonical_root,
            CommitBufferInput {
                normalized: normalized.as_str(),
                content,
                content_hash,
                config,
                config_hash,
                config_stamp,
                cache_key,
                cache_hit,
                buffer_diags: &buffer_diags,
                action,
            },
        )?;

        let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(BufferCheckOutcome {
            path: normalized,
            overlay_active,
            cache_hit,
            elapsed_ms,
            diagnostics: buffer_diags,
            delta,
            changed_uris,
        })
    }

    fn commit_buffer_state(
        &self,
        canonical_root: PathBuf,
        input: CommitBufferInput<'_>,
    ) -> Result<(bool, Vec<String>), LiveWorkspaceError> {
        let mut guard = self
            .inner
            .write()
            .map_err(|_| LiveWorkspaceError::LockPoisoned)?;
        let repo = primary_repo_mut(&mut guard, canonical_root)?;
        repo.config = input.config;
        repo.config_hash = String::from(input.config_hash.as_str());
        repo.config_stamp = input.config_stamp;

        if input.cache_hit {
            repo.cache_hits = repo.cache_hits.saturating_add(1);
        } else {
            repo.cache_misses = repo.cache_misses.saturating_add(1);
            repo.reparsed_files = repo.reparsed_files.saturating_add(1);
            if repo.buffer_cache.len() >= MAX_BUFFER_CACHE_ENTRIES {
                repo.buffer_cache.clear();
            }
            repo.buffer_cache
                .insert(input.cache_key, input.buffer_diags.to_vec());
        }

        let diags_changed = repo
            .overlays
            .get(input.normalized)
            .map(|doc| doc.diagnostics.as_slice())
            .or_else(|| {
                repo.disk_cache
                    .get(input.normalized)
                    .map(|entry| entry.diagnostics.as_slice())
            })
            != Some(input.buffer_diags);

        let overlay_active = match input.action {
            BufferOverlayAction::Open | BufferOverlayAction::Change => {
                let next_ver = repo
                    .overlays
                    .get(input.normalized)
                    .map_or(1, |doc| doc.version.saturating_add(1));
                repo.overlays.insert(
                    input.normalized.to_owned(),
                    VirtualDocument {
                        rel_path: input.normalized.to_owned(),
                        content: input.content.to_owned(),
                        content_hash: input.content_hash,
                        version: next_ver,
                        diagnostics: input.buffer_diags.to_vec(),
                        config_hash: input.config_hash,
                    },
                );
                true
            }
            BufferOverlayAction::Save | BufferOverlayAction::Close => {
                repo.overlays.remove(input.normalized);
                false
            }
        };

        let mut changed_uris = Vec::new();
        if diags_changed {
            changed_uris.push(LIVE_SUMMARY_URI.to_string());
            changed_uris.push(format!("{LIVE_DIAGNOSTICS_URI_PREFIX}{}", input.normalized));
        }
        Ok((overlay_active, changed_uris))
    }

    fn load_or_analyze_disk_file(
        &self,
        canonical_root: &Path,
        rel_path: &str,
        config: &RepoConfig,
        config_hash: &str,
        config_stamp: &str,
        packs: &[&dyn LanguagePack],
    ) -> Result<Vec<LiveDiagnostic>, LiveWorkspaceError> {
        let abs_path = canonical_root.join(rel_path);
        if !abs_path.is_file() {
            return Ok(Vec::new());
        }
        let disk_stamp = file_metadata_stamp(&abs_path);
        if let Ok(guard) = self.inner.read()
            && let Some(repo) = guard.repos.get(canonical_root)
            && let Some(entry) = repo.disk_cache.get(rel_path)
            && entry.disk_stamp == disk_stamp
            && entry.config_hash == config_hash
        {
            return Ok(entry.diagnostics.to_vec());
        }

        let Ok(disk_text) = fs::read_to_string(&abs_path) else {
            return Ok(Vec::new());
        };
        let analyzed =
            analyze_buffer_in_memory(canonical_root, rel_path, &disk_text, config, packs);
        if let Ok(mut guard) = self.inner.write() {
            let repo = guard.repos.entry(canonical_root.to_path_buf()).or_default();
            repo.config_stamp = config_stamp.to_string();
            repo.disk_cache.insert(
                rel_path.to_string(),
                DiskCacheEntry {
                    disk_stamp,
                    content_hash: analyzed.content_hash,
                    config_hash: analyzed.config_hash,
                    diagnostics: analyzed.diagnostics.to_vec(),
                },
            );
        }
        Ok(analyzed.diagnostics)
    }
}

struct CommitBufferInput<'a> {
    normalized: &'a str,
    content: &'a str,
    content_hash: String,
    config: RepoConfig,
    config_hash: String,
    config_stamp: String,
    cache_key: String,
    cache_hit: bool,
    buffer_diags: &'a [LiveDiagnostic],
    action: BufferOverlayAction,
}

pub(crate) fn primary_repo_mut(
    inner: &mut LiveWorkspaceInner,
    canonical_root: PathBuf,
) -> Result<&mut RepoLiveState, LiveWorkspaceError> {
    inner.primary_root = Some(canonical_root.clone());
    Ok(inner.repos.entry(canonical_root).or_default())
}

pub(crate) fn canonicalize_root(root: &Path) -> Result<PathBuf, LiveWorkspaceError> {
    match fs::canonicalize(root) {
        Ok(resolved) => Ok(resolved),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(root.to_path_buf()),
        Err(source) => Err(LiveWorkspaceError::Io {
            path: root.display().to_string(),
            source,
        }),
    }
}

pub(crate) fn load_fresh_config(
    root: &Path,
) -> Result<(RepoConfig, String, String), LiveWorkspaceError> {
    let config = load_repo_config(root)?;
    let config_hash = compute_config_hash(&config);
    let config_stamp = file_metadata_stamp(&root.join("unsloppy.toml"));
    Ok((config, config_hash, config_stamp))
}

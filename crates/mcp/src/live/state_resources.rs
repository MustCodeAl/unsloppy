//! Live MCP resource projection (`unsloppy://live/summary`, `unsloppy://live/diagnostics/<path>`)
//! and watcher status reporting for [`super::state::LiveWorkspace`].

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use super::state::{
    LIVE_DIAGNOSTICS_URI_PREFIX, LIVE_SUMMARY_URI, LiveWorkspace, LiveWorkspaceError,
    RepoLiveState, canonicalize_root,
};
use super::state_refresh::collect_effective_diagnostics;

fn effective_error_warning_counts(repo: &RepoLiveState) -> (usize, usize) {
    let effective = collect_effective_diagnostics(repo);
    let errors = effective.iter().filter(|d| d.is_error()).count();
    let warnings = effective.len().saturating_sub(errors);
    (errors, warnings)
}

/// Whether the background live diagnostic file watcher is currently active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchState {
    Watching,
    Stopped,
}

impl LiveWorkspace {
    /// Lists per-file resource entries `(rel_path, uri, diagnostic_count, is_overlay)` for `resources/list`.
    #[must_use]
    pub fn list_file_resources(&self) -> Vec<(String, String, usize, bool)> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let Some(root) = guard
            .primary_root
            .as_ref()
            .or_else(|| guard.repos.keys().next())
        else {
            return Vec::new();
        };
        let Some(repo) = guard.repos.get(root) else {
            return Vec::new();
        };

        let mut paths: BTreeSet<&str> = BTreeSet::new();
        for key in repo.disk_cache.keys() {
            paths.insert(key.as_str());
        }
        for key in repo.overlays.keys() {
            paths.insert(key.as_str());
        }

        paths
            .into_iter()
            .map(|rel| {
                let is_overlay = repo.overlays.contains_key(rel);
                let count = repo.overlays.get(rel).map_or_else(
                    || repo.disk_cache.get(rel).map_or(0, |e| e.diagnostics.len()),
                    |doc| doc.diagnostics.len(),
                );
                (
                    rel.to_string(),
                    format!("{LIVE_DIAGNOSTICS_URI_PREFIX}{rel}"),
                    count,
                    is_overlay,
                )
            })
            .collect()
    }

    /// Renders `unsloppy://live/summary` JSON payload.
    #[must_use]
    pub fn summary_resource_json(&self) -> Value {
        let Ok(guard) = self.inner.read() else {
            return json!({ "workspaces": [] });
        };
        let workspaces: Vec<Value> = guard
            .repos
            .iter()
            .map(|(root, repo)| {
                let (errors, warnings) = effective_error_warning_counts(repo);
                json!({
                    "root": root.display().to_string(),
                    "warm_files": repo.disk_cache.len(),
                    "dirty_overlays": repo.overlays.keys().cloned().collect::<Vec<_>>(),
                    "errors": errors,
                    "warnings": warnings,
                    "cache_hits": repo.cache_hits,
                    "cache_misses": repo.cache_misses,
                    "last_refresh_ms": repo.last_refresh_ms,
                })
            })
            .collect();
        json!({
            "uri": LIVE_SUMMARY_URI,
            "primary_root": guard.primary_root.as_ref().map(|p| p.display().to_string()),
            "subscribed_resources": guard.subscribed_uris.iter().cloned().collect::<Vec<_>>(),
            "workspaces": workspaces,
        })
    }

    /// Renders `unsloppy://live/diagnostics/<rel_path>` JSON payload if tracked in any workspace.
    #[must_use]
    pub fn file_resource_json(&self, rel_path: &str) -> Option<Value> {
        let normalized = rel_path
            .trim()
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_string();
        let guard = self.inner.read().ok()?;
        let root = guard
            .primary_root
            .as_ref()
            .or_else(|| guard.repos.keys().next())?;
        let repo = guard.repos.get(root)?;

        if let Some(overlay) = repo.overlays.get(&normalized) {
            return Some(json!({
                "uri": format!("{LIVE_DIAGNOSTICS_URI_PREFIX}{normalized}"),
                "root": root.display().to_string(),
                "path": normalized,
                "source": "virtual_overlay",
                "overlay_version": overlay.version,
                "content_hash": overlay.content_hash,
                "diagnostics": overlay.diagnostics,
            }));
        }
        if let Some(entry) = repo.disk_cache.get(&normalized) {
            return Some(json!({
                "uri": format!("{LIVE_DIAGNOSTICS_URI_PREFIX}{normalized}"),
                "root": root.display().to_string(),
                "path": normalized,
                "source": "disk_cache",
                "content_hash": entry.content_hash,
                "diagnostics": entry.diagnostics,
            }));
        }
        None
    }

    /// Renders status metrics for `unsloppy_live_watch`.
    ///
    /// # Errors
    /// Returns [`LiveWorkspaceError`] if root canonicalization fails.
    pub fn watch_status_json(
        &self,
        root: &Path,
        watch_state: WatchState,
        poll_interval_ms: u64,
    ) -> Result<Value, LiveWorkspaceError> {
        let watching = watch_state == WatchState::Watching;
        let canonical_root = canonicalize_root(root)?;
        let Ok(guard) = self.inner.read() else {
            return Ok(json!({ "watching": watching }));
        };
        let subscribed: Vec<String> = guard.subscribed_uris.iter().cloned().collect();
        let Some(repo) = guard.repos.get(&canonical_root) else {
            return Ok(json!({
                "watching": watching,
                "root": canonical_root.display().to_string(),
                "poll_interval_ms": poll_interval_ms,
                "watched_files": 0,
                "warm_cache_entries": 0,
                "dirty_overlays": [],
                "cache_hits": 0,
                "cache_misses": 0,
                "cache_hit_ratio": 0.0,
                "total_errors": 0,
                "total_warnings": 0,
                "last_refresh_ms": 0,
                "subscribed_resources": subscribed,
            }));
        };

        let (total_errors, total_warnings) = effective_error_warning_counts(repo);
        let total_lookups = repo.cache_hits.saturating_add(repo.cache_misses);
        let ratio = if total_lookups == 0 {
            0.0
        } else {
            let hits_f = f64::from(u32::try_from(repo.cache_hits).unwrap_or(u32::MAX));
            let total_f = f64::from(u32::try_from(total_lookups).unwrap_or(u32::MAX));
            ((hits_f / total_f) * 1000.0).round() / 1000.0
        };

        Ok(json!({
            "watching": watching,
            "root": canonical_root.display().to_string(),
            "poll_interval_ms": poll_interval_ms,
            "watched_files": repo.disk_cache.len(),
            "warm_cache_entries": repo.disk_cache.len() + repo.buffer_cache.len(),
            "dirty_overlays": repo.overlays.keys().cloned().collect::<Vec<_>>(),
            "cache_hits": repo.cache_hits,
            "cache_misses": repo.cache_misses,
            "cache_hit_ratio": ratio,
            "total_errors": total_errors,
            "total_warnings": total_warnings,
            "last_refresh_ms": repo.last_refresh_ms,
            "subscribed_resources": subscribed,
        }))
    }
}

//! Incremental disk-cache refresh and diagnostic query helpers for [`super::state::LiveWorkspace`].

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Instant;

use unsloppy_engine::native_cache::file_metadata_stamp;
use unsloppy_engine::pack::LanguagePack;
use unsloppy_scan::git_snapshot::{GitDiffMode, GitSnapshot};
use unsloppy_scan::walker::{discover_files, read_file_text};
use unsloppy_schema::types::RepoConfig;

use super::analyzer::{
    LiveDiagnostic, analyze_buffer_in_memory, hash_content, normalize_rel_path, sort_diagnostics,
};
use super::state::{
    DiskCacheEntry, IncrementalRefreshResult, LiveDiagnosticsOutcome, LiveDiagnosticsQuery,
    LiveWorkspace, LiveWorkspaceError, RepoLiveState, canonicalize_root, load_fresh_config,
    primary_repo_mut,
};

impl LiveWorkspace {
    /// Incrementally refreshes stale files in `root` (0 reparses for unchanged warm files)
    /// and returns filtered diagnostics combining warm disk cache and open virtual overlays.
    ///
    /// # Errors
    /// Returns [`LiveWorkspaceError`] if `unsloppy.toml` is malformed, root canonicalization fails,
    /// or the workspace lock is poisoned.
    pub fn query_diagnostics(
        &self,
        root: &Path,
        query: &LiveDiagnosticsQuery,
        packs: &[&dyn LanguagePack],
    ) -> Result<LiveDiagnosticsOutcome, LiveWorkspaceError> {
        let start = Instant::now();
        let canonical_root = canonicalize_root(root)?;
        let refresh = self.refresh_workspace_incremental(&canonical_root, packs)?;

        let changed_filter: Option<BTreeSet<String>> = if query.changed_only {
            let mut set = GitSnapshot::capture(&canonical_root, GitDiffMode::StatusOnly)
                .map_or_else(BTreeSet::new, |snap| snap.changed_files.all);
            if let Ok(guard) = self.inner.read()
                && let Some(repo) = guard.repos.get(&canonical_root)
            {
                for rel in repo.overlays.keys() {
                    set.insert(rel.to_owned());
                }
            }
            Some(set)
        } else {
            None
        };

        let guard = self
            .inner
            .read()
            .map_err(|_| LiveWorkspaceError::LockPoisoned)?;
        let Some(repo) = guard.repos.get(&canonical_root) else {
            return Ok(LiveDiagnosticsOutcome {
                total_diagnostics: 0,
                diagnostics: Vec::new(),
                errors: 0,
                warnings: 0,
                cache_hits: refresh.cache_hits,
                reparsed_files: refresh.reparsed_files,
                dirty_overlays: Vec::new(),
                elapsed_ms: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
            });
        };

        let mut merged = collect_effective_diagnostics(repo);
        apply_query_filters(&mut merged, query, changed_filter.as_ref());
        sort_diagnostics(&mut merged);

        let total_diagnostics = merged.len();
        let errors = merged.iter().filter(|d| d.is_error()).count();
        let warnings = total_diagnostics.saturating_sub(errors);
        let limit = if query.max_diagnostics == 0 {
            100
        } else {
            query.max_diagnostics
        };
        merged.truncate(limit);

        let dirty_overlays: Vec<String> = repo.overlays.keys().map(String::from).collect();
        let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        Ok(LiveDiagnosticsOutcome {
            total_diagnostics,
            diagnostics: merged,
            errors,
            warnings,
            cache_hits: refresh.cache_hits,
            reparsed_files: refresh.reparsed_files,
            dirty_overlays,
            elapsed_ms,
        })
    }

    /// Incrementally updates cached disk diagnostics for `root`, reparsing ONLY files whose
    /// `len:mtime_ns` stamp or `RepoConfig` hash changed.
    ///
    /// # Errors
    /// Returns [`LiveWorkspaceError`] if `unsloppy.toml` is malformed, root canonicalization fails,
    /// or the workspace lock is poisoned.
    pub fn refresh_workspace_incremental(
        &self,
        root: &Path,
        packs: &[&dyn LanguagePack],
    ) -> Result<IncrementalRefreshResult, LiveWorkspaceError> {
        let start = Instant::now();
        let canonical_root = canonicalize_root(root)?;
        let (config, config_hash, config_stamp) = load_fresh_config(&canonical_root)?;
        let discovered = discover_files(&canonical_root, &config);

        let existing_entries: BTreeMap<String, DiskCacheEntry> = {
            let guard = self
                .inner
                .read()
                .map_err(|_| LiveWorkspaceError::LockPoisoned)?;
            guard
                .repos
                .get(&canonical_root)
                .map(|r| r.disk_cache.clone())
                .unwrap_or_default()
        };

        let mut next_cache: BTreeMap<String, DiskCacheEntry> = BTreeMap::new();
        let mut cache_hits = 0u64;
        let mut reparsed_files = 0u64;
        let mut changed_paths = Vec::new();

        for file in &discovered {
            let stamp = file_metadata_stamp(&file.abs_path);
            let rel = file.rel_path.as_str();
            if let Some(prev) = existing_entries.get(rel)
                && prev.disk_stamp == stamp
                && prev.config_hash == config_hash
            {
                cache_hits = cache_hits.saturating_add(1);
                next_cache.insert(rel.to_owned(), prev.clone());
                continue;
            }
            let Some(text) = read_file_text(file) else {
                continue;
            };
            let content_hash = hash_content(text);
            if let Some(prev) = existing_entries.get(rel)
                && prev.content_hash == content_hash
                && prev.config_hash == config_hash
            {
                cache_hits = cache_hits.saturating_add(1);
                let refreshed = DiskCacheEntry {
                    disk_stamp: stamp,
                    content_hash: prev.content_hash.to_owned(),
                    config_hash: prev.config_hash.to_owned(),
                    diagnostics: prev.diagnostics.to_vec(),
                };
                next_cache.insert(rel.to_owned(), refreshed);
                continue;
            }

            let analyzed = analyze_buffer_in_memory(&canonical_root, rel, text, &config, packs);
            reparsed_files = reparsed_files.saturating_add(1);
            let prev_diags = existing_entries.get(rel).map(|e| e.diagnostics.as_slice());
            if prev_diags != Some(analyzed.diagnostics.as_slice()) {
                changed_paths.push(rel.to_owned());
            }
            next_cache.insert(
                rel.to_owned(),
                DiskCacheEntry {
                    disk_stamp: stamp,
                    content_hash: analyzed.content_hash,
                    config_hash: analyzed.config_hash,
                    diagnostics: analyzed.diagnostics,
                },
            );
        }

        for old_path in existing_entries.keys() {
            if !next_cache.contains_key(old_path) {
                changed_paths.push(old_path.to_owned());
            }
        }

        let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
        {
            let mut guard = self
                .inner
                .write()
                .map_err(|_| LiveWorkspaceError::LockPoisoned)?;
            let repo = primary_repo_mut(&mut guard, canonical_root)?;
            repo.config = config;
            repo.config_hash = config_hash;
            repo.config_stamp = config_stamp;
            repo.disk_cache = next_cache;
            repo.cache_hits = repo.cache_hits.saturating_add(cache_hits);
            repo.cache_misses = repo.cache_misses.saturating_add(reparsed_files);
            repo.reparsed_files = repo.reparsed_files.saturating_add(reparsed_files);
            repo.last_refresh_ms = elapsed_ms;
        }

        Ok(IncrementalRefreshResult {
            cache_hits,
            reparsed_files,
            changed_paths,
            elapsed_ms,
        })
    }

    /// Reads the live buffer content and diagnostics for `rel_path` (preferring an explicit buffer,
    /// then an active virtual overlay, then the on-disk file).
    ///
    /// # Errors
    /// Returns [`LiveWorkspaceError`] if the file cannot be read, `unsloppy.toml` is malformed,
    /// or root canonicalization fails.
    pub fn resolve_file_for_inspection(
        &self,
        root: &Path,
        rel_path: &str,
        explicit_content: Option<&str>,
        packs: &[&dyn LanguagePack],
    ) -> Result<(String, String, Vec<LiveDiagnostic>, RepoConfig), LiveWorkspaceError> {
        let canonical_root = canonicalize_root(root)?;
        let normalized = normalize_rel_path(&canonical_root, rel_path);
        let (config, _, _) = load_fresh_config(&canonical_root)?;

        if let Some(buf) = explicit_content {
            let analyzed =
                analyze_buffer_in_memory(&canonical_root, &normalized, buf, &config, packs);
            return Ok((normalized, buf.to_string(), analyzed.diagnostics, config));
        }

        if let Ok(guard) = self.inner.read()
            && let Some(repo) = guard.repos.get(&canonical_root)
            && let Some(overlay) = repo.overlays.get(&normalized)
        {
            return Ok((
                normalized,
                overlay.content.to_owned(),
                overlay.diagnostics.to_vec(),
                config,
            ));
        }

        let abs = canonical_root.join(&normalized);
        let disk_text = fs::read_to_string(&abs).map_err(|source| LiveWorkspaceError::Io {
            path: abs.display().to_string(),
            source,
        })?;
        let analyzed =
            analyze_buffer_in_memory(&canonical_root, &normalized, &disk_text, &config, packs);
        Ok((normalized, disk_text, analyzed.diagnostics, config))
    }
}

pub(crate) fn collect_effective_diagnostics(repo: &RepoLiveState) -> Vec<LiveDiagnostic> {
    let mut out = Vec::new();
    for (rel, entry) in &repo.disk_cache {
        if !repo.overlays.contains_key(rel) {
            out.extend(entry.diagnostics.iter().cloned());
        }
    }
    for overlay in repo.overlays.values() {
        out.extend(overlay.diagnostics.iter().cloned());
    }
    out
}

fn apply_query_filters(
    items: &mut Vec<LiveDiagnostic>,
    query: &LiveDiagnosticsQuery,
    changed_set: Option<&BTreeSet<String>>,
) {
    let path_filter = query
        .path
        .as_deref()
        .map(unsloppy_scan::walker::normalize_slash_path)
        .filter(|s| !s.is_empty());
    let sev_filter = query
        .severity
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());
    let rule_filter = query
        .rule_id
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty());

    items.retain(|d| {
        if let Some(ref pf) = path_filter
            && d.file != *pf
            && !d.file.contains(pf.as_str())
        {
            return false;
        }
        if let Some(start) = query.line_start
            && d.line < start
        {
            return false;
        }
        if let Some(end) = query.line_end
            && d.line > end
        {
            return false;
        }
        if let Some(ref sev) = sev_filter
            && d.severity != *sev
        {
            return false;
        }
        if let Some(ref rule) = rule_filter
            && !d.rule_id.eq_ignore_ascii_case(rule)
        {
            return false;
        }
        if let Some(changed) = changed_set
            && !changed.contains(&d.file)
        {
            return false;
        }
        true
    });
}

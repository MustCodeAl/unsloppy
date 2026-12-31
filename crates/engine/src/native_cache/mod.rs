//! Incremental Turso-backed per-file D0 scan cache (`file_scan_cache`) and provenance
//! binary-version probe cache (`tool_probe_cache`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use unsloppy_scan::rules::{
    CoreScanOutput, core_target_files, scan_core_per_file, scan_core_repo_level,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::config::env_flag;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{CodeAssumptions, Lang, RepoConfig};
use unsloppy_store::{SyncStore, repo_db_path};
use unsloppy_sys::{probe_tool, resolve_binary_on_path};

mod tags;
pub use self::tags::resolve_cached_file_tags;
use crate::pack::{LanguagePack, PackScan, ScanContext};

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

/// Specification for one external tool probed for verification receipt provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolProbeSpec<'a> {
    /// Invoke `<program> <version_arg>` and record the first non-empty version line.
    Version {
        /// Executable name resolved via `PATH` or `$CARGO_HOME/bin`.
        program: &'a str,
        /// CLI flag producing the version string (for example `"--version"` or `"version"`).
        version_arg: &'a str,
    },
    /// Verify executable presence on `PATH` and record `"installed"` without spawning a process.
    PresenceOnly {
        /// Executable name resolved via `PATH` or `$CARGO_HOME/bin`.
        program: &'a str,
    },
}

const EMPTY_CORE_SCAN_JSON: &str = r#"{"findings":[],"inline_waivers":[]}"#;
const EMPTY_PACK_SCAN_JSON: &str = r#"{"findings":[],"assumptions":{"waived_count":0,"expired_waivers":0,"allow_attributes":0,"unsafe_blocks":0,"ffi_externs":0,"inline_asm":0,"project_waivers":[]}}"#;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EnvNoCacheState {
    NotSet,
    Active,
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

/// Computes a deterministic hash of `unsloppy` version and all `RepoConfig` knobs affecting D0 rules.
#[must_use]
pub fn compute_engine_epoch(config: &RepoConfig) -> String {
    let mut buf = String::with_capacity(512);
    let _ = writeln!(buf, "ver={}", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(
        buf,
        "limits={}|{}|{}",
        config.max_prod_file_lines, config.max_fn_lines, config.max_dir_files
    );
    for (lang, limit) in &config.max_prod_file_lines_by_lang {
        let _ = writeln!(buf, "max_file:{lang:?}={limit}");
    }
    for (lang, limit) in &config.max_fn_lines_by_lang {
        let _ = writeln!(buf, "max_fn:{lang:?}={limit}");
    }
    for rule in &config.disabled_rules {
        let _ = writeln!(buf, "dis={rule}");
    }
    for layer in &config.layer_order {
        let _ = writeln!(buf, "layer={layer}");
    }
    for krate in &config.crate_order {
        let _ = writeln!(buf, "crate={krate}");
    }
    let _ = writeln!(
        buf,
        "rust={:?}|{:?}",
        config.rust_feature_selection, config.rust_target
    );
    for layer in &config.ts_layer_order {
        let _ = writeln!(buf, "ts_layer={layer}");
    }
    for custom in &config.custom_rules {
        let _ = writeln!(
            buf,
            "custom={}|{:?}|{:?}|{:?}|{:?}|{:?}|{}|{}|{}",
            custom.id,
            custom.lang,
            custom.severity,
            custom.forbid_patterns,
            custom.glob,
            custom.exclude_globs,
            custom.summary,
            custom.why,
            custom.fix
        );
    }
    fnv1a_64_hex(buf.as_bytes())
}

/// Runs core D0 scanning with incremental per-file caching in `file_scan_cache` (`bucket = "core"`).
pub(crate) fn scan_core_cached(
    ctx: &ScanContext<'_>,
    lang_filter: Option<Lang>,
    store: Option<&SyncStore>,
    engine_epoch: &str,
    prune: PrunePolicy,
    repo_level: RepoLevelScope,
) -> (CoreScanOutput, CacheStats) {
    let targets = core_target_files(ctx.files, lang_filter, &ctx.config.custom_rules);
    let Some(store) = store else {
        let mut merged = CoreScanOutput::default();
        for mut item in scan_core_per_file(&targets, ctx.config) {
            merged.findings.append(&mut item.findings);
            merged.inline_waivers.append(&mut item.inline_waivers);
        }
        if repo_level == RepoLevelScope::Run {
            merged.findings.extend(scan_core_repo_level(
                ctx.root,
                ctx.files,
                ctx.config,
                lang_filter,
            ));
        }
        return (
            merged,
            CacheStats {
                enabled: false,
                file_hits: 0,
                file_misses: targets.len(),
            },
        );
    };

    let cached = store.load_file_scan_cache("core").unwrap_or_default();
    let fps: Vec<String> = compute_file_fingerprints(&targets, engine_epoch, "");

    let mut merged = CoreScanOutput::default();
    let mut missed_targets: Vec<&ScannedFile> = Vec::new();
    let mut missed_fps: Vec<String> = Vec::new();
    let mut hits = 0usize;

    for (file, fp) in targets.iter().zip(fps) {
        if let Some((saved_fp, payload)) = cached.get(&file.rel_path)
            && saved_fp == &fp
        {
            if payload == EMPTY_CORE_SCAN_JSON {
                hits += 1;
                continue;
            }
            if let Ok(mut decoded) = serde_json::from_str::<CoreScanOutput>(payload) {
                merged.findings.append(&mut decoded.findings);
                merged.inline_waivers.append(&mut decoded.inline_waivers);
                hits += 1;
                continue;
            }
        }
        missed_targets.push(*file);
        missed_fps.push(fp);
    }

    let misses = missed_targets.len();
    if !missed_targets.is_empty() {
        let fresh = scan_core_per_file(&missed_targets, ctx.config);
        let mut upserts = Vec::with_capacity(fresh.len());
        for ((file, fp), mut item) in missed_targets.into_iter().zip(missed_fps).zip(fresh) {
            if item.findings.is_empty() && item.inline_waivers.is_empty() {
                upserts.push((file.rel_path.clone(), fp, EMPTY_CORE_SCAN_JSON.to_owned()));
            } else if let Ok(json) = serde_json::to_string(&item) {
                upserts.push((file.rel_path.clone(), fp, json));
            }
            merged.findings.append(&mut item.findings);
            merged.inline_waivers.append(&mut item.inline_waivers);
        }
        let _ = store.save_file_scan_entries("core", &upserts);
    }

    if prune == PrunePolicy::PruneDeleted && !cached.is_empty() {
        let keep_refs: BTreeSet<&str> = targets.iter().map(|f| f.rel_path.as_str()).collect();
        if cached.keys().any(|k| !keep_refs.contains(k.as_str())) {
            let keep: BTreeSet<String> = keep_refs.into_iter().map(str::to_owned).collect();
            let _ = store.prune_file_scan_cache("core", &keep);
        }
    }

    if repo_level == RepoLevelScope::Run {
        merged.findings.extend(scan_core_repo_level(
            ctx.root,
            ctx.files,
            ctx.config,
            lang_filter,
        ));
    }

    (
        merged,
        CacheStats {
            enabled: true,
            file_hits: hits,
            file_misses: misses,
        },
    )
}

/// Runs a [`LanguagePack`] D0 scan with incremental per-file caching when supported by the pack.
///
/// `full_ctx` always contains all discovered workspace files so topology salts (`extra_cache_salt`)
/// and subset scans (`scan_static_subset`) stay 100% consistent across full-repo, `--changed`,
/// and exact `files` runs; `selected_ctx` carries only the selected files for uncached packs.
pub(crate) fn scan_pack_cached(
    pack: &dyn LanguagePack,
    full_ctx: &ScanContext<'_>,
    selected_ctx: &ScanContext<'_>,
    selected_indices: &[usize],
    store: Option<&SyncStore>,
    engine_epoch: &str,
    prune: PrunePolicy,
) -> (PackScan, CacheStats) {
    let Some(store) = store else {
        return (
            pack.scan_static(selected_ctx),
            CacheStats {
                enabled: false,
                file_hits: 0,
                file_misses: 0,
            },
        );
    };
    if !pack.supports_per_file_cache() {
        return (
            pack.scan_static(selected_ctx),
            CacheStats {
                enabled: true,
                file_hits: 0,
                file_misses: 0,
            },
        );
    }

    let bucket = format!("pack:{}", pack.lang().as_str());
    let salt = pack.extra_cache_salt(full_ctx);
    let eligible_indices: Vec<usize> = selected_indices
        .iter()
        .copied()
        .filter(|&i| {
            full_ctx
                .files
                .get(i)
                .is_some_and(|f| pack.matches_cacheable_file(f))
        })
        .collect();
    let eligible_files: Vec<&ScannedFile> = eligible_indices
        .iter()
        .filter_map(|&i| full_ctx.files.get(i))
        .collect();

    let cached = store.load_file_scan_cache(&bucket).unwrap_or_default();
    let fps = compute_file_fingerprints(&eligible_files, engine_epoch, &salt);

    let mut merged = PackScan::default();
    let mut missed_indices: Vec<usize> = Vec::new();
    let mut missed_fps: BTreeMap<String, String> = BTreeMap::new();
    let mut hits = 0usize;

    for (&idx, fp) in eligible_indices.iter().zip(fps) {
        let file = &full_ctx.files[idx];
        if let Some((saved_fp, payload)) = cached.get(&file.rel_path)
            && saved_fp == &fp
        {
            if payload == EMPTY_PACK_SCAN_JSON {
                hits += 1;
                continue;
            }
            if let Ok(decoded) = serde_json::from_str::<PackScan>(payload) {
                merge_pack_scan(&mut merged, decoded);
                hits += 1;
                continue;
            }
        }
        missed_indices.push(idx);
        missed_fps.insert(file.rel_path.clone(), fp);
    }

    let misses = missed_indices.len();
    if !missed_indices.is_empty() {
        let fresh = pack.scan_static_subset_with_salt(full_ctx, &missed_indices, &salt);
        let mut upserts = Vec::with_capacity(fresh.len());
        for (rel_path, scan) in fresh {
            if let Some(fp) = missed_fps.get(&rel_path) {
                if scan == PackScan::default() {
                    upserts.push((rel_path, fp.clone(), EMPTY_PACK_SCAN_JSON.to_owned()));
                } else if let Ok(json) = serde_json::to_string(&scan) {
                    upserts.push((rel_path, fp.clone(), json));
                }
            }
            merge_pack_scan(&mut merged, scan);
        }
        let _ = store.save_file_scan_entries(&bucket, &upserts);
    }

    if prune == PrunePolicy::PruneDeleted && !cached.is_empty() {
        let keep_refs: BTreeSet<&str> =
            eligible_files.iter().map(|f| f.rel_path.as_str()).collect();
        if cached.keys().any(|k| !keep_refs.contains(k.as_str())) {
            let keep: BTreeSet<String> = keep_refs.into_iter().map(str::to_owned).collect();
            let _ = store.prune_file_scan_cache(&bucket, &keep);
        }
    }

    (
        merged,
        CacheStats {
            enabled: true,
            file_hits: hits,
            file_misses: misses,
        },
    )
}

/// Probes external binaries for verification provenance, serving version text from Turso
/// `tool_probe_cache` whenever the resolved executable path and metadata match.
#[must_use]
pub fn probe_tools_for_provenance(
    root: &Path,
    specs: &[ToolProbeSpec<'_>],
) -> BTreeMap<String, String> {
    let store = open_cache_store(root, CachePolicy::Auto);
    let cached = store
        .as_ref()
        .and_then(|s| s.load_tool_probe_cache().ok())
        .unwrap_or_default();
    let rust_shim_salt = rust_toolchain_shim_salt(root);

    let mut tools = BTreeMap::new();
    let mut misses: Vec<(&str, &str, String)> = Vec::new();

    for spec in specs {
        match *spec {
            ToolProbeSpec::PresenceOnly { program } => {
                if resolve_binary_on_path(program).is_some() {
                    tools.insert(program.to_owned(), "installed".to_owned());
                }
            }
            ToolProbeSpec::Version {
                program,
                version_arg,
            } => {
                let Some(bin_path) = resolve_binary_on_path(program) else {
                    continue;
                };
                let fp = binary_probe_fingerprint(&bin_path, program, version_arg, &rust_shim_salt);
                if let Some((saved_fp, saved_ver)) = cached.get(program)
                    && saved_fp == &fp
                {
                    tools.insert(program.to_owned(), saved_ver.clone());
                    continue;
                }
                misses.push((program, version_arg, fp));
            }
        }
    }

    if misses.is_empty() {
        return tools;
    }

    let probed: Vec<(String, String, String)> = std::thread::scope(|scope| {
        let handles: Vec<_> = misses
            .iter()
            .map(|(program, version_arg, fp)| {
                let program = *program;
                let version_arg = *version_arg;
                let fp = fp.clone();
                scope.spawn(move || {
                    probe_tool(program, version_arg, root).map(|ver| (program.to_owned(), fp, ver))
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    });

    for (tool, _, version) in &probed {
        tools.insert(tool.clone(), version.clone());
    }
    if let Some(store) = store.as_ref() {
        let _ = store.save_tool_probe_entries(&probed);
    }

    tools
}

fn compute_file_fingerprints(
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

fn merge_pack_scan(acc: &mut PackScan, mut next: PackScan) {
    acc.findings.append(&mut next.findings);
    merge_code_assumptions(&mut acc.assumptions, next.assumptions);
}

fn merge_code_assumptions(acc: &mut CodeAssumptions, next: CodeAssumptions) {
    acc.allow_attributes = acc.allow_attributes.saturating_add(next.allow_attributes);
    acc.unsafe_blocks = acc.unsafe_blocks.saturating_add(next.unsafe_blocks);
    acc.ffi_externs = acc.ffi_externs.saturating_add(next.ffi_externs);
    acc.inline_asm = acc.inline_asm.saturating_add(next.inline_asm);
    for (cap, count) in next.capabilities {
        if count > 0 {
            let entry = acc.capabilities.entry(cap).or_insert(0);
            *entry = entry.saturating_add(count);
        }
    }
}

fn rust_toolchain_shim_salt(root: &Path) -> String {
    let rustup = std::env::var("RUSTUP_TOOLCHAIN").unwrap_or_default();
    let mise = std::env::var("MISE_RUST_VERSION").unwrap_or_default();
    let toml_stamp = file_metadata_stamp(&root.join("rust-toolchain.toml"));
    let plain_stamp = file_metadata_stamp(&root.join("rust-toolchain"));
    format!("{rustup}|{mise}|{toml_stamp}|{plain_stamp}")
}

fn binary_probe_fingerprint(
    bin_path: &Path,
    program: &str,
    version_arg: &str,
    rust_shim_salt: &str,
) -> String {
    let stamp = file_metadata_stamp(bin_path);
    let extra = if matches!(program, "rustc" | "cargo") || program.starts_with("cargo-") {
        rust_shim_salt
    } else {
        ""
    };
    let raw = format!(
        "{}|{version_arg}|{stamp}|{extra}",
        bin_path.to_string_lossy()
    );
    fnv1a_64_hex(raw.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_cache_env_and_disabled_policy_bypass_native_cache() {
        let tmp = tempfile::tempdir().expect("create temp directory");
        let dir = tmp.path();
        fs::create_dir_all(dir.join(".git")).expect("create test directory");

        assert!(is_native_cache_enabled_with_env(
            dir,
            CachePolicy::Auto,
            EnvNoCacheState::NotSet
        ));
        assert!(!is_native_cache_enabled_with_env(
            dir,
            CachePolicy::Auto,
            EnvNoCacheState::Active
        ));
        assert!(!is_native_cache_enabled_with_env(
            dir,
            CachePolicy::Disabled,
            EnvNoCacheState::NotSet
        ));
    }

    #[test]
    fn empty_cache_json_constants_match_serde_serialization() {
        let core_json =
            serde_json::to_string(&CoreScanOutput::default()).expect("serialize CoreScanOutput");
        assert_eq!(core_json, EMPTY_CORE_SCAN_JSON);

        let pack_json = serde_json::to_string(&PackScan::default()).expect("serialize PackScan");
        assert_eq!(pack_json, EMPTY_PACK_SCAN_JSON);
    }

    #[test]
    fn file_metadata_stamp_cached_reuses_first_metadata_lookup() {
        let tmp = tempfile::tempdir().expect("create temp directory");
        let path = tmp.path().join("sample.rs");
        fs::write(&path, "pub fn ok() {}\n").expect("write test fixture file");
        let sf = unsloppy_scan::walker::new_scanned_file(
            "sample.rs".to_string(),
            path.clone(),
            Lang::Rust,
            unsloppy_schema::types::FileScope::Production,
        );
        let first = file_metadata_stamp_cached(&sf).to_owned();
        assert_ne!(first, "missing");

        fs::remove_file(&path).expect("remove fixture file");
        // Cached stamp must reuse the OnceLock value without issuing another stat syscall.
        assert_eq!(file_metadata_stamp_cached(&sf), first);
    }
}

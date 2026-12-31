//! Incremental Turso-backed per-file D0 scan cache (`file_scan_cache`) and provenance
//! binary-version probe cache (`tool_probe_cache`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use unsloppy_scan::rules::{
    CoreScanOutput, core_target_files, scan_core_per_file, scan_core_repo_level,
};
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{CodeAssumptions, Lang, RepoConfig};
use unsloppy_store::SyncStore;
use unsloppy_sys::{probe_tool, resolve_binary_on_path};

mod core;
mod tags;
pub use self::core::{
    CachePolicy, CacheStats, file_metadata_stamp, file_metadata_stamp_cached,
    is_native_cache_enabled,
};
#[cfg(test)]
use self::core::{EnvNoCacheState, is_native_cache_enabled_with_env};
pub(crate) use self::core::{PrunePolicy, RepoLevelScope, open_cache_store};
use self::core::{compute_file_fingerprints, prune_stale_cache_entries};
pub use self::tags::resolve_cached_file_tags;
use crate::pack::{LanguagePack, PackScan, ScanContext};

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

struct PackMissBatch<'a> {
    pack: &'a dyn LanguagePack,
    full_ctx: &'a ScanContext<'a>,
    store: &'a SyncStore,
    bucket: &'a str,
    salt: &'a str,
    missed_indices: &'a [usize],
    missed_fps: &'a BTreeMap<String, String>,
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
        let mut merged = scan_core_uncached(&targets, ctx.config);
        append_core_repo_level(&mut merged, ctx, lang_filter, repo_level);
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
    let fps = compute_file_fingerprints(&targets, engine_epoch, "");
    let (mut merged, missed_targets, missed_fps, hits) =
        partition_core_cache(&targets, fps, &cached);
    let misses = missed_targets.len();
    if !missed_targets.is_empty() {
        persist_core_misses(store, missed_targets, missed_fps, ctx.config, &mut merged);
    }
    if prune == PrunePolicy::PruneDeleted {
        prune_stale_cache_entries(store, "core", &cached, &targets);
    }
    append_core_repo_level(&mut merged, ctx, lang_filter, repo_level);
    (
        merged,
        CacheStats {
            enabled: true,
            file_hits: hits,
            file_misses: misses,
        },
    )
}

fn scan_core_uncached(targets: &[&ScannedFile], config: &RepoConfig) -> CoreScanOutput {
    let mut merged = CoreScanOutput::default();
    for item in scan_core_per_file(targets, config) {
        merge_core_output(&mut merged, item);
    }
    merged
}

fn merge_core_output(merged: &mut CoreScanOutput, mut item: CoreScanOutput) {
    merged.findings.append(&mut item.findings);
    merged.inline_waivers.append(&mut item.inline_waivers);
}

fn append_core_repo_level(
    merged: &mut CoreScanOutput,
    ctx: &ScanContext<'_>,
    lang_filter: Option<Lang>,
    repo_level: RepoLevelScope,
) {
    if repo_level == RepoLevelScope::Run {
        merged.findings.extend(scan_core_repo_level(
            ctx.root,
            ctx.files,
            ctx.config,
            lang_filter,
        ));
    }
}

fn partition_core_cache<'a>(
    targets: &[&'a ScannedFile],
    fps: Vec<String>,
    cached: &BTreeMap<String, (String, String)>,
) -> (CoreScanOutput, Vec<&'a ScannedFile>, Vec<String>, usize) {
    let mut merged = CoreScanOutput::default();
    let mut missed_targets = Vec::new();
    let mut missed_fps = Vec::new();
    let mut hits = 0usize;

    for (&file, fp) in targets.iter().zip(fps) {
        if let Some(decoded) = decode_core_cache_entry(cached.get(&file.rel_path), &fp) {
            merge_core_output(&mut merged, decoded);
            hits += 1;
        } else {
            missed_targets.push(file);
            missed_fps.push(fp);
        }
    }
    (merged, missed_targets, missed_fps, hits)
}

fn decode_core_cache_entry(entry: Option<&(String, String)>, fp: &str) -> Option<CoreScanOutput> {
    let (saved_fp, payload) = entry?;
    if saved_fp != fp {
        return None;
    }
    if payload == EMPTY_CORE_SCAN_JSON {
        return Some(CoreScanOutput::default());
    }
    serde_json::from_str::<CoreScanOutput>(payload).ok()
}

fn persist_core_misses(
    store: &SyncStore,
    missed_targets: Vec<&ScannedFile>,
    missed_fps: Vec<String>,
    config: &RepoConfig,
    merged: &mut CoreScanOutput,
) {
    let fresh = scan_core_per_file(&missed_targets, config);
    let mut upserts = Vec::with_capacity(fresh.len());
    for ((file, fp), item) in missed_targets.into_iter().zip(missed_fps).zip(fresh) {
        if item.findings.is_empty() && item.inline_waivers.is_empty() {
            upserts.push((file.rel_path.clone(), fp, EMPTY_CORE_SCAN_JSON.to_owned()));
        } else if let Ok(json) = serde_json::to_string(&item) {
            upserts.push((file.rel_path.clone(), fp, json));
        }
        merge_core_output(merged, item);
    }
    let _ = store.save_file_scan_entries("core", &upserts);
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
        return (pack.scan_static(selected_ctx), CacheStats::default());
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
    let (mut merged, missed_indices, missed_fps, hits) =
        partition_pack_cache(full_ctx.files, &eligible_indices, fps, &cached);
    let misses = missed_indices.len();
    if !missed_indices.is_empty() {
        persist_pack_misses(
            &PackMissBatch {
                pack,
                full_ctx,
                store,
                bucket: &bucket,
                salt: &salt,
                missed_indices: &missed_indices,
                missed_fps: &missed_fps,
            },
            &mut merged,
        );
    }
    if prune == PrunePolicy::PruneDeleted {
        prune_stale_cache_entries(store, &bucket, &cached, &eligible_files);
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

fn partition_pack_cache(
    all_files: &[ScannedFile],
    eligible_indices: &[usize],
    fps: Vec<String>,
    cached: &BTreeMap<String, (String, String)>,
) -> (PackScan, Vec<usize>, BTreeMap<String, String>, usize) {
    let mut merged = PackScan::default();
    let mut missed_indices = Vec::new();
    let mut missed_fps = BTreeMap::new();
    let mut hits = 0usize;

    for (&idx, fp) in eligible_indices.iter().zip(fps) {
        let Some(file) = all_files.get(idx) else {
            continue;
        };
        if let Some(decoded) = decode_pack_cache_entry(cached.get(&file.rel_path), &fp) {
            merge_pack_scan(&mut merged, decoded);
            hits += 1;
        } else {
            missed_indices.push(idx);
            missed_fps.insert(file.rel_path.clone(), fp);
        }
    }
    (merged, missed_indices, missed_fps, hits)
}

fn decode_pack_cache_entry(entry: Option<&(String, String)>, fp: &str) -> Option<PackScan> {
    let (saved_fp, payload) = entry?;
    if saved_fp != fp {
        return None;
    }
    if payload == EMPTY_PACK_SCAN_JSON {
        return Some(PackScan::default());
    }
    serde_json::from_str::<PackScan>(payload).ok()
}

fn persist_pack_misses(batch: &PackMissBatch<'_>, merged: &mut PackScan) {
    let fresh =
        batch
            .pack
            .scan_static_subset_with_salt(batch.full_ctx, batch.missed_indices, batch.salt);
    let mut upserts = Vec::with_capacity(fresh.len());
    for (rel_path, scan) in fresh {
        if let Some(fp) = batch.missed_fps.get(&rel_path) {
            if scan == PackScan::default() {
                upserts.push((rel_path, fp.clone(), EMPTY_PACK_SCAN_JSON.to_owned()));
            } else if let Ok(json) = serde_json::to_string(&scan) {
                upserts.push((rel_path, fp.clone(), json));
            }
        }
        merge_pack_scan(merged, scan);
    }
    let _ = batch.store.save_file_scan_entries(batch.bucket, &upserts);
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
    let (mut tools, misses) = partition_tool_probes(specs, &cached, &rust_shim_salt);
    if misses.is_empty() {
        return tools;
    }

    let probed = run_tool_probes(root, &misses);
    for (tool, _, version) in &probed {
        tools.insert(tool.clone(), version.clone());
    }
    if let Some(store) = store.as_ref() {
        let _ = store.save_tool_probe_entries(&probed);
    }
    tools
}

type ToolProbeMiss<'a> = (&'a str, &'a str, String);
type ToolProbePartition<'a> = (BTreeMap<String, String>, Vec<ToolProbeMiss<'a>>);

fn partition_tool_probes<'a>(
    specs: &'a [ToolProbeSpec<'a>],
    cached: &BTreeMap<String, (String, String)>,
    rust_shim_salt: &str,
) -> ToolProbePartition<'a> {
    let mut tools = BTreeMap::new();
    let mut misses = Vec::new();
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
                let fp = binary_probe_fingerprint(&bin_path, program, version_arg, rust_shim_salt);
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
    (tools, misses)
}

fn run_tool_probes(root: &Path, misses: &[(&str, &str, String)]) -> Vec<(String, String, String)> {
    std::thread::scope(|scope| {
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
    })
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
    use std::fs;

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

    #[test]
    fn compute_engine_epoch_changes_with_rule_limits() {
        let base = RepoConfig::default();
        let mut tweaked = base.clone();
        tweaked.max_fn_lines = base.max_fn_lines.saturating_add(10);
        assert_eq!(compute_engine_epoch(&base), compute_engine_epoch(&base));
        assert_ne!(compute_engine_epoch(&base), compute_engine_epoch(&tweaked));
    }

    #[test]
    fn scan_core_cached_serves_hits_and_prunes_deleted_entries() {
        let tmp = tempfile::tempdir().expect("create temp directory");
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join(".git")).expect("create .git marker");
        let file_a = dir.join("a.rs");
        let file_b = dir.join("b.rs");
        std::fs::write(&file_a, "pub fn a() {}\n").expect("write fixture a.rs");
        std::fs::write(&file_b, "pub fn b() {}\n").expect("write fixture b.rs");

        let config = RepoConfig::default();
        let sf_a = unsloppy_scan::walker::new_scanned_file(
            "a.rs".to_string(),
            file_a,
            Lang::Rust,
            unsloppy_schema::types::FileScope::Production,
        );
        let sf_b = unsloppy_scan::walker::new_scanned_file(
            "b.rs".to_string(),
            file_b,
            Lang::Rust,
            unsloppy_schema::types::FileScope::Production,
        );
        let store = open_cache_store(dir, CachePolicy::Auto).expect("open cache store");
        let epoch = compute_engine_epoch(&config);
        let both = [sf_a.clone(), sf_b];
        let ctx_both = ScanContext {
            root: dir,
            files: &both,
            config: &config,
        };
        let (_, cold) = scan_core_cached(
            &ctx_both,
            None,
            Some(&store),
            &epoch,
            PrunePolicy::PruneDeleted,
            RepoLevelScope::Skip,
        );
        assert!(cold.enabled);
        assert_eq!(cold.file_hits, 0);
        assert_eq!(cold.file_misses, 2);

        let only_a = [sf_a];
        let ctx_a = ScanContext {
            root: dir,
            files: &only_a,
            config: &config,
        };
        let (_, warm) = scan_core_cached(
            &ctx_a,
            None,
            Some(&store),
            &epoch,
            PrunePolicy::PruneDeleted,
            RepoLevelScope::Skip,
        );
        assert_eq!(warm.file_hits, 1);
        assert_eq!(warm.file_misses, 0);
        let remaining = store
            .load_file_scan_cache("core")
            .expect("load core cache after prune");
        assert!(remaining.contains_key("a.rs"));
        assert!(!remaining.contains_key("b.rs"));
    }
}

//! Content-addressed companion result cache and run-history bridge backed by `unsloppy-store`
//! (embedded Turso SQL at `$XDG_CACHE_HOME/unsloppy/store/<repo-hash>.db`, falling back to
//! `dirs::cache_dir()`).
//!
//! External companions (`cargo-deslopfy`, `deslop-please`, `tokensave`, Rust ecosystem tools,
//! and `anti-slop`) can take 5–10s per run on large workspaces while native D0 checks finish in
//! ~300ms. Keying each companion's parsed findings by a fast metadata fingerprint (`path + len +
//! mtime` per relevant language/config surface) and storing each tool in an atomic SQL row turns
//! repeat runs, `--verbose` re-checks, doc-only edits, and `gate` after `check` into <1ms cache
//! hits without ever masking real code changes or clobbering parallel agents.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use rayon::prelude::*;
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::config::env_flag;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{Lang, RepoConfig};

use crate::companion_select::CompanionMask;
use crate::companions::store_ops::debug_store_log;
pub(crate) use crate::companions::store_ops::{
    load_companion_cache, persist_check_run, persist_gate_receipt, save_companion_entries,
};
use crate::native_cache::{file_metadata_stamp, file_metadata_stamp_cached};
use crate::pack::ScanScope;

const RUST_ECO_ROOT_FILES: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "deny.toml",
    "supply-chain/config.toml",
    "supply-chain/audits.toml",
    ".config/hakari.toml",
    "anneal.toml",
];

const RUST_ECO_STATE_FILES: &[&str] = &[
    "cargo-outdated.json",
    "cargo-audit.json",
    "cargo-vet.json",
    "cargo-geiger.json",
    "cargo-anneal.json",
];

const ANTISLOP_UI_MARKERS: &[&str] = &[
    "DESIGN.md",
    "design.md",
    "docs/DESIGN.md",
    "package.json",
    "index.html",
    "next.config.js",
    "next.config.mjs",
    "next.config.ts",
    "vite.config.ts",
    "vite.config.js",
    "vite.config.mjs",
    "astro.config.mjs",
    "astro.config.ts",
    "svelte.config.js",
    "nuxt.config.ts",
    "tailwind.config.js",
    "tailwind.config.ts",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum CacheMode {
    #[default]
    Disabled,
    Enabled,
}

#[derive(Debug, Clone, Copy, Default)]
struct InputBuckets(u8);

impl InputBuckets {
    const RUST: u8 = 1 << 0;
    const PLEASE: u8 = 1 << 1;
    const RUST_ECO: u8 = 1 << 2;
    const ANTISLOP: u8 = 1 << 3;
    const TS_LINT: u8 = 1 << 4;
    const ZIZMOR: u8 = 1 << 5;

    const fn is_empty(self) -> bool {
        self.0 == 0
    }

    const fn contains(self, flag: u8) -> bool {
        (self.0 & flag) != 0
    }

    fn set(&mut self, flag: u8) {
        self.0 |= flag;
    }
}

struct StampedInput {
    buckets: InputBuckets,
    entry: String,
}

/// Returns `true` when `rel_path` affects Rust ecosystem companions
/// (`Cargo.toml`, `Cargo.lock`, `deny.toml`, `supply-chain/*`, `.config/hakari.toml`, `anneal.toml`).
#[must_use]
pub(crate) fn is_rust_eco_input_path(rel_path: &str) -> bool {
    let file_name = rel_path.rsplit_once('/').map_or(rel_path, |(_, name)| name);
    matches!(
        file_name,
        "Cargo.toml" | "Cargo.lock" | "deny.toml" | "anneal.toml"
    ) || matches!(
        rel_path,
        "supply-chain/config.toml" | "supply-chain/audits.toml" | ".config/hakari.toml"
    )
}

/// Returns `true` when `rel_path` affects `anti-slop` UI, copy, design, or audit checks.
#[must_use]
pub(crate) fn is_antislop_input_path(rel_path: &str) -> bool {
    if rel_path.starts_with("anti-slop/") || ANTISLOP_UI_MARKERS.contains(&rel_path) {
        return true;
    }
    let name = rel_path.rsplit_once('/').map_or(rel_path, |(_, n)| n);
    if matches!(name, "DESIGN.md" | "design.md" | "package.json") {
        return true;
    }
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    matches!(
        ext,
        "html"
            | "htm"
            | "css"
            | "scss"
            | "sass"
            | "tsx"
            | "jsx"
            | "vue"
            | "svelte"
            | "astro"
            | "md"
            | "mdx"
    )
}

/// Precomputed per-tool input fingerprints for the current workspace scan.
fn is_ts_lint_input_path(rel_path: &str) -> bool {
    let name = rel_path.rsplit_once('/').map_or(rel_path, |(_, n)| n);
    if matches!(
        name,
        "oxlintrc.json" | ".oxlintrc.json" | "biome.json" | "biome.jsonc" | "package.json"
    ) {
        return true;
    }
    crate::companion_ts_zizmor::is_ts_js_lint_path(rel_path)
}

fn is_zizmor_input_path(rel_path: &str) -> bool {
    crate::companion_ts_zizmor::is_gha_workflow_path(rel_path)
        || matches!(
            rel_path,
            ".zizmor.yml" | ".zizmor.yaml" | ".github/zizmor.yml" | ".github/zizmor.yaml"
        )
}

#[derive(Debug, Clone, Default)]
pub(crate) struct CompanionFingerprints {
    mode: CacheMode,
    pub(crate) deslopfy: String,
    pub(crate) rust_eco: String,
    pub(crate) deslop_please: String,
    pub(crate) tokensave: String,
    pub(crate) antislop: String,
    pub(crate) ts_lint: String,
    pub(crate) zizmor: String,
}

impl CompanionFingerprints {
    /// Returns `true` when companion result caching is active for this scan.
    #[must_use]
    pub(crate) const fn is_enabled(&self) -> bool {
        matches!(self.mode, CacheMode::Enabled)
    }

    /// Computes fast metadata-based fingerprints for companion tools from already-discovered files.
    #[must_use]
    pub(crate) fn compute(
        root: &Path,
        all_files: &[ScannedFile],
        config: &RepoConfig,
        scope: ScanScope,
        lang_filter: Option<Lang>,
        disabled: &BTreeSet<&str>,
        selection: CompanionMask,
    ) -> Self {
        let enabled = !selection.is_empty() && !env_flag("NO_CACHE") && root.join(".git").exists();
        if !enabled {
            return Self::default();
        }

        let deep_mode = if env_flag("DEEP_FINDINGS") {
            DeepFindingsMode::Enabled
        } else {
            DeepFindingsMode::Disabled
        };
        let cfg_hash = hash_companion_config(config, scope, lang_filter, disabled);
        let mut buffers = CompanionBuffers::new(&cfg_hash, config, deep_mode);
        let need_rust = includes_rust_deep_companions(selection, deep_mode);
        let need_rust_eco = selection.contains(CompanionMask::RUST_ECO);
        let need_please = selection.contains(CompanionMask::DESLOP_PLEASE);
        let need_antislop = selection.contains(CompanionMask::ANTISLOP);
        let need_tokensave = selection.contains(CompanionMask::TOKENSAVE);
        let need_ts_lint = selection.contains(CompanionMask::TS_LINT);
        let need_zizmor = selection.contains(CompanionMask::ZIZMOR);

        let stamped = stamp_workspace_inputs(all_files, selection, deep_mode);
        buffers.append_stamped(stamped);
        buffers.append_extra_metadata(root, selection, deep_mode);

        let (head_stamp, index_stamp) = if need_rust || need_please || need_tokensave {
            (
                file_metadata_stamp(&root.join(".git/HEAD")),
                file_metadata_stamp(&root.join(".git/index")),
            )
        } else {
            (String::new(), String::new())
        };
        if need_rust {
            let _ = writeln!(buffers.rust, "git|{head_stamp}|{index_stamp}");
        }
        if need_please {
            let _ = writeln!(buffers.please, "git|{head_stamp}|{index_stamp}");
        }

        let deslopfy_hash = if need_rust {
            fnv1a_64_hex(buffers.rust.as_bytes())
        } else {
            String::new()
        };
        if need_rust_eco && deep_mode == DeepFindingsMode::Enabled {
            let _ = writeln!(buffers.rust_eco, "rust_sources|{deslopfy_hash}");
        }

        Self {
            mode: CacheMode::Enabled,
            deslopfy: if selection.contains(CompanionMask::DESLOPFY) {
                deslopfy_hash
            } else {
                String::new()
            },
            rust_eco: if need_rust_eco {
                fnv1a_64_hex(buffers.rust_eco.as_bytes())
            } else {
                String::new()
            },
            deslop_please: if need_please {
                fnv1a_64_hex(buffers.please.as_bytes())
            } else {
                String::new()
            },
            tokensave: if need_tokensave {
                compute_tokensave_hash(root, &cfg_hash, &head_stamp, &index_stamp)
            } else {
                String::new()
            },
            antislop: if need_antislop {
                fnv1a_64_hex(buffers.antislop.as_bytes())
            } else {
                String::new()
            },
            ts_lint: if need_ts_lint {
                fnv1a_64_hex(buffers.ts_lint.as_bytes())
            } else {
                String::new()
            },
            zizmor: if need_zizmor {
                fnv1a_64_hex(buffers.zizmor.as_bytes())
            } else {
                String::new()
            },
        }
    }
}

struct CompanionBuffers {
    rust: String,
    rust_eco: String,
    please: String,
    antislop: String,
    ts_lint: String,
    zizmor: String,
}

impl CompanionBuffers {
    fn new(cfg_hash: &str, config: &RepoConfig, deep_mode: DeepFindingsMode) -> Self {
        let deep_flag = deep_mode == DeepFindingsMode::Enabled;
        Self {
            rust: format!("deslopfy|{cfg_hash}\n"),
            rust_eco: format!(
                "rust_eco|{cfg_hash}|deep={deep_flag}|checks={:?}|cov={:?}\n",
                config.rust_deep_checks, config.rust_min_coverage_lines
            ),
            please: format!("deslop_please|{cfg_hash}\n"),
            antislop: format!("antislop|{cfg_hash}\n"),
            ts_lint: format!("ts_lint|{cfg_hash}\n"),
            zizmor: format!("zizmor|{cfg_hash}\n"),
        }
    }

    fn append_stamped(&mut self, stamped: Vec<StampedInput>) {
        for item in stamped {
            if item.buckets.contains(InputBuckets::RUST) {
                let _ = writeln!(self.rust, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::RUST_ECO) {
                let _ = writeln!(self.rust_eco, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::PLEASE) {
                let _ = writeln!(self.please, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::ANTISLOP) {
                let _ = writeln!(self.antislop, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::TS_LINT) {
                let _ = writeln!(self.ts_lint, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::ZIZMOR) {
                let _ = writeln!(self.zizmor, "{}", item.entry);
            }
        }
    }

    fn append_extra_metadata(
        &mut self,
        root: &Path,
        selection: CompanionMask,
        deep_mode: DeepFindingsMode,
    ) {
        if includes_rust_deep_companions(selection, deep_mode) {
            stamp_existing_files(
                root,
                "extra",
                &["Cargo.lock", "deslopfy.toml", "deslopfy-baseline.toml"],
                &mut self.rust,
            );
        }
        if selection.contains(CompanionMask::RUST_ECO) {
            stamp_existing_files(root, "root", RUST_ECO_ROOT_FILES, &mut self.rust_eco);
            for state_file in RUST_ECO_STATE_FILES {
                let p = root.join(".unsloppy").join(state_file);
                if p.is_file() {
                    let _ = writeln!(
                        self.rust_eco,
                        "state:.unsloppy/{state_file}|{}",
                        file_metadata_stamp(&p)
                    );
                }
            }
        }
        if selection.contains(CompanionMask::ANTISLOP) {
            stamp_existing_files(root, "marker", ANTISLOP_UI_MARKERS, &mut self.antislop);
            stamp_antislop_audit_dir(root, &mut self.antislop);
        }
        if selection.contains(CompanionMask::DESLOP_PLEASE) {
            let allow = root.join(".deslop-please.allow");
            if allow.is_file() {
                let _ = writeln!(self.please, "allow|{}", file_metadata_stamp(&allow));
            }
        }
    }
}

fn hash_companion_config(
    config: &RepoConfig,
    scope: ScanScope,
    lang_filter: Option<Lang>,
    disabled: &BTreeSet<&str>,
) -> String {
    let scope_tag = match scope {
        ScanScope::FullRepo => "full",
        ScanScope::ChangedOnly => "changed",
    };
    let mut cfg_buf = String::with_capacity(256);
    let _ = writeln!(
        cfg_buf,
        "ver={}|scope={scope_tag}|lang={lang_filter:?}|rust_feat={:?}|rust_target={:?}",
        env!("CARGO_PKG_VERSION"),
        config.rust_feature_selection,
        config.rust_target
    );
    for rule in disabled {
        let _ = writeln!(cfg_buf, "dis={rule}");
    }
    fnv1a_64_hex(cfg_buf.as_bytes())
}

fn stamp_existing_files(root: &Path, prefix: &str, rel_paths: &[&str], buf: &mut String) {
    for rel in rel_paths {
        let p = root.join(rel);
        if p.is_file() {
            let _ = writeln!(buf, "{prefix}:{rel}|{}", file_metadata_stamp(&p));
        }
    }
}

fn compute_tokensave_hash(
    root: &Path,
    cfg_hash: &str,
    head_stamp: &str,
    index_stamp: &str,
) -> String {
    let mut ts_buf = format!("tokensave|{cfg_hash}|{head_stamp}|{index_stamp}\n");
    for rel in [
        ".tokensave/branch-meta.json",
        ".tokensave/tokensave.db",
        ".tokensave/beta/branch-meta.json",
        ".tokensave/beta/tokensave.db",
    ] {
        let p = root.join(rel);
        if p.is_file() {
            let _ = writeln!(ts_buf, "{rel}|{}", file_metadata_stamp(&p));
        }
    }
    fnv1a_64_hex(ts_buf.as_bytes())
}

fn stamp_antislop_audit_dir(root: &Path, buf: &mut String) {
    let audit_dir = root.join("anti-slop");
    let entries = match fs::read_dir(&audit_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            debug_store_log(&format!("read_dir '{}'", audit_dir.display()), &err);
            return;
        }
    };
    let mut reports: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with("audit-") && name.ends_with(".md") {
                Some((name, entry.path()))
            } else {
                None
            }
        })
        .collect();
    reports.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, path) in reports {
        let _ = writeln!(buf, "audit:{name}|{}", file_metadata_stamp(&path));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeepFindingsMode {
    Enabled,
    Disabled,
}

fn includes_rust_deep_companions(selection: CompanionMask, deep_mode: DeepFindingsMode) -> bool {
    selection.contains(CompanionMask::DESLOPFY)
        || (deep_mode == DeepFindingsMode::Enabled && selection.contains(CompanionMask::RUST_ECO))
}

fn stamp_workspace_inputs(
    all_files: &[ScannedFile],
    selection: CompanionMask,
    deep_mode: DeepFindingsMode,
) -> Vec<StampedInput> {
    if !selection.needs_file_stamps() {
        return Vec::new();
    }
    let need_rust = includes_rust_deep_companions(selection, deep_mode);
    let need_rust_eco = selection.contains(CompanionMask::RUST_ECO);
    let need_please = selection.contains(CompanionMask::DESLOP_PLEASE);
    let need_antislop = selection.contains(CompanionMask::ANTISLOP);
    let need_ts_lint = selection.contains(CompanionMask::TS_LINT);
    let need_zizmor = selection.contains(CompanionMask::ZIZMOR);
    all_files
        .par_iter()
        .filter_map(|sf| {
            let mut buckets = InputBuckets::default();
            if need_rust
                && (sf.lang == Lang::Rust
                    || matches!(
                        sf.rel_path.as_str(),
                        "Cargo.lock" | "deslopfy.toml" | "deslopfy-baseline.toml"
                    ))
            {
                buckets.set(InputBuckets::RUST);
            }
            if need_please
                && (unsloppy_scan::is_compiled_app_lang(sf.lang)
                    || sf.rel_path == ".deslop-please.allow"
                    || sf.rel_path.ends_with("/.deslop-please.allow"))
            {
                buckets.set(InputBuckets::PLEASE);
            }
            if need_rust_eco && is_rust_eco_input_path(&sf.rel_path) {
                buckets.set(InputBuckets::RUST_ECO);
            }
            if need_antislop && is_antislop_input_path(&sf.rel_path) {
                buckets.set(InputBuckets::ANTISLOP);
            }
            if need_ts_lint && is_ts_lint_input_path(&sf.rel_path) {
                buckets.set(InputBuckets::TS_LINT);
            }
            if need_zizmor && is_zizmor_input_path(&sf.rel_path) {
                buckets.set(InputBuckets::ZIZMOR);
            }
            if buckets.is_empty() {
                return None;
            }
            let stamp = file_metadata_stamp_cached(sf);
            Some(StampedInput {
                buckets,
                entry: format!("{}|{stamp}", sf.rel_path),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{is_antislop_input_path, is_rust_eco_input_path};

    #[test]
    fn rust_eco_input_classifier_targets_manifests_and_policy_files() {
        assert!(is_rust_eco_input_path("Cargo.toml"));
        assert!(is_rust_eco_input_path("crates/sys/Cargo.toml"));
        assert!(is_rust_eco_input_path("Cargo.lock"));
        assert!(is_rust_eco_input_path("deny.toml"));
        assert!(is_rust_eco_input_path("supply-chain/audits.toml"));
        assert!(is_rust_eco_input_path(".config/hakari.toml"));
        assert!(!is_rust_eco_input_path("crates/sys/src/lib.rs"));
        assert!(!is_rust_eco_input_path("README.md"));
    }

    #[test]
    fn antislop_input_classifier_targets_ui_copy_and_audit_files() {
        assert!(is_antislop_input_path("src/app/Page.tsx"));
        assert!(is_antislop_input_path("web/styles.css"));
        assert!(is_antislop_input_path("index.html"));
        assert!(is_antislop_input_path("docs/guide.mdx"));
        assert!(is_antislop_input_path("DESIGN.md"));
        assert!(is_antislop_input_path("anti-slop/audit-001-2026-01-01.md"));
        assert!(!is_antislop_input_path("crates/sys/src/exec.rs"));
        assert!(!is_antislop_input_path("Cargo.lock"));
    }

    #[test]
    fn companion_fingerprints_isolate_rust_and_ui_buckets() {
        use super::{CompanionFingerprints, CompanionMask, Lang, RepoConfig, ScanScope};
        use std::collections::BTreeSet;
        use std::fs;
        use unsloppy_scan::walker::new_scanned_file;
        use unsloppy_schema::types::FileScope;

        let tmp = tempfile::tempdir().expect("create temp directory");
        let root = tmp.path();
        let no_git = CompanionFingerprints::compute(
            root,
            &[],
            &RepoConfig::default(),
            ScanScope::FullRepo,
            None,
            &BTreeSet::new(),
            CompanionMask::DESLOPFY.union(CompanionMask::ANTISLOP),
        );
        assert!(!no_git.is_enabled());

        fs::create_dir_all(root.join(".git")).expect("create .git marker");
        let rs_path = root.join("lib.rs");
        let ui_path = root.join("DESIGN.md");
        fs::write(&rs_path, "pub fn a() {}\n").expect("write lib.rs fixture");
        fs::write(&ui_path, "# Design\n").expect("write DESIGN.md fixture");
        let files = vec![
            new_scanned_file(
                "lib.rs".into(),
                rs_path.clone(),
                Lang::Rust,
                FileScope::Production,
            ),
            new_scanned_file(
                "DESIGN.md".into(),
                ui_path,
                Lang::Agnostic,
                FileScope::Production,
            ),
        ];
        let cfg = RepoConfig::default();
        let disabled = BTreeSet::new();
        let mask = CompanionMask::DESLOPFY.union(CompanionMask::ANTISLOP);
        let first = CompanionFingerprints::compute(
            root,
            &files,
            &cfg,
            ScanScope::FullRepo,
            None,
            &disabled,
            mask,
        );
        assert!(first.is_enabled());

        fs::write(&rs_path, "pub fn a_changed_len() {}\n").expect("update lib.rs fixture");
        let updated_files = vec![
            new_scanned_file("lib.rs".into(), rs_path, Lang::Rust, FileScope::Production),
            files[1].clone(),
        ];
        let second = CompanionFingerprints::compute(
            root,
            &updated_files,
            &cfg,
            ScanScope::FullRepo,
            None,
            &disabled,
            mask,
        );
        assert_ne!(first.deslopfy, second.deslopfy);
        assert_eq!(first.antislop, second.antislop);
    }
}

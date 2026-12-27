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

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rayon::prelude::*;
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::config::env_flag;
use unsloppy_schema::hash::fnv1a_64_hex;
use unsloppy_schema::types::{AuditSummary, Finding, Lang, RepoConfig, VerificationReceipt};
use unsloppy_store::SyncStore;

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
#[derive(Debug, Clone, Default)]
pub(crate) struct CompanionFingerprints {
    mode: CacheMode,
    pub(crate) deslopfy: String,
    pub(crate) rust_eco: String,
    pub(crate) deslop_please: String,
    pub(crate) tokensave: String,
    pub(crate) antislop: String,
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
    ) -> Self {
        let enabled = !env_flag("NO_CACHE") && root.join(".git").exists();
        if !enabled {
            return Self::default();
        }

        let scope_tag = match scope {
            ScanScope::FullRepo => "full",
            ScanScope::ChangedOnly => "changed",
        };
        let deep_findings = env_flag("DEEP_FINDINGS");
        let mut cfg_buf = String::with_capacity(256);
        let _ = writeln!(
            cfg_buf,
            "scope={scope_tag}|lang={lang_filter:?}|rust_feat={:?}|rust_target={:?}",
            config.rust_feature_selection, config.rust_target
        );
        for rule in disabled {
            let _ = writeln!(cfg_buf, "dis={rule}");
        }
        let cfg_hash = fnv1a_64_hex(cfg_buf.as_bytes());

        let mut rust_buf = format!("deslopfy|{cfg_hash}\n");
        let mut rust_eco_buf = format!(
            "rust_eco|{cfg_hash}|deep={deep_findings}|checks={:?}|cov={:?}\n",
            config.rust_deep_checks, config.rust_min_coverage_lines
        );
        let mut please_buf = format!("deslop_please|{cfg_hash}\n");
        let mut antislop_buf = format!("antislop|{cfg_hash}\n");

        let stamped: Vec<StampedInput> = all_files
            .par_iter()
            .filter_map(|sf| {
                let mut buckets = InputBuckets::default();
                if sf.lang == Lang::Rust
                    || matches!(
                        sf.rel_path.as_str(),
                        "Cargo.lock" | "deslopfy.toml" | "deslopfy-baseline.toml"
                    )
                {
                    buckets.set(InputBuckets::RUST);
                }
                if matches!(sf.lang, Lang::Rust | Lang::Go | Lang::TypeScript)
                    || sf.rel_path == ".deslop-please.allow"
                    || sf.rel_path.ends_with("/.deslop-please.allow")
                {
                    buckets.set(InputBuckets::PLEASE);
                }
                if is_rust_eco_input_path(&sf.rel_path) {
                    buckets.set(InputBuckets::RUST_ECO);
                }
                if is_antislop_input_path(&sf.rel_path) {
                    buckets.set(InputBuckets::ANTISLOP);
                }
                if buckets.is_empty() {
                    return None;
                }
                let stamp = file_metadata_stamp(&sf.abs_path);
                Some(StampedInput {
                    buckets,
                    entry: format!("{}|{stamp}", sf.rel_path),
                })
            })
            .collect();

        for item in stamped {
            if item.buckets.contains(InputBuckets::RUST) {
                let _ = writeln!(rust_buf, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::RUST_ECO) {
                let _ = writeln!(rust_eco_buf, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::PLEASE) {
                let _ = writeln!(please_buf, "{}", item.entry);
            }
            if item.buckets.contains(InputBuckets::ANTISLOP) {
                let _ = writeln!(antislop_buf, "{}", item.entry);
            }
        }

        for extra in ["Cargo.lock", "deslopfy.toml", "deslopfy-baseline.toml"] {
            let p = root.join(extra);
            if p.is_file() {
                let _ = writeln!(rust_buf, "extra:{extra}|{}", file_metadata_stamp(&p));
            }
        }
        for rel in RUST_ECO_ROOT_FILES {
            let p = root.join(rel);
            if p.is_file() {
                let _ = writeln!(rust_eco_buf, "root:{rel}|{}", file_metadata_stamp(&p));
            }
        }
        for state_dir in [".unsloppy"] {
            for state_file in RUST_ECO_STATE_FILES {
                let p = root.join(state_dir).join(state_file);
                if p.is_file() {
                    let _ = writeln!(
                        rust_eco_buf,
                        "state:{state_dir}/{state_file}|{}",
                        file_metadata_stamp(&p)
                    );
                }
            }
        }
        for marker in ANTISLOP_UI_MARKERS {
            let p = root.join(marker);
            if p.is_file() {
                let _ = writeln!(antislop_buf, "marker:{marker}|{}", file_metadata_stamp(&p));
            }
        }
        stamp_antislop_audit_dir(root, &mut antislop_buf);

        let allow = root.join(".deslop-please.allow");
        if allow.is_file() {
            let _ = writeln!(please_buf, "allow|{}", file_metadata_stamp(&allow));
        }
        let git_head_path = root.join(".git/HEAD");
        let git_index_path = root.join(".git/index");
        let head_stamp = file_metadata_stamp(&git_head_path);
        let index_stamp = file_metadata_stamp(&git_index_path);
        let _ = writeln!(rust_buf, "git|{head_stamp}|{index_stamp}");
        let _ = writeln!(please_buf, "git|{head_stamp}|{index_stamp}");

        let deslopfy_hash = fnv1a_64_hex(rust_buf.as_bytes());
        if deep_findings {
            let _ = writeln!(rust_eco_buf, "rust_sources|{deslopfy_hash}");
        }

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

        Self {
            mode: CacheMode::Enabled,
            deslopfy: deslopfy_hash,
            rust_eco: fnv1a_64_hex(rust_eco_buf.as_bytes()),
            deslop_please: fnv1a_64_hex(please_buf.as_bytes()),
            tokensave: fnv1a_64_hex(ts_buf.as_bytes()),
            antislop: fnv1a_64_hex(antislop_buf.as_bytes()),
        }
    }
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

/// Loads cached companion entries from the per-repository Turso SQL store (gracefully returning an
/// empty map if the store is unavailable in read-only sandboxes).
#[must_use]
pub(crate) fn load_companion_cache(root: &Path) -> BTreeMap<String, (String, Vec<Finding>)> {
    let store = match SyncStore::open_for_repo(root) {
        Ok(store) => store,
        Err(err) => {
            debug_store_log("open store for companion cache load", &err);
            return BTreeMap::new();
        }
    };
    match store.load_companion_cache() {
        Ok(entries) => entries,
        Err(err) => {
            debug_store_log("load companion cache", &err);
            BTreeMap::new()
        }
    }
}

/// Atomically persists a single companion tool's findings in the per-repository Turso SQL store.
///
/// Failures (for example read-only cache directories) are logged when `UNSLOPPY_DEBUG_STORE` is set
/// so checks stay resilient.
pub(crate) fn save_companion_entry(
    root: &Path,
    tool: &str,
    fingerprint: &str,
    findings: &[Finding],
) {
    let store = match SyncStore::open_for_repo(root) {
        Ok(store) => store,
        Err(err) => {
            debug_store_log("open store for companion save", &err);
            return;
        }
    };
    if let Err(err) = store.upsert_companion_entry(tool, fingerprint, findings) {
        debug_store_log("upsert companion entry", &err);
    }
}

/// Best-effort persistence of a completed `check` run and its findings into the Turso SQL store.
pub(crate) fn persist_check_run(
    root: &Path,
    scope: ScanScope,
    summary: &AuditSummary,
    findings: &[Finding],
) {
    let store = match SyncStore::open_for_repo(root) {
        Ok(store) => store,
        Err(err) => {
            debug_store_log("open store for check run", &err);
            return;
        }
    };
    let scope_label = match scope {
        ScanScope::FullRepo => "full",
        ScanScope::ChangedOnly => "changed",
    };
    let git_sha = read_git_head_fast(root);
    if let Err(err) = store.record_check_run(scope_label, summary, findings, git_sha.as_deref()) {
        debug_store_log("record check run", &err);
    }
}

/// Best-effort persistence of a completed `gate` receipt into the Turso SQL store.
pub(crate) fn persist_gate_receipt(root: &Path, receipt: &VerificationReceipt) {
    let store = match SyncStore::open_for_repo(root) {
        Ok(store) => store,
        Err(err) => {
            debug_store_log("open store for gate receipt", &err);
            return;
        }
    };
    if let Err(err) = store.record_gate_receipt(receipt) {
        debug_store_log("record gate receipt", &err);
    }
}

fn read_optional_git_file(path: &Path) -> Option<String> {
    match fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => {
            debug_store_log(&format!("read '{}'", path.display()), &err);
            None
        }
    }
}

fn debug_store_log(context: &str, err: &dyn std::fmt::Display) {
    if env_flag("DEBUG_STORE")
        && unsloppy_sys::write_stream(
            unsloppy_sys::OutputStream::Stderr,
            &format!("unsloppy-store: {context}: {err}\n"),
        )
        .is_err()
    {
        // Ignore secondary stderr write failures while logging optional store diagnostics.
    }
}

fn read_git_head_fast(root: &Path) -> Option<String> {
    let dot_git = root.join(".git");
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else if dot_git.is_file() {
        let raw = read_optional_git_file(&dot_git)?;
        let target = raw.trim().strip_prefix("gitdir:")?.trim();
        let path = PathBuf::from(target);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    } else {
        return None;
    };

    let head_raw = read_optional_git_file(&git_dir.join("HEAD"))?;
    let head = head_raw.trim();
    if let Some(rel_ref) = head.strip_prefix("ref:") {
        let rel_ref = rel_ref.trim();
        if let Some(sha) = read_optional_git_file(&git_dir.join(rel_ref)) {
            let trimmed = sha.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
        let common_dir = match read_optional_git_file(&git_dir.join("commondir")) {
            Some(c) => {
                let rel = PathBuf::from(c.trim());
                if rel.is_absolute() {
                    rel
                } else {
                    git_dir.join(rel)
                }
            }
            None => git_dir,
        };
        if let Some(sha) = read_optional_git_file(&common_dir.join(rel_ref)) {
            let trimmed = sha.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
        if let Some(packed) = read_optional_git_file(&common_dir.join("packed-refs")) {
            for line in packed.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with('^') {
                    continue;
                }
                if let Some((sha, name)) = line.split_once(' ')
                    && name.trim() == rel_ref
                    && !sha.is_empty()
                {
                    return Some(sha.to_owned());
                }
            }
        }
        return None;
    }
    (!head.is_empty()).then(|| head.to_owned())
}

fn file_metadata_stamp(path: &Path) -> String {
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
}

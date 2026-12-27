//! Content-addressed companion result cache stored in the user's OS cache directory
//! (`$XDG_CACHE_HOME/unsloppy/companions/<repo-hash>-v1.json`, falling back to `dirs::cache_dir()`).
//!
//! External companions (`cargo-deslopfy`, `deslop-please`, `tokensave`, Rust ecosystem tools,
//! and `anti-slop`) can take 5–10s per run on large workspaces while native D0 checks finish in
//! ~300ms. Keying each companion's parsed findings by a fast metadata fingerprint (`path + len +
//! mtime` per relevant language/config surface) turns repeat runs, `--verbose` re-checks, doc-only
//! edits, and `gate` after `check` into <1ms cache hits without ever masking real code changes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use core_contract::config::env_flag_with_legacy;
use core_contract::hash::fnv1a_64_hex;
use core_contract::types::{Finding, Lang, RepoConfig};
use core_io::atomic_write;
use core_scanner::walker::ScannedFile;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::runner::ScanScope;

const CACHE_SCHEMA_VERSION: u32 = 1;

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

fn cache_file_path(root: &Path) -> PathBuf {
    let canonical = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
    let repo_key = fnv1a_64_hex(canonical.to_string_lossy().as_bytes());
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::cache_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("unsloppy")
        .join("companions")
        .join(format!("{repo_key}-v{CACHE_SCHEMA_VERSION}.json"))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CompanionCacheFile {
    schema_version: u32,
    entries: BTreeMap<String, CachedToolEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CachedToolEntry {
    fingerprint: String,
    findings: Vec<Finding>,
}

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
        let enabled = !env_flag_with_legacy("NO_CACHE") && root.join(".git").exists();
        if !enabled {
            return Self::default();
        }

        let scope_tag = match scope {
            ScanScope::FullRepo => "full",
            ScanScope::ChangedOnly => "changed",
        };
        let deep_findings = env_flag_with_legacy("DEEP_FINDINGS");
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
        for state_dir in [".unsloppy", ".deslop"] {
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
    let Ok(entries) = fs::read_dir(&audit_dir) else {
        return;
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

/// Loads cached companion entries from the user's OS cache directory (never modifying the repo tree).
#[must_use]
pub(crate) fn load_companion_cache(root: &Path) -> BTreeMap<String, (String, Vec<Finding>)> {
    let path = cache_file_path(root);
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<CompanionCacheFile>(&raw) else {
        return BTreeMap::new();
    };
    if parsed.schema_version != CACHE_SCHEMA_VERSION {
        return BTreeMap::new();
    }
    parsed
        .entries
        .into_iter()
        .map(|(k, v)| (k, (v.fingerprint, v.findings)))
        .collect()
}

/// Persists updated companion cache entries atomically outside the git working tree.
pub(crate) fn save_companion_cache(root: &Path, entries: BTreeMap<String, (String, Vec<Finding>)>) {
    let payload = CompanionCacheFile {
        schema_version: CACHE_SCHEMA_VERSION,
        entries: entries
            .into_iter()
            .map(|(k, (fingerprint, findings))| {
                (
                    k,
                    CachedToolEntry {
                        fingerprint,
                        findings,
                    },
                )
            })
            .collect(),
    };
    let Ok(json) = serde_json::to_string(&payload) else {
        return;
    };
    let _ = atomic_write(&cache_file_path(root), json.as_bytes());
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
        assert!(is_rust_eco_input_path("crates/core-io/Cargo.toml"));
        assert!(is_rust_eco_input_path("Cargo.lock"));
        assert!(is_rust_eco_input_path("deny.toml"));
        assert!(is_rust_eco_input_path("supply-chain/audits.toml"));
        assert!(is_rust_eco_input_path(".config/hakari.toml"));
        assert!(!is_rust_eco_input_path("crates/core-io/src/lib.rs"));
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
        assert!(!is_antislop_input_path("crates/core-io/src/exec.rs"));
        assert!(!is_antislop_input_path("Cargo.lock"));
    }
}

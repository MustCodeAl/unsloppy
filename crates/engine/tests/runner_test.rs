//! Integration tests for `unsloppy-engine` gate orchestration.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use tempfile::TempDir;

use unsloppy_engine::pack::{
    CompanionMode, DoctorCheck, FailFastMode, GateContext, InitAction, LanguagePack, PackScan,
    ScanContext,
};
use unsloppy_engine::runner::{CachePolicy, CheckOptions, GateOptions, run_check, run_gate};
use unsloppy_scan::walker::read_file_text;
use unsloppy_schema::types::{
    CodeAssumptions, Finding, Lang, Layer, Phase, RuleProbe, RuleSpec, Severity, Status,
    StepResult, StrictMode,
};
use unsloppy_store::repo_db_path;

struct FakePack {
    build_status: Status,
}

impl LanguagePack for FakePack {
    fn lang(&self) -> Lang {
        Lang::Rust
    }
    fn rules(&self) -> &'static [RuleSpec] {
        &[]
    }
    fn rule_probes(&self) -> &'static [RuleProbe] {
        &[]
    }
    fn detect(&self, root: &Path) -> bool {
        root.join("Cargo.toml").is_file()
    }
    fn scan_static(&self, _ctx: &ScanContext<'_>) -> PackScan {
        PackScan::default()
    }
    fn run_build_steps(&self, ctx: &GateContext<'_>) -> Vec<StepResult> {
        if ctx.skip_steps.iter().any(|s| s == "fake_step") {
            return Vec::new();
        }
        vec![StepResult {
            name: "fake_step".to_string(),
            layer: Layer::BuildD1,
            status: self.build_status,
            duration_ms: 5,
            summary: "fake step outcome".to_string(),
            details: Vec::new(),
            test_counts: None,
        }]
    }
    fn doctor_probes(&self, _root: &Path) -> Vec<DoctorCheck> {
        Vec::new()
    }
    fn init_actions(&self, _root: &Path) -> Vec<InitAction> {
        Vec::new()
    }
}

#[test]
fn runner_gate_honors_pass_degraded_and_skip_tainting() {
    let tmp = tempfile::tempdir().expect("create temp directory");
    let dir = tmp.path().to_path_buf();
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n")
        .expect("write test fixture file");

    let pass_pack = FakePack {
        build_status: Status::Pass,
    };
    let opts = GateOptions {
        phase: Phase::PostBuild,
        lang_filter: None,
        skip_steps: Vec::new(),
        with_steps: Vec::new(),
        fail_fast: FailFastMode::RunAll,
        receipt_path: Some(".deslop/receipt.json".to_string()),
        strict: StrictMode::Standard,
        timeout_secs: None,
        only_steps: Vec::new(),
        today_ymd: "2026-12-10".to_string(),
        generated_at: "2026-12-10T10:00:00Z".to_string(),
        jobs: None,
    };
    let rep = run_gate(&dir, opts.clone(), &[&pass_pack]).expect("run_gate should succeed");
    assert_eq!(rep.receipt.status, Status::Pass);
    assert!(rep.passed());
    assert!(rep.is_clean());
    assert!(!rep.receipt.tainted);
    assert!(dir.join(".deslop/receipt.json").is_file());

    let deg_pack = FakePack {
        build_status: Status::Degraded,
    };
    let rep_deg = run_gate(&dir, opts.clone(), &[&deg_pack]).expect("run_gate should succeed");
    assert_eq!(rep_deg.receipt.status, Status::Degraded);
    assert!(rep_deg.passed());
    assert!(rep_deg.receipt.tainted);

    let mut strict_deg_opts = opts.clone();
    strict_deg_opts.strict = StrictMode::Strict;
    let rep_deg_strict =
        run_gate(&dir, strict_deg_opts, &[&deg_pack]).expect("run_gate should succeed");
    assert_eq!(rep_deg_strict.receipt.status, Status::Degraded);
    assert!(!rep_deg_strict.passed());
    assert!(!rep_deg_strict.is_clean());

    let mut only_opts = opts.clone();
    only_opts.only_steps = vec!["static_audit".to_string()];
    only_opts.timeout_secs = Some(30);
    let rep_only = run_gate(&dir, only_opts, &[&pass_pack]).expect("run_gate should succeed");
    assert!(rep_only.receipt.tainted);
    assert_eq!(
        rep_only.receipt.skipped_steps,
        vec!["--only:static_audit".to_string()]
    );

    let mut skip_opts = opts;
    skip_opts.skip_steps = vec!["fake_step".to_string()];
    let rep_skip = run_gate(&dir, skip_opts, &[&pass_pack]).expect("run_gate should succeed");
    assert!(rep_skip.receipt.tainted);
}

struct CountingCachePack {
    file_scans: AtomicUsize,
}

impl CountingCachePack {
    const fn new() -> Self {
        Self {
            file_scans: AtomicUsize::new(0),
        }
    }

    fn scans(&self) -> usize {
        self.file_scans.load(Ordering::SeqCst)
    }

    fn scan_one_file(file: &unsloppy_scan::walker::ScannedFile) -> PackScan {
        let mut findings = Vec::new();
        if let Some(text) = read_file_text(file) {
            for (idx, line) in text.lines().enumerate() {
                if line.contains("TRIGGER_CACHE_RULE") {
                    findings.push(Finding {
                        rule_id: "RUST_TEST_CACHE_MARKER".to_owned(),
                        lang: Lang::Rust,
                        layer: Layer::StaticD0,
                        severity: Severity::Error,
                        file: file.rel_path.clone(),
                        line: idx + 1,
                        what: "Synthetic marker triggered".to_owned(),
                        why: "Proves per-file D0 cache roundtrip parity".to_owned(),
                        fix: "Remove TRIGGER_CACHE_RULE".to_owned(),
                        snippet: line.trim().to_owned(),
                    });
                }
            }
        }
        PackScan {
            findings,
            assumptions: CodeAssumptions::default(),
        }
    }
}

impl LanguagePack for CountingCachePack {
    fn lang(&self) -> Lang {
        Lang::Rust
    }
    fn rules(&self) -> &'static [RuleSpec] {
        &[]
    }
    fn rule_probes(&self) -> &'static [RuleProbe] {
        &[]
    }
    fn detect(&self, root: &Path) -> bool {
        root.join("Cargo.toml").is_file()
    }
    fn scan_static(&self, ctx: &ScanContext<'_>) -> PackScan {
        let mut merged = PackScan::default();
        for file in ctx.files.iter().filter(|f| f.lang == Lang::Rust) {
            self.file_scans.fetch_add(1, Ordering::SeqCst);
            merged.findings.extend(Self::scan_one_file(file).findings);
        }
        merged
    }
    fn supports_per_file_cache(&self) -> bool {
        true
    }
    fn scan_static_subset(
        &self,
        ctx: &ScanContext<'_>,
        target_indices: &[usize],
    ) -> Vec<(String, PackScan)> {
        target_indices
            .iter()
            .filter_map(|&i| ctx.files.get(i))
            .filter(|f| f.lang == Lang::Rust)
            .map(|file| {
                self.file_scans.fetch_add(1, Ordering::SeqCst);
                (file.rel_path.clone(), Self::scan_one_file(file))
            })
            .collect()
    }
    fn run_build_steps(&self, _ctx: &GateContext<'_>) -> Vec<StepResult> {
        Vec::new()
    }
    fn doctor_probes(&self, _root: &Path) -> Vec<DoctorCheck> {
        Vec::new()
    }
    fn init_actions(&self, _root: &Path) -> Vec<InitAction> {
        Vec::new()
    }
}

fn cleanup_cache_db(dir: &Path) {
    let db = repo_db_path(dir);
    for candidate in [
        db.clone(),
        db.with_extension("db-wal"),
        db.with_extension("db-shm"),
    ] {
        if candidate.exists() {
            assert!(
                fs::remove_file(&candidate).is_ok(),
                "failed to remove test store file {}",
                candidate.display()
            );
        }
    }
}

fn setup_cached_repo() -> std::io::Result<TempDir> {
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path();
    cleanup_cache_db(dir);
    fs::create_dir_all(dir.join("src"))?;
    fs::write(
        dir.join("unsloppy.toml"),
        "languages = [\"rust\"]\nmax_prod_file_lines = 500\n",
    )?;
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"cache-demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )?;
    fs::write(
        dir.join("src/a.rs"),
        "pub fn alpha() { /* TRIGGER_CACHE_RULE */ }\n",
    )?;
    fs::write(dir.join("src/b.rs"), "pub fn beta() -> i32 { 1 }\n")?;
    Ok(tmp)
}

#[test]
fn incremental_d0_cache_matches_cold_and_invalidates_on_single_edit_and_config() {
    let tmp = setup_cached_repo().expect("setup cached test repo");
    let dir = tmp.path();
    let pack = CountingCachePack::new();
    let packs: [&dyn LanguagePack; 1] = [&pack];

    let mut opts = CheckOptions::default_now();
    opts.companion_mode = CompanionMode::Skip;
    opts.cache_mode = CachePolicy::Auto;

    // 1. Cold run populates file_scan_cache.
    let cold = run_check(dir, &opts, &packs).expect("run_check should succeed");
    assert!(
        cold.cache_stats.enabled,
        "cache must enable when unsloppy.toml exists"
    );
    assert_eq!(cold.cache_stats.file_hits, 0);
    assert!(cold.cache_stats.file_misses > 0);
    let cold_pack_scans = pack.scans();
    assert!(
        cold_pack_scans >= 3,
        "expected Cargo.toml + src/a.rs + src/b.rs scans"
    );
    assert!(
        cold.findings
            .iter()
            .any(|f| f.rule_id == "RUST_TEST_CACHE_MARKER" && f.file == "src/a.rs")
    );

    // 2. Warm run returns identical findings with zero misses and zero pack re-scans.
    let warm = run_check(dir, &opts, &packs).expect("run_check should succeed");
    assert!(warm.cache_stats.enabled);
    assert_eq!(warm.cache_stats.file_misses, 0);
    assert!(warm.cache_stats.file_hits >= cold_pack_scans);
    assert_eq!(
        pack.scans(),
        cold_pack_scans,
        "warm run must not re-scan cached pack files"
    );
    assert_eq!(warm.findings, cold.findings);

    // 3. Single-file edit invalidates only the edited file.
    fs::write(
        dir.join("src/b.rs"),
        "pub fn beta_updated() -> i32 { /* TRIGGER_CACHE_RULE */ 42 }\n",
    )
    .expect("write test fixture file");
    let after_edit = run_check(dir, &opts, &packs).expect("run_check should succeed");
    assert!(after_edit.cache_stats.enabled);
    assert!(
        after_edit.cache_stats.file_hits > 0,
        "unedited files must remain cache hits"
    );
    assert_eq!(
        pack.scans(),
        cold_pack_scans + 1,
        "only the single edited Rust file should be re-scanned by the pack"
    );
    assert!(after_edit.findings.iter().any(|f| f.file == "src/a.rs"));
    assert!(after_edit.findings.iter().any(|f| f.file == "src/b.rs"));

    // 4. Config change updates engine_epoch and invalidates all cached entries.
    let scans_before_cfg = pack.scans();
    fs::write(
        dir.join("unsloppy.toml"),
        "languages = [\"rust\"]\nmax_prod_file_lines = 450\n",
    )
    .expect("write test fixture file");
    let after_cfg = run_check(dir, &opts, &packs).expect("run_check should succeed");
    assert!(after_cfg.cache_stats.enabled);
    assert_eq!(
        after_cfg.cache_stats.file_hits, 0,
        "config edit must invalidate cached entries"
    );
    assert_eq!(pack.scans(), scans_before_cfg + cold_pack_scans);
    assert_eq!(after_cfg.findings, after_edit.findings);

    // 5. CachePolicy::Disabled bypasses cache and matches warm results.
    let scans_before_disabled = pack.scans();
    let mut disabled_opts = opts;
    disabled_opts.cache_mode = CachePolicy::Disabled;
    let disabled = run_check(dir, &disabled_opts, &packs).expect("run_check should succeed");
    assert!(!disabled.cache_stats.enabled);
    assert_eq!(disabled.cache_stats.file_hits, 0);
    assert_eq!(pack.scans(), scans_before_disabled + cold_pack_scans);
    assert_eq!(disabled.findings, after_cfg.findings);

    cleanup_cache_db(dir);
}

#[test]
fn unsloppy_no_cache_env_bypasses_turso_file_scan_cache() {
    if let Ok(child_dir) = std::env::var("UNSLOPPY_TEST_NO_CACHE_DIR") {
        let pack = CountingCachePack::new();
        let packs: [&dyn LanguagePack; 1] = [&pack];
        let mut opts = CheckOptions::default_now();
        opts.companion_mode = CompanionMode::Skip;
        opts.cache_mode = CachePolicy::Auto;
        let rep =
            run_check(Path::new(&child_dir), &opts, &packs).expect("run_check should succeed");
        assert!(
            !rep.cache_stats.enabled,
            "UNSLOPPY_NO_CACHE=1 must disable cache"
        );
        assert_eq!(rep.cache_stats.file_hits, 0);
        assert!(
            pack.scans() >= 3,
            "UNSLOPPY_NO_CACHE=1 must re-scan files directly"
        );
        return;
    }

    let tmp = setup_cached_repo().expect("setup cached test repo");
    let dir = tmp.path();
    let pack = CountingCachePack::new();
    let packs: [&dyn LanguagePack; 1] = [&pack];
    let mut opts = CheckOptions::default_now();
    opts.companion_mode = CompanionMode::Skip;
    let warm_seed = run_check(dir, &opts, &packs).expect("run_check should succeed");
    assert!(warm_seed.cache_stats.enabled);

    let exe = std::env::current_exe().expect("resolve current test executable path");
    let status = Command::new(exe)
        .args([
            "--exact",
            "unsloppy_no_cache_env_bypasses_turso_file_scan_cache",
        ])
        .env("UNSLOPPY_NO_CACHE", "1")
        .env("UNSLOPPY_TEST_NO_CACHE_DIR", dir)
        .status()
        .expect("run subprocess command");
    cleanup_cache_db(dir);
    assert!(
        status.success(),
        "child process with UNSLOPPY_NO_CACHE=1 must bypass cache"
    );
}

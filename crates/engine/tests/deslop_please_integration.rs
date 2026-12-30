//! Integration tests for `deslop-please` v0.3.0+ multi-language manifest detection,
//! `--ignore` mapping, `.deslop-please.allow` stale-entry surfacing, and D1 gate execution.

use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::BuildHasher;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use unsloppy_engine::companion_deslop_please::{
    deslop_please_ignore_lints, parse_deslop_please_json, parse_semver_triple, probe_deslop_please,
    run_deslop_please_gate_step, rust_deslop_please_cfg_args,
};
use unsloppy_engine::pack::ProbeLevel;
use unsloppy_engine::runner::{CheckOptions, run_check};
use unsloppy_schema::types::{DefaultFeaturesMode, Lang, RepoConfig, RustFeatureSelection, Status};
use unsloppy_sys::probe_tool;

static DP_TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn cleanup_dir(dir: &Path) {
    if let Err(err) = fs::remove_dir_all(dir) {
        assert_eq!(
            err.kind(),
            io::ErrorKind::NotFound,
            "failed to remove temp dir {}: {err}",
            dir.display()
        );
    }
}

fn fresh_temp_dir(label: &str) -> std::path::PathBuf {
    let id = DP_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let entropy = RandomState::new().hash_one((label, std::process::id(), id));
    let dir = std::env::temp_dir().join(format!(
        "unsloppy-dp-int-{label}-{}-{id}-{entropy:x}",
        std::process::id()
    ));
    cleanup_dir(&dir);
    assert!(
        fs::create_dir_all(&dir).is_ok(),
        "failed to create temp dir {}",
        dir.display()
    );
    dir
}

#[test]
fn covers_all_seven_lints_guidance_and_ignore_mapping() {
    let all_rules = [
        "DESLOP_PLEASE_MODULE_CYCLE",
        "DESLOP_PLEASE_TANGLE",
        "DESLOP_PLEASE_FIELD_LEAK",
        "DESLOP_PLEASE_SHALLOW_MODULE",
        "DESLOP_PLEASE_WIDE_DIRECTORY",
        "DESLOP_PLEASE_LONG_FILE",
        "DESLOP_PLEASE_TIME_IN_TEST",
    ];
    let ignored = deslop_please_ignore_lints(all_rules);
    assert_eq!(
        ignored,
        vec![
            "field-leak",
            "long-file",
            "module-cycle",
            "shallow-module",
            "tangle",
            "time-in-test",
            "wide-directory",
        ]
    );

    let json = r#"{
        "ok": false,
        "count": 7,
        "fixed_allowed": 0,
        "diagnostics": [
            {"lint":"module-cycle","key":"k1","message":"m1","notes":[],"file":"src/a.rs","line":1},
            {"lint":"tangle","key":"k2","message":"m2","notes":[],"file":"src/b.rs","line":2},
            {"lint":"field-leak","key":"k3","message":"m3","notes":[],"file":"src/c.go","line":3},
            {"lint":"shallow-module","key":"k4","message":"m4","notes":[],"file":"src/d.ts","line":4},
            {"lint":"wide-directory","key":"k5","message":"m5","notes":[],"file":"src/e.py","line":5},
            {"lint":"long-file","key":"k6","message":"m6","notes":[],"file":"src/f.swift","line":6},
            {"lint":"time-in-test","key":"k7","message":"m7","notes":[],"file":"src/g.cpp","line":7}
        ]
    }"#;
    let findings = parse_deslop_please_json(std::path::Path::new("/repo"), json);
    assert_eq!(findings.len(), 7);
    for (idx, f) in findings.iter().enumerate() {
        assert_eq!(f.rule_id, all_rules[idx]);
        assert!(!f.why.is_empty(), "missing why for {}", f.rule_id);
        assert!(!f.fix.is_empty(), "missing fix for {}", f.rule_id);
    }
    assert_eq!(findings[2].lang, Lang::Go);
    assert_eq!(findings[3].lang, Lang::TypeScript);
    assert_eq!(findings[4].lang, Lang::Agnostic);
}

#[test]
fn builds_rust_feature_and_target_args_cleanly() {
    let all = RepoConfig {
        rust_feature_selection: RustFeatureSelection::AllFeatures,
        rust_target: Some("aarch64-apple-darwin".to_string()),
        ..RepoConfig::default()
    };
    assert_eq!(
        rust_deslop_please_cfg_args(&all),
        vec!["--all-features", "--target", "aarch64-apple-darwin"]
    );

    let sel = RepoConfig {
        rust_feature_selection: RustFeatureSelection::Selected {
            default_features: DefaultFeaturesMode::IncludeDefault,
            features: vec!["serde".to_string()],
        },
        ..RepoConfig::default()
    };
    assert_eq!(
        rust_deslop_please_cfg_args(&sel),
        vec!["--features", "serde"]
    );
}

#[test]
fn live_deslop_please_v03_gate_and_check_integration() {
    let dir = fresh_temp_dir("live-rust");
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"dp-live\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("write test fixture file");
    fs::write(dir.join("src/lib.rs"), "pub fn ok() -> usize { 1 }\n")
        .expect("write test fixture file");
    fs::write(
        dir.join(".deslop-please.allow"),
        "module-cycle dp_live::a,dp_live::b\n",
    )
    .expect("write test fixture file");

    let doc = probe_deslop_please(&dir);
    assert_eq!(doc.name, "deslop-please");
    match probe_tool("deslop-please", "--version", std::path::Path::new(".")) {
        None => {
            assert_eq!(doc.level, ProbeLevel::Degraded);
        }
        Some(ver) if parse_semver_triple(&ver).is_some_and(|v| v < (0, 3, 0)) => {
            assert_eq!(doc.level, ProbeLevel::Degraded);
        }
        Some(_) => {
            assert_eq!(doc.level, ProbeLevel::Healthy);

            // D1 gate step passes and surfaces stale allowlist note.
            let cfg = RepoConfig {
                disabled_rules: vec!["DESLOP_PLEASE_WIDE_DIRECTORY".to_string()],
                ..RepoConfig::default()
            };
            let step = run_deslop_please_gate_step("rust_deslop_please", "rust", &dir, &cfg);
            assert_eq!(step.status, Status::Pass, "details: {:?}", step.details);
            assert!(
                step.details
                    .iter()
                    .any(|line| line.contains("allowed entry") || line.starts_with("note:")),
                "expected stale allowlist note in details, got: {:?}",
                step.details
            );

            // `run_check` surfaces DESLOP_PLEASE_FIXED_ALLOWED when not disabled.
            let rep = run_check(&dir, &CheckOptions::default_now(), &[])
                .expect("run_check should succeed");
            assert!(
                rep.findings
                    .iter()
                    .any(|f| f.rule_id == "DESLOP_PLEASE_FIXED_ALLOWED"),
                "expected DESLOP_PLEASE_FIXED_ALLOWED finding, got: {:?}",
                rep.findings
            );

            // Go & TS D1 gate steps work cleanly with `--lang go` / `--lang typescript`.
            let go_dir = fresh_temp_dir("live-go");
            fs::write(go_dir.join("go.mod"), "module example.com/demo\ngo 1.22\n")
                .expect("write test fixture file");
            fs::write(go_dir.join("main.go"), "package main\nfunc main() {}\n")
                .expect("write test fixture file");
            let go_step = run_deslop_please_gate_step("go_deslop_please", "go", &go_dir, &cfg);
            assert_eq!(
                go_step.status,
                Status::Pass,
                "go details: {:?}",
                go_step.details
            );

            let ts_dir = fresh_temp_dir("live-ts");
            fs::create_dir_all(ts_dir.join("src")).expect("create test directory");
            fs::write(ts_dir.join("package.json"), "{\"name\":\"demo\"}\n")
                .expect("write test fixture file");
            fs::write(ts_dir.join("src/index.ts"), "export const v = 1;\n")
                .expect("write test fixture file");
            let ts_step =
                run_deslop_please_gate_step("ts_deslop_please", "typescript", &ts_dir, &cfg);
            assert_eq!(
                ts_step.status,
                Status::Pass,
                "ts details: {:?}",
                ts_step.details
            );

            cleanup_dir(&go_dir);
            cleanup_dir(&ts_dir);
        }
    }

    cleanup_dir(&dir);
}

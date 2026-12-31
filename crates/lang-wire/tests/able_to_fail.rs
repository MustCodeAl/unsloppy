//! "Able to fail" verification proof for all 4 cross-language `WIRE_*` rules driven by `WirePack::rule_probes()`.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use unsloppy_engine::pack::{LanguagePack, ScanContext};
use unsloppy_lang_wire::WirePack;
use unsloppy_lang_wire::rules_catalog::WIRE_RULES;
use unsloppy_scan::walker::discover_files;
use unsloppy_schema::config::load_repo_config;
use unsloppy_schema::types::Finding;

static WIRE_SEQ: AtomicU64 = AtomicU64::new(0);

fn scan_wire_fixture(files: &[(&str, &str)]) -> Result<Vec<Finding>, Box<dyn std::error::Error>> {
    let seq = WIRE_SEQ.fetch_add(1, Ordering::Relaxed);
    let root: PathBuf =
        std::env::temp_dir().join(format!("deslop-wire-atf-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root)?;
    for (rel, body) in files {
        let full = root.join(rel);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&full, body)?;
    }
    let cfg = load_repo_config(&root)?;
    let discovered = discover_files(&root, &cfg);
    let pack = WirePack;
    let ctx = ScanContext {
        root: &root,
        files: &discovered,
        config: &cfg,
    };
    let findings = pack.scan_static(&ctx).findings;
    let _ = fs::remove_dir_all(&root);
    Ok(findings)
}

#[test]
fn all_4_wire_rules_prove_able_to_fail_and_pass_clean() {
    let probes = WirePack.rule_probes();
    let tested_ids: BTreeSet<&str> = probes.iter().map(|p| p.rule_id).collect();
    let catalog_ids: BTreeSet<&str> = WIRE_RULES.iter().map(|r| r.id).collect();
    assert_eq!(tested_ids, catalog_ids);

    for probe in probes {
        let bad = scan_wire_fixture(probe.bad_files).expect("scanner should succeed");
        assert!(
            bad.iter().any(|f| f.rule_id == probe.rule_id),
            "Rule {} failed on broken wire fixture: {bad:?}",
            probe.rule_id
        );

        let good = scan_wire_fixture(probe.good_files).expect("scanner should succeed");
        assert!(
            !good.iter().any(|f| f.rule_id == probe.rule_id),
            "Rule {} false-fired on clean wire fixture: {good:?}",
            probe.rule_id
        );
    }
}

#[test]
fn wire_catches_go_raw_api_calls_outside_ui_directory() {
    let hits = scan_wire_fixture(&[
        ("unsloppy.toml", "wire_client_dirs = [\"internal/rpc\"]\n"),
        (
            "desktop/client_view.go",
            "package desktop\nimport \"net/http\"\nfunc Load() { _, _ = http.Get(\"/api/v1/tasks\") }\n",
        ),
        (
            "internal/rpc/client.go",
            "package rpc\nimport \"net/http\"\nfunc Load() { _, _ = http.Get(\"/api/v1/tasks\") }\n",
        ),
    ])
    .expect("scanner should succeed");
    assert_eq!(hits.len(), 1, "hits: {hits:?}");
    assert_eq!(hits[0].rule_id, "WIRE_RAW_RPC_CALL");
    assert_eq!(hits[0].file, "desktop/client_view.go");
}

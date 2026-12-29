//! Integration tests for `unsloppy-store` covering async Turso SQL persistence,
//! filtering, pruning, schema validation, concurrent companion upserts, and sync/async bridging.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;

use unsloppy_schema::types::{
    AuditSummary, CodeAssumptions, Finding, Lang, Layer, Severity, Status, TestCounts,
    VerificationReceipt,
};
use unsloppy_store::{
    MAX_RETAINED_RUNS, SCHEMA_KIND, SCHEMA_VERSION, StoreError, SyncStore, UnsloppyStore,
    repo_db_path,
};

type TestResult = Result<(), Box<dyn Error>>;

fn sample_finding(
    rule_id: &str,
    lang: Lang,
    layer: Layer,
    severity: Severity,
    file: &str,
    line: usize,
) -> Finding {
    Finding {
        rule_id: rule_id.to_owned(),
        lang,
        layer,
        severity,
        file: file.to_owned(),
        line,
        what: format!("detected {rule_id} in {file}"),
        why: "real bug risk".to_owned(),
        fix: "apply idiomatic fix".to_owned(),
        snippet: "let x = val.unwrap();".to_owned(),
    }
}

fn sample_summary(errors: usize, warnings: usize, waived_count: usize, score: u32) -> AuditSummary {
    AuditSummary {
        files_scanned: 42,
        errors,
        warnings,
        waived_count,
        stale_waivers: 0,
        score,
        duration_ms: 185,
    }
}

fn sample_receipt(summary: AuditSummary) -> VerificationReceipt {
    VerificationReceipt {
        schema_version: 1,
        generated_at: "2026-12-27T01:00:00Z".to_owned(),
        git_head: Some("0123456789abcdef0123456789abcdef01234567".to_owned()),
        git_dirty: false,
        toolchain_versions: BTreeMap::from([("rustc".to_owned(), "1.101.0".to_owned())]),
        lockfile_hashes: BTreeMap::from([("Cargo.lock".to_owned(), "deadbeefcafebabe".to_owned())]),
        status: Status::Degraded,
        tainted: true,
        taint_reasons: vec!["optional tool missing".to_owned()],
        verified_steps: vec!["static_audit".to_owned(), "rust_fmt".to_owned()],
        failed_steps: Vec::new(),
        degraded_steps: vec!["cargo_deny".to_owned()],
        skipped_steps: Vec::new(),
        assumptions: CodeAssumptions::default(),
        audit: summary,
        tests: TestCounts {
            passed: 18,
            ignored: 1,
        },
    }
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test]
async fn memory_schema_check_run_and_finding_filters_roundtrip() -> TestResult {
    let store = UnsloppyStore::open_memory().await?;
    let findings = vec![
        sample_finding(
            "RUST_PROD_UNWRAP",
            Lang::Rust,
            Layer::StaticD0,
            Severity::Error,
            "src/api/foo_bar.rs",
            17,
        ),
        sample_finding(
            "RUST_PROD_UNWRAP",
            Lang::Rust,
            Layer::StaticD0,
            Severity::Error,
            "src/api/other.rs",
            29,
        ),
        sample_finding(
            "GO_EMPTY_ERR",
            Lang::Go,
            Layer::BuildD1,
            Severity::Warning,
            "cmd/service/main.go",
            44,
        ),
        sample_finding(
            "TS_ANY_ESCAPE",
            Lang::TypeScript,
            Layer::RuntimeD2,
            Severity::Warning,
            "web/app.ts",
            9,
        ),
        sample_finding(
            "WIRE_DRIFT",
            Lang::CrossWire,
            Layer::AiAuditA1,
            Severity::Error,
            "src/api/fooXbar.rs",
            5,
        ),
        sample_finding(
            "CORE_COMMENT_SLOP",
            Lang::Agnostic,
            Layer::StaticD0,
            Severity::Warning,
            "README.md",
            3,
        ),
    ];

    let summary = sample_summary(3, 3, 1, 74);
    let run_id = store
        .record_check_run("full", &summary, &findings, Some("abc1234"))
        .await?;
    assert!(run_id >= 1);

    let runs = store.recent_runs(10).await?;
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(run.id, run_id);
    assert_eq!(run.scope, "full");
    assert_eq!(run.verdict, "fail");
    assert_eq!(run.score, 74);
    assert_eq!(run.errors, 3);
    assert_eq!(run.warnings, 3);
    assert_eq!(run.waived, 1);
    assert_eq!(run.files_scanned, 42);
    assert_eq!(run.duration_ms, 185);
    assert_eq!(run.git_sha.as_deref(), Some("abc1234"));
    assert!(run.tainted);
    assert!(run.receipt_json.is_none());

    let all = store.latest_findings(None, None, 50).await?;
    assert_eq!(all, findings);

    let by_rule = store
        .latest_findings(Some("RUST_PROD_UNWRAP"), None, 50)
        .await?;
    assert_eq!(by_rule.len(), 2);
    assert!(by_rule.iter().all(|f| f.rule_id == "RUST_PROD_UNWRAP"));

    // Verify `instr` treats `_` literally and does not match `fooXbar.rs`.
    let by_file = store.latest_findings(None, Some("foo_bar"), 50).await?;
    assert_eq!(by_file.len(), 1);
    assert_eq!(by_file[0].file, "src/api/foo_bar.rs");

    let combined_limited = store
        .latest_findings(Some("RUST_PROD_UNWRAP"), Some("src/api"), 1)
        .await?;
    assert_eq!(combined_limited.len(), 1);
    assert_eq!(combined_limited[0].file, "src/api/foo_bar.rs");

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test]
async fn gate_receipt_roundtrip_preserves_latest_check_findings() -> TestResult {
    let store = UnsloppyStore::open_memory().await?;
    let check_findings = vec![sample_finding(
        "RUST_PROD_UNWRAP",
        Lang::Rust,
        Layer::StaticD0,
        Severity::Error,
        "src/lib.rs",
        12,
    )];
    store
        .record_check_run(
            "changed",
            &sample_summary(1, 0, 0, 90),
            &check_findings,
            Some("deadbeef"),
        )
        .await?;

    let receipt = sample_receipt(sample_summary(0, 1, 0, 96));
    let gate_id = store.record_gate_receipt(&receipt).await?;
    assert!(gate_id >= 2);

    let runs = store.recent_runs(5).await?;
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].id, gate_id);
    assert_eq!(runs[0].scope, "gate");
    assert_eq!(runs[0].verdict, "degraded");
    assert!(runs[0].tainted);
    assert!(runs[0].receipt_json.is_some());
    assert_eq!(runs[1].scope, "changed");

    let raw_receipt = store.latest_gate_receipt_json().await?;
    let Some(raw_json) = raw_receipt else {
        return Err("expected latest_gate_receipt_json to return stored receipt".into());
    };
    let decoded: VerificationReceipt = serde_json::from_str(&raw_json)?;
    assert_eq!(decoded, receipt);

    // Latest check findings must remain queryable even after a gate receipt row is inserted.
    let latest = store.latest_findings(None, None, 10).await?;
    assert_eq!(latest, check_findings);

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn companion_cache_concurrent_upserts_preserve_distinct_tools() -> TestResult {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("concurrent.db");
    let store = UnsloppyStore::open_file(&db_path).await?;

    let tools = [
        ("deslopfy", "fp-deslopfy-1", "DESLOPFY_CLONE"),
        ("rust_eco", "fp-rust-eco-1", "RUST_AUDIT_ADVISORY"),
        ("deslop_please", "fp-please-1", "DESLOP_PLEASE_CYCLE"),
        ("tokensave", "fp-tokensave-1", "TOKENSAVE_DEAD_CODE"),
        ("antislop", "fp-antislop-1", "ANTISLOP_COPY"),
    ];

    let mut handles = Vec::new();
    for (tool, fp, rule) in tools {
        let handle_store = store.clone();
        let finding = sample_finding(
            rule,
            Lang::Rust,
            Layer::StaticD0,
            Severity::Warning,
            "src/lib.rs",
            8,
        );
        handles.push(tokio::spawn(async move {
            handle_store
                .upsert_companion_entry(tool, fp, &[finding])
                .await
        }));
    }

    for handle in handles {
        handle.await??;
    }

    // Overwrite a single tool and verify all other tool rows stay intact.
    store
        .upsert_companion_entry("deslopfy", "fp-deslopfy-2", &[])
        .await?;

    let loaded = store.load_companion_cache().await?;
    assert_eq!(loaded.len(), 5);
    assert_eq!(loaded["deslopfy"].0, "fp-deslopfy-2");
    assert!(loaded["deslopfy"].1.is_empty());
    assert_eq!(loaded["rust_eco"].0, "fp-rust-eco-1");
    assert_eq!(loaded["rust_eco"].1.len(), 1);
    assert_eq!(loaded["deslop_please"].0, "fp-please-1");
    assert_eq!(loaded["tokensave"].0, "fp-tokensave-1");
    assert_eq!(loaded["antislop"].0, "fp-antislop-1");

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test]
async fn run_pruning_keeps_latest_fifty_runs_only() -> TestResult {
    let store = UnsloppyStore::open_memory().await?;
    let total_runs = MAX_RETAINED_RUNS + 5;

    for idx in 1..=total_runs {
        let finding = sample_finding(
            "CORE_RULE",
            Lang::Agnostic,
            Layer::StaticD0,
            Severity::Warning,
            &format!("src/file_{idx}.rs"),
            idx,
        );
        store
            .record_check_run("full", &sample_summary(0, 1, 0, 99), &[finding], None)
            .await?;
    }

    let runs = store.recent_runs(100).await?;
    assert_eq!(runs.len(), MAX_RETAINED_RUNS);
    assert!(runs[0].id > runs[MAX_RETAINED_RUNS - 1].id);

    let latest = store.latest_findings(None, None, 10).await?;
    assert_eq!(latest.len(), 1);
    assert_eq!(latest[0].file, format!("src/file_{total_runs}.rs"));

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test]
async fn schema_mismatch_rejects_foreign_or_future_databases() -> TestResult {
    let dir = tempfile::tempdir()?;

    let foreign_path = dir.path().join("foreign.db");
    let foreign_str = foreign_path
        .to_str()
        .ok_or("temp foreign db path is not valid UTF-8")?;
    let foreign_db = turso::Builder::new_local(foreign_str).build().await?;
    let foreign_conn = foreign_db.connect()?;
    foreign_conn
        .execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta (key, value) VALUES ('kind', 'other-app');
             INSERT INTO meta (key, value) VALUES ('version', '1');",
        )
        .await?;
    drop(foreign_conn);
    drop(foreign_db);

    let err = UnsloppyStore::open_file(&foreign_path).await;
    assert!(matches!(err, Err(StoreError::SchemaMismatch { .. })));

    let future_path = dir.path().join("future.db");
    let future_str = future_path
        .to_str()
        .ok_or("temp future db path is not valid UTF-8")?;
    let future_db = turso::Builder::new_local(future_str).build().await?;
    let future_conn = future_db.connect()?;
    future_conn
        .execute_batch(&format!(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta (key, value) VALUES ('kind', '{SCHEMA_KIND}');
             INSERT INTO meta (key, value) VALUES ('version', '{}');",
            SCHEMA_VERSION + 99
        ))
        .await?;
    drop(future_conn);
    drop(future_db);

    let err = UnsloppyStore::open_file(&future_path).await;
    assert!(matches!(err, Err(StoreError::SchemaMismatch { .. })));

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[test]
fn repo_db_path_stays_outside_repository_and_is_deterministic() -> TestResult {
    let dir = tempfile::tempdir()?;
    let first = repo_db_path(dir.path());
    let second = repo_db_path(dir.path());

    assert_eq!(first, second);
    assert!(!first.starts_with(dir.path()));
    assert_eq!(first.extension().and_then(|e| e.to_str()), Some("db"));
    let rendered = first.to_string_lossy();
    assert!(rendered.contains("unsloppy"));
    assert!(rendered.contains("store"));
    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[test]
fn sync_store_roundtrips_in_plain_sync_thread() -> TestResult {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("sync-plain.db");
    let store = SyncStore::open_file(&db_path)?;

    let finding = sample_finding(
        "RUST_PROD_UNWRAP",
        Lang::Rust,
        Layer::StaticD0,
        Severity::Error,
        "src/main.rs",
        42,
    );
    store.upsert_companion_entry("deslopfy", "fp-sync-1", std::slice::from_ref(&finding))?;
    let cache = store.load_companion_cache()?;
    assert_eq!(cache.len(), 1);
    assert_eq!(cache["deslopfy"].0, "fp-sync-1");
    assert_eq!(cache["deslopfy"].1, vec![finding.clone()]);

    let run_id = store.record_check_run(
        "full",
        &sample_summary(1, 0, 0, 88),
        std::slice::from_ref(&finding),
        Some("11223344"),
    )?;
    assert!(run_id >= 1);

    let runs = store.recent_runs(5)?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, run_id);

    let latest = store.latest_findings(Some("RUST_PROD_UNWRAP"), None, 5)?;
    assert_eq!(latest, vec![finding]);

    let receipt = sample_receipt(sample_summary(0, 0, 0, 100));
    store.record_gate_receipt(&receipt)?;
    let raw = store.latest_gate_receipt_json()?;
    assert!(raw.is_some());

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test]
async fn sync_store_works_inside_current_thread_tokio_and_spawn_blocking() -> TestResult {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("sync-current-thread.db");

    // 1. Inside tokio::task::spawn_blocking (mirrors unsloppy-mcp execution).
    let blocking_path = db_path.clone();
    tokio::task::spawn_blocking(move || -> Result<(), StoreError> {
        let store = SyncStore::open_file(&blocking_path)?;
        store.upsert_companion_entry("tokensave", "fp-blocking-1", &[])?;
        store.record_check_run("changed", &sample_summary(0, 0, 0, 100), &[], None)?;
        Ok(())
    })
    .await??;

    // 2. Directly on a current-thread Tokio worker thread (must not panic).
    let direct = SyncStore::open_file(&db_path)?;
    let cache = direct.load_companion_cache()?;
    assert_eq!(cache["tokensave"].0, "fp-blocking-1");
    assert_eq!(direct.recent_runs(5)?.len(), 1);

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sync_store_works_inside_multi_thread_tokio_and_spawn_blocking() -> TestResult {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("sync-multi-thread.db");

    let blocking_path = db_path.clone();
    tokio::task::spawn_blocking(move || -> Result<(), StoreError> {
        let store = SyncStore::open_file(&blocking_path)?;
        store.upsert_companion_entry("antislop", "fp-mt-1", &[])?;
        Ok(())
    })
    .await??;

    let direct = SyncStore::open_file(&db_path)?;
    direct.upsert_companion_entry("deslop_please", "fp-mt-2", &[])?;
    let cache = direct.load_companion_cache()?;
    assert_eq!(cache.len(), 2);
    assert_eq!(cache["antislop"].0, "fp-mt-1");
    assert_eq!(cache["deslop_please"].0, "fp-mt-2");

    Ok(())
}

#[expect(
    clippy::panic_in_result_fn,
    reason = "Integration test combines `?` error propagation with standard assert macros"
)]
#[tokio::test]
async fn v1_database_migrates_non_destructively_to_v2_and_cache_tables_roundtrip() -> TestResult {
    let dir = tempfile::tempdir()?;
    let db_path = dir.path().join("legacy-v1.db");
    let db_str = db_path
        .to_str()
        .ok_or("temp v1 db path is not valid UTF-8")?;

    let v1_db = turso::Builder::new_local(db_str).build().await?;
    let v1_conn = v1_db.connect()?;
    v1_conn
        .execute_batch(&format!(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta (key, value) VALUES ('kind', '{SCHEMA_KIND}');
             INSERT INTO meta (key, value) VALUES ('version', '1');
             CREATE TABLE runs (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 created_at TEXT NOT NULL,
                 scope TEXT NOT NULL,
                 verdict TEXT NOT NULL,
                 score INTEGER NOT NULL,
                 errors INTEGER NOT NULL,
                 warnings INTEGER NOT NULL,
                 waived INTEGER NOT NULL,
                 files_scanned INTEGER NOT NULL,
                 duration_ms INTEGER NOT NULL,
                 git_sha TEXT,
                 tainted INTEGER NOT NULL,
                 receipt_json TEXT
             );
             CREATE TABLE findings (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 run_id INTEGER NOT NULL,
                 rule_id TEXT NOT NULL,
                 lang TEXT NOT NULL,
                 layer TEXT NOT NULL,
                 severity TEXT NOT NULL,
                 file TEXT NOT NULL,
                 line INTEGER NOT NULL,
                 what TEXT NOT NULL,
                 why TEXT NOT NULL,
                 fix TEXT NOT NULL,
                 snippet TEXT NOT NULL
             );
             CREATE TABLE companion_cache (
                 tool TEXT PRIMARY KEY,
                 fingerprint TEXT NOT NULL,
                 findings_json TEXT NOT NULL,
                 updated_at TEXT NOT NULL
             );
             INSERT INTO runs (created_at, scope, verdict, score, errors, warnings, waived, files_scanned, duration_ms, git_sha, tainted, receipt_json)
             VALUES ('2026-12-20T00:00:00Z', 'full', 'fail', 80, 1, 0, 0, 12, 42, 'abc123', 0, NULL);
             INSERT INTO findings (run_id, rule_id, lang, layer, severity, file, line, what, why, fix, snippet)
             VALUES (1, 'RUST_PROD_UNWRAP', 'rust', 'D0-static', 'error', 'src/lib.rs', 9, 'unwrap', 'panics', 'use ?', 'v.unwrap()');
             INSERT INTO companion_cache (tool, fingerprint, findings_json, updated_at)
             VALUES ('deslopfy', 'fp-v1', '[]', '2026-12-20T00:00:00Z');"
        ))
        .await?;
    drop(v1_conn);
    drop(v1_db);

    let migrated = UnsloppyStore::open_file(&db_path).await?;
    let runs = migrated.recent_runs(10).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, 1);
    assert_eq!(runs[0].score, 80);

    let run_findings = migrated.findings_for_run(1, 50).await?;
    assert_eq!(run_findings.len(), 1);
    assert_eq!(run_findings[0].rule_id, "RUST_PROD_UNWRAP");
    assert_eq!(run_findings[0].file, "src/lib.rs");

    let comp = migrated.load_companion_cache().await?;
    assert_eq!(
        comp.get("deslopfy").map(|(fp, _)| fp.as_str()),
        Some("fp-v1")
    );

    migrated
        .save_file_scan_entries(
            "core",
            &[
                (
                    "src/lib.rs".to_owned(),
                    "fp-a".to_owned(),
                    "{\"findings\":[]}".to_owned(),
                ),
                (
                    "src/old.rs".to_owned(),
                    "fp-old".to_owned(),
                    "{\"findings\":[]}".to_owned(),
                ),
            ],
        )
        .await?;
    migrated
        .save_file_scan_entries(
            "pack:rust",
            &[(
                "src/lib.rs".to_owned(),
                "fp-r1".to_owned(),
                "{\"findings\":[]}".to_owned(),
            )],
        )
        .await?;
    let core_before = migrated.load_file_scan_cache("core").await?;
    assert_eq!(core_before.len(), 2);
    assert_eq!(core_before["src/lib.rs"].0, "fp-a");

    let keep = BTreeSet::from(["src/lib.rs".to_owned()]);
    migrated.prune_file_scan_cache("core", &keep).await?;
    let core_after = migrated.load_file_scan_cache("core").await?;
    assert_eq!(core_after.len(), 1);
    assert!(core_after.contains_key("src/lib.rs"));
    assert!(!core_after.contains_key("src/old.rs"));
    assert_eq!(migrated.load_file_scan_cache("pack:rust").await?.len(), 1);

    migrated
        .save_tool_probe_entries(&[
            (
                "rustc".to_owned(),
                "bin-fp-1".to_owned(),
                "rustc 1.101.0".to_owned(),
            ),
            (
                "cargo".to_owned(),
                "bin-fp-2".to_owned(),
                "cargo 1.101.0".to_owned(),
            ),
        ])
        .await?;
    let probes = migrated.load_tool_probe_cache().await?;
    assert_eq!(probes.len(), 2);
    assert_eq!(
        probes["rustc"],
        ("bin-fp-1".to_owned(), "rustc 1.101.0".to_owned())
    );

    // Upsert updates existing entry cleanly and SyncStore mirrors async methods.
    let sync_path = db_path.clone();
    tokio::task::spawn_blocking(move || -> Result<(), StoreError> {
        let sync = SyncStore::open_file(&sync_path)?;
        assert_eq!(sync.findings_for_run(1, 10)?.len(), 1);
        sync.save_tool_probe_entries(&[(
            "rustc".to_owned(),
            "bin-fp-3".to_owned(),
            "rustc 1.102.0".to_owned(),
        )])?;
        let updated = sync.load_tool_probe_cache()?;
        assert_eq!(updated["rustc"].1, "rustc 1.102.0");
        let sync_core = sync.load_file_scan_cache("core")?;
        assert_eq!(sync_core.len(), 1);
        Ok(())
    })
    .await??;

    drop(migrated);
    let verify_db = turso::Builder::new_local(db_str).build().await?;
    let verify_conn = verify_db.connect()?;
    let mut rows = verify_conn
        .query("SELECT value FROM meta WHERE key = 'version'", ())
        .await?;
    let ver_row = rows.next().await?.ok_or("missing meta version row")?;
    assert_eq!(
        ver_row.get_value(0)?,
        turso::Value::Text(SCHEMA_VERSION.to_string())
    );

    Ok(())
}

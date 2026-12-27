use std::collections::BTreeSet;

use serde_json::Value;
use unsloppy_report::batch_hints::check_triage_json;
use unsloppy_report::batch_script::{
    BatchScriptFormat, BatchScriptOptions, BatchScriptScope, generate_batch_script,
};
use unsloppy_report::concurrency::build_concurrency_plan_json;
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

fn mk(
    rule_id: &str,
    lang: Lang,
    severity: Severity,
    file: &str,
    line: usize,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang,
        layer: Layer::StaticD0,
        severity,
        file: file.to_string(),
        line,
        what: format!("finding for {rule_id}"),
        why: "improves reliability and maintainability".to_string(),
        fix: format!("remediate {rule_id}"),
        snippet: snippet.to_string(),
    }
}

#[test]
fn batch_hints_map_new_beautiful_rust_core_and_ui_rules_accurately() {
    let findings = vec![
        mk(
            "RUST_DERIVABLE_STRUCT_BOUNDS",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/s1.rs",
            10,
            "pub struct Foo<T: Clone>(T);",
        ),
        mk(
            "RUST_DERIVABLE_STRUCT_BOUNDS",
            Lang::Rust,
            Severity::Warning,
            "crates/b/src/s2.rs",
            12,
            "pub struct Bar<T: Debug>(T);",
        ),
        mk(
            "RUST_PUBLIC_MISSING_DEBUG",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/d1.rs",
            4,
            "pub struct Config;",
        ),
        mk(
            "RUST_PUBLIC_MISSING_DEBUG",
            Lang::Rust,
            Severity::Warning,
            "crates/b/src/d2.rs",
            6,
            "pub enum Mode { A }",
        ),
        mk(
            "RUST_DOC_EXAMPLE_UNWRAP",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/doc.rs",
            8,
            "/// let v = f().unwrap();",
        ),
        mk(
            "RUST_DOC_EXAMPLE_UNWRAP",
            Lang::Rust,
            Severity::Warning,
            "crates/b/src/doc.rs",
            15,
            "/// let v = g().unwrap();",
        ),
        mk(
            "CORE_COMMENT_SLOP",
            Lang::Agnostic,
            Severity::Warning,
            "crates/a/src/c1.rs",
            3,
            "// Helper function",
        ),
        mk(
            "CORE_COMMENT_SLOP",
            Lang::Agnostic,
            Severity::Warning,
            "crates/b/src/c2.rs",
            9,
            "// Initialize variables",
        ),
        mk(
            "RUST_ALLOW_OVER_EXPECT",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/a1.rs",
            2,
            "#[allow(dead_code)]",
        ),
        mk(
            "RUST_ALLOW_OVER_EXPECT",
            Lang::Rust,
            Severity::Warning,
            "crates/b/src/a2.rs",
            5,
            "#[allow(dead_code)]",
        ),
        mk(
            "RUST_CUSTOM_ORD_DERIVED_EQ",
            Lang::Rust,
            Severity::Error,
            "crates/a/src/ord.rs",
            20,
            "impl Ord for Key",
        ),
        mk(
            "RUST_ERROR_ENUM_NO_ERROR_IMPL",
            Lang::Rust,
            Severity::Error,
            "crates/a/src/err.rs",
            11,
            "pub enum AppError",
        ),
        mk(
            "RUST_PUB_STD_INTO_IMPL",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/into.rs",
            14,
            "impl Into<B> for A",
        ),
        mk(
            "RUST_AD_HOC_FROM_STR",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/parse.rs",
            18,
            "pub fn from_str(s: &str)",
        ),
        mk(
            "RUST_DROP_BLOCKING",
            Lang::Rust,
            Severity::Error,
            "crates/a/src/drop.rs",
            25,
            "impl Drop for Conn",
        ),
        mk(
            "RUST_SENSITIVE_FIELD_DEBUG",
            Lang::Rust,
            Severity::Error,
            "crates/a/src/secret.rs",
            7,
            "token: String,",
        ),
        mk(
            "RUST_UNBOUNDED_CHANNEL",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/ch1.rs",
            13,
            "unbounded_channel()",
        ),
        mk(
            "RUST_UNBOUNDED_CHANNEL",
            Lang::Rust,
            Severity::Warning,
            "crates/b/src/ch2.rs",
            19,
            "unbounded_channel()",
        ),
        mk(
            "RUST_BOX_DYN_ERROR_IN_LIB",
            Lang::Rust,
            Severity::Error,
            "crates/a/src/box_err.rs",
            31,
            "Result<(), Box<dyn Error>>",
        ),
        mk(
            "RUST_STRING_ERROR_IN_LIB",
            Lang::Rust,
            Severity::Error,
            "crates/a/src/str_err.rs",
            33,
            "Result<(), String>",
        ),
        mk(
            "RUST_RAW_BOOL_PARAM",
            Lang::Rust,
            Severity::Warning,
            "crates/a/src/flag.rs",
            40,
            "pub fn run(dry: bool)",
        ),
        mk(
            "UI_LOW_CONTRAST",
            Lang::TypeScript,
            Severity::Warning,
            "web/src/card.css",
            12,
            "color: #999;",
        ),
        mk(
            "UI_LOW_CONTRAST",
            Lang::TypeScript,
            Severity::Warning,
            "web/src/nav.css",
            18,
            "color: #aaa;",
        ),
    ];

    let (_, hints_val) = check_triage_json(&findings);
    let hints = hints_val.as_array();
    assert!(hints.is_some());
    let find_rule = |id: &str| -> Option<&Value> {
        hints.and_then(|arr| arr.iter().find(|h| h["rule_id"] == id))
    };

    let expected: &[(&str, &str, &str, bool)] = &[
        (
            "RUST_DERIVABLE_STRUCT_BOUNDS",
            "mechanical-replace",
            "ast-rewrite",
            true,
        ),
        (
            "RUST_PUBLIC_MISSING_DEBUG",
            "mechanical-replace",
            "ast-rewrite",
            true,
        ),
        (
            "RUST_DOC_EXAMPLE_UNWRAP",
            "mechanical-replace",
            "python-script",
            true,
        ),
        (
            "CORE_COMMENT_SLOP",
            "mechanical-replace",
            "python-script",
            true,
        ),
        (
            "RUST_ALLOW_OVER_EXPECT",
            "mechanical-replace",
            "ast-rewrite",
            true,
        ),
        (
            "RUST_CUSTOM_ORD_DERIVED_EQ",
            "contextual-refactor",
            "symbol-refactor",
            true,
        ),
        (
            "RUST_ERROR_ENUM_NO_ERROR_IMPL",
            "contextual-refactor",
            "symbol-refactor",
            true,
        ),
        (
            "RUST_PUB_STD_INTO_IMPL",
            "structural-split",
            "symbol-refactor",
            false,
        ),
        (
            "RUST_AD_HOC_FROM_STR",
            "structural-split",
            "symbol-refactor",
            false,
        ),
        (
            "RUST_DROP_BLOCKING",
            "contextual-refactor",
            "symbol-refactor",
            true,
        ),
        (
            "RUST_SENSITIVE_FIELD_DEBUG",
            "contextual-refactor",
            "symbol-refactor",
            true,
        ),
        (
            "RUST_UNBOUNDED_CHANNEL",
            "contextual-refactor",
            "ast-rewrite",
            true,
        ),
        (
            "RUST_BOX_DYN_ERROR_IN_LIB",
            "structural-split",
            "symbol-refactor",
            false,
        ),
        (
            "RUST_STRING_ERROR_IN_LIB",
            "structural-split",
            "symbol-refactor",
            false,
        ),
        (
            "RUST_RAW_BOOL_PARAM",
            "structural-split",
            "symbol-refactor",
            false,
        ),
        (
            "UI_LOW_CONTRAST",
            "contextual-refactor",
            "batch-replace",
            true,
        ),
    ];

    for &(rule_id, patch_kind, action, parallel_safe) in expected {
        let row = find_rule(rule_id);
        assert!(row.is_some(), "missing batch hint for {rule_id}");
        if let Some(h) = row {
            assert_eq!(
                h["patch_kind"], patch_kind,
                "patch_kind mismatch for {rule_id}"
            );
            assert_eq!(h["action"], action, "action mismatch for {rule_id}");
            assert_eq!(
                h["parallel_safe"], parallel_safe,
                "parallel_safe mismatch for {rule_id}"
            );
            assert_eq!(
                h["rule_verify_cmd"],
                format!("unsloppy check --rule {rule_id} --format agent --verbose")
            );
        }
    }
}

#[test]
fn concurrency_plan_partitions_crates_into_strictly_disjoint_worker_shards() {
    let findings = vec![
        mk(
            "RUST_PROD_UNWRAP",
            Lang::Rust,
            Severity::Error,
            "crates/api/src/a.rs",
            10,
            "a.unwrap()",
        ),
        mk(
            "CORE_COMMENT_SLOP",
            Lang::Rust,
            Severity::Warning,
            "crates/api/src/b.rs",
            14,
            "// Helper",
        ),
        mk(
            "RUST_PROD_UNWRAP",
            Lang::Rust,
            Severity::Error,
            "crates/cli/src/c.rs",
            22,
            "c.unwrap()",
        ),
        mk(
            "RUST_ALLOW_OVER_EXPECT",
            Lang::Rust,
            Severity::Warning,
            "crates/worker/src/d.rs",
            7,
            "#[allow(dead_code)]",
        ),
        mk(
            "CORE_TODO",
            Lang::Agnostic,
            Severity::Warning,
            "Cargo.toml",
            5,
            "# TODO",
        ),
        mk(
            "RUST_RAW_BOOL_PARAM",
            Lang::Rust,
            Severity::Warning,
            "crates/api/src/flags.rs",
            18,
            "pub fn f(x: bool)",
        ),
    ];

    let plan = build_concurrency_plan_json(&findings);
    assert_eq!(plan["max_safe_parallelism"], 3);
    assert!(
        plan["coordinator_rule"]
            .as_str()
            .is_some_and(|s| s.contains(".unsloppy/receipt.json") && s.contains("--shard N/M"))
    );

    let mut seen_files: BTreeSet<String> = BTreeSet::new();
    let waves = plan["waves"].as_array();
    assert_eq!(waves.map(Vec::len), Some(2));
    if let Some(ws) = waves {
        assert_eq!(ws[0]["mode"], "serial");
        assert_eq!(ws[1]["mode"], "parallel");
        let parallel_shards = ws[1]["shards"].as_array();
        assert_eq!(parallel_shards.map(Vec::len), Some(3));
        if let Some(ps) = parallel_shards {
            assert_eq!(ps[0]["shard_id"], "shard-1");
            assert_eq!(ps[0]["script_flag"], "--shard 1/3");
            assert_eq!(ps[1]["shard_id"], "shard-2");
            assert_eq!(ps[1]["script_flag"], "--shard 2/3");
            assert_eq!(ps[2]["shard_id"], "shard-3");
            assert_eq!(ps[2]["script_flag"], "--shard 3/3");
        }
        for w in ws {
            if let Some(shards) = w["shards"].as_array() {
                for s in shards {
                    if let Some(files) = s["owned_files"].as_array() {
                        for f in files {
                            if let Some(path) = f.as_str() {
                                assert!(
                                    seen_files.insert(path.to_string()),
                                    "file {path} appeared in overlapping shards"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(seen_files.len(), 6);
}

#[test]
fn generated_scripts_embed_snippets_shards_recipes_and_stay_standalone() {
    let findings = vec![
        mk(
            "RUST_ALLOW_OVER_EXPECT",
            Lang::Rust,
            Severity::Warning,
            "crates/api/src/a.rs",
            12,
            "#[allow(dead_code)]",
        ),
        mk(
            "CORE_COMMENT_SLOP",
            Lang::Rust,
            Severity::Warning,
            "crates/cli/src/b.rs",
            8,
            "// Helper function",
        ),
        mk(
            "RUST_PUBLIC_MISSING_DEBUG",
            Lang::Rust,
            Severity::Warning,
            "crates/cli/src/b.rs",
            20,
            "pub struct Item;",
        ),
    ];

    let py = generate_batch_script(
        &findings,
        &BatchScriptOptions::new(BatchScriptFormat::Python).scope(BatchScriptScope::MechanicalOnly),
    );
    assert_eq!(py.included_groups, 3);
    assert_eq!(py.mechanical_groups, 3);
    assert!(py.content.contains("--shard"));
    assert!(py.content.contains("--dry-run"));
    assert!(py.content.contains("verify_line_snippet"));
    assert!(py.content.contains("tempfile.NamedTemporaryFile"));
    assert!(py.content.contains("os.replace(tmp_name, path)"));
    assert!(py.content.contains("tokensave tool multi_str_replace"));
    assert!(py.content.contains("ts_ast_grep_rewrite"));
    assert!(py.content.contains("recipe_allow_to_expect"));
    assert!(py.content.contains("recipe_strip_comment_slop"));
    assert!(py.content.contains("recipe_add_public_debug"));
    assert!(py.content.contains("recipe_doc_example_unwrap"));
    assert!(py.content.contains("recipe_strip_derivable_struct_bounds"));
    assert!(py.content.contains("#[allow(dead_code)]"));
    assert!(
        py.content
            .contains("unsloppy check --rule RUST_ALLOW_OVER_EXPECT --format agent --verbose")
    );

    let sh = generate_batch_script(
        &findings,
        &BatchScriptOptions::new(BatchScriptFormat::Shell),
    );
    assert!(sh.content.contains("--shard"));
    assert!(sh.content.contains("--dry-run"));
    assert!(sh.content.contains("line_matches_snippet"));
    assert!(sh.content.contains("mktemp"));
    assert!(sh.content.contains("'#[allow(dead_code)]'"));
    assert!(
        sh.content
            .contains("unsloppy check --rule 'RUST_ALLOW_OVER_EXPECT' --format agent --verbose")
    );

    let prompt = generate_batch_script(
        &findings,
        &BatchScriptOptions::new(BatchScriptFormat::Prompt),
    );
    assert!(prompt.content.contains("## Disjoint Worker Shards"));
    assert!(prompt.content.contains("--shard 1/2"));
    assert!(prompt.content.contains("--shard 2/2"));

    for content in [&py.content, &sh.content, &prompt.content] {
        let lower = content.to_ascii_lowercase();
        assert!(!lower.contains("tokensave_"));
        assert!(!lower.contains("rtk"));
    }
}

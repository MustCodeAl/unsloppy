use unsloppy_schema::types::{Layer, Severity};

use super::*;
use crate::companions::deslopfy_parse::parse_deslopfy_json;

#[test]
fn parses_deslopfy_findings_stale_baseline_and_disabled_core() {
    let json = r#"{
        "findings": [
            {
                "rule": "swallowed-error",
                "file": "src/lib.rs",
                "line": 42,
                "severity": "error",
                "message": "Error discarded in match arm",
                "help": "Propagate the error with ?"
            }
        ],
        "stale_baseline": [
            { "path": "src/old.rs", "rule": "redundant-clone", "baseline": 4, "now": 1 }
        ],
        "disabled_core": [
            { "rule": "unresolved-glob", "reason": "generated prelude bindings" }
        ],
        "files": [
            { "path": "src/broken.rs", "error": "unexpected token" }
        ]
    }"#;
    let parsed = parse_deslopfy_json(Path::new("/repo"), json);
    assert_eq!(parsed.len(), 4);
    assert_eq!(parsed[0].rule_id, "DESLOPFY_SWALLOWED_ERROR");
    assert_eq!(parsed[1].rule_id, "DESLOPFY_STALE_BASELINE");
    assert_eq!(parsed[1].file, "src/old.rs");
    assert!(parsed[1].what.contains("baseline 4 -> now 1"));
    assert!(parsed[1].fix.contains("cargo deslopfy baseline"));
    assert_eq!(parsed[2].rule_id, "DESLOPFY_DISABLED_CORE");
    assert!(parsed[2].what.contains("generated prelude bindings"));
    assert_eq!(parsed[3].rule_id, "DESLOPFY_FILE_ERROR");
    assert_eq!(parsed[3].file, "src/broken.rs");
}

#[test]
fn rust_manifest_change_filter_skips_source_only_edits() {
    let filter = rust_eco_glob_filter();
    assert!(!filter.matches_any(&["crates/sys/src/exec.rs", "README.md"]));
    assert!(filter.matches_any(&["crates/sys/src/exec.rs", "deny.toml"]));
    assert!(filter.matches_any(&["Cargo.lock"]));
}

#[test]
fn filter_and_dedup_findings_applies_all_gates_and_deduplicates() {
    let make = |rule_id: &str, file: &str, line: usize, lang: Lang| Finding {
        rule_id: rule_id.to_string(),
        lang,
        layer: Layer::StaticD0,
        severity: Severity::Warning,
        file: file.to_string(),
        line,
        what: "sample finding".to_string(),
        why: "sample reason".to_string(),
        fix: "sample fix".to_string(),
        snippet: String::new(),
    };
    let input = vec![
        make("KEEP_ME", "src/a.rs", 10, Lang::Rust),
        make("KEEP_ME", "src/a.rs", 10, Lang::Rust),
        make("DISABLED_ONE", "src/a.rs", 12, Lang::Rust),
        make("KEEP_ME", "vendor/gen.rs", 1, Lang::Rust),
        make("KEEP_ME", "src/b.ts", 2, Lang::TypeScript),
        make("KEEP_ME", ".", 1, Lang::Rust),
    ];
    let disabled: BTreeSet<&str> = ["DISABLED_ONE"].into_iter().collect();
    let excludes = vec!["vendor".to_string()];
    let changed: BTreeSet<&str> = ["src/a.rs"].into_iter().collect();
    let out = filter_and_dedup_findings(
        input,
        &disabled,
        &excludes,
        Some(Lang::Rust),
        Some(&changed),
    );
    let keys: Vec<(&str, &str, usize)> = out
        .iter()
        .map(|f| (f.rule_id.as_str(), f.file.as_str(), f.line))
        .collect();
    assert_eq!(keys, vec![("KEEP_ME", "src/a.rs", 10), ("KEEP_ME", ".", 1)]);
}

#[test]
fn parses_future_deslopfy_rule_metadata_and_extra_fields() {
    let json = r#"{
        "schema_version": 2,
        "future_metadata": {"tool": "cargo-deslopfy 0.9.0"},
        "findings": [
            {
                "rule": "future-check",
                "file": "crates/core/src/new_mod.rs",
                "line": 27,
                "severity": "fatal",
                "message": "Future invariant violated",
                "explanation": "Companion explanation for future-check.",
                "remediation": "Use bounded allocation.",
                "url": "https://example.invalid/deslopfy/future-check",
                "notes": ["seen in hot path"],
                "extra_score": 99
            }
        ]
    }"#;
    let parsed = parse_deslopfy_json(Path::new("/repo"), json);
    assert_eq!(parsed.len(), 1);
    let item = &parsed[0];
    assert_eq!(item.rule_id, "DESLOPFY_FUTURE_CHECK");
    assert_eq!(item.severity, Severity::Error);
    assert_eq!(item.why, "Companion explanation for future-check.");
    assert!(item.fix.contains("Use bounded allocation."));
    assert!(
        item.fix
            .contains("https://example.invalid/deslopfy/future-check")
    );
    assert_eq!(item.snippet, "seen in hot path");
}

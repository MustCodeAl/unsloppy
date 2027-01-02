use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

use super::*;

fn mk(rule_id: &str, severity: Severity, file: &str, what: &str) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        severity,
        file: file.to_string(),
        line: 10,
        what: what.to_string(),
        why: "matters".to_string(),
        fix: "fix it".to_string(),
        snippet: String::new(),
    }
}

#[test]
fn classifies_all_facets_and_possible_false_positives() {
    let unwrap = mk(
        "RUST_PROD_UNWRAP",
        Severity::Error,
        "crates/api/src/handler.rs",
        "unwrap in prod",
    );
    let f1 = classify_finding(&unwrap);
    assert_eq!(f1.finding_type, "reliability");
    assert_eq!(f1.directory, "crates/api/src");
    assert_eq!(f1.workspace, "crates/api");
    assert_eq!(f1.tool, "unsloppy");
    assert_eq!(f1.complexity, "moderate");
    assert_eq!(f1.stage, "pre-commit");
    assert_eq!(f1.certainty, "high");
    assert!(!f1.possible_false_positive);

    let fan_in = mk(
        "TOKENSAVE_Q_FILE_FAN_IN",
        Severity::Warning,
        "crates/sys/src/exec.rs",
        "fan-in increased",
    );
    let f2 = classify_finding(&fan_in);
    assert_eq!(f2.finding_type, "architecture");
    assert_eq!(f2.tool, "tokensave");
    assert_eq!(f2.complexity, "structural");
    assert_eq!(f2.stage, "pre-pr");
    assert_eq!(f2.certainty, "low");
    assert!(f2.possible_false_positive);
    assert!(f2.false_positive_reason.is_some());

    let rename = mk(
        "TOKENSAVE_Q_COMPLEXITY_COGNITIVE",
        Severity::Warning,
        "crates/cli/src/args.rs",
        "complexity 14 [unmatched rename/move]",
    );
    let f3 = classify_finding(&rename);
    assert!(f3.possible_false_positive);
    assert_eq!(f3.certainty, "low");
}

#[test]
fn groups_and_filters_across_dimensions() {
    let findings = vec![
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/api/src/handler.rs",
            "unwrap",
        ),
        mk(
            "TOKENSAVE_Q_FILE_FAN_IN",
            Severity::Warning,
            "crates/sys/src/exec.rs",
            "fan-in",
        ),
    ];

    for dim in [
        "type",
        "file",
        "directory",
        "workspace",
        "tool",
        "severity",
        "language",
        "complexity",
        "stage",
        "certainty",
        "false-positive",
    ] {
        let parsed = GroupBy::parse(dim);
        assert!(parsed.is_some(), "should parse group_by '{dim}'");
        if let Some(gb) = parsed {
            let organized = build_organized_json(&findings, gb);
            assert_eq!(organized["group_by"].as_str(), Some(gb.as_str()));
            assert!(organized["total_groups"].as_u64().unwrap_or(0) >= 1);
        }
    }

    let only_fp = FindingFilter {
        false_positives: FalsePositiveFilter::Only,
        ..FindingFilter::default()
    };
    let matched: Vec<_> = findings.iter().filter(|f| only_fp.matches(f)).collect();
    assert_eq!(matched.len(), 1);
    assert_eq!(matched[0].rule_id, "TOKENSAVE_Q_FILE_FAN_IN");
}

#[test]
fn classifies_deslop_please_v04_repeated_lints() {
    let mut repeated_work = mk(
        "DESLOP_PLEASE_REPEATED_WORK",
        Severity::Warning,
        "crates/engine/src/eval.rs",
        "`eval::run` has `eval::load` done twice on `cfg`",
    );
    repeated_work.layer = Layer::BuildD1;
    let work_meta = classify_finding(&repeated_work);
    assert_eq!(work_meta.finding_type, "performance");
    assert_eq!(work_meta.tool, "deslop-please");
    assert_eq!(work_meta.complexity, "moderate");
    assert_eq!(work_meta.stage, "post-build");
    assert_eq!(finding_priority(&repeated_work).0, "P2");

    let mut repeated_logic = mk(
        "DESLOP_PLEASE_REPEATED_LOGIC",
        Severity::Warning,
        "crates/engine/src/eval.rs",
        "`eval::alpha` and 1 function more share identical logic",
    );
    repeated_logic.layer = Layer::BuildD1;
    let logic_meta = classify_finding(&repeated_logic);
    assert_eq!(logic_meta.finding_type, "dead-code");
    assert_eq!(logic_meta.tool, "deslop-please");
    assert_eq!(logic_meta.complexity, "moderate");
    assert_eq!(logic_meta.stage, "post-build");
    assert_eq!(finding_priority(&repeated_logic).0, "P2");
}

#[test]
fn classifies_future_unknown_companion_rule_ids_consistently() {
    let cases = [
        (
            "DESLOP_PLEASE_FUTURE_LINT",
            Layer::BuildD1,
            "deslop-please",
            "architecture",
            "post-build",
            "P2",
        ),
        (
            "DESLOPFY_FUTURE_CHECK",
            Layer::BuildD1,
            "deslopfy",
            "reliability",
            "post-build",
            "P2",
        ),
        (
            "ANTISLOP_R99_FUTURE",
            Layer::AiAuditA1,
            "antislop",
            "ui-a11y",
            "review",
            "P3",
        ),
        (
            "TOKENSAVE_FUTURE_SIGNAL",
            Layer::StaticD0,
            "tokensave",
            "architecture",
            "pre-commit",
            "P2",
        ),
        (
            "CLIPPY_FUTURE_LINT",
            Layer::BuildD1,
            "clippy",
            "reliability",
            "post-build",
            "P2",
        ),
    ];

    for (rule_id, layer, want_tool, want_type, want_stage, want_prio) in cases {
        let mut finding = mk(
            rule_id,
            Severity::Warning,
            "crates/core/src/future.rs",
            "future companion diagnostic",
        );
        finding.layer = layer;
        let meta = classify_finding(&finding);
        assert_eq!(meta.tool, want_tool, "tool for {rule_id}");
        assert_eq!(meta.finding_type, want_type, "type for {rule_id}");
        assert_eq!(meta.stage, want_stage, "stage for {rule_id}");
        assert_eq!(
            finding_priority(&finding).0,
            want_prio,
            "prio for {rule_id}"
        );
    }
}

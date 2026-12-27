use unsloppy_report::organize::GroupBy;
use unsloppy_report::render::render_check_with_options;
use unsloppy_report::render_opts::{RenderOptions, Verbosity};
use unsloppy_schema::types::{AuditSummary, Finding, Lang, Layer, OutputFormat, Severity};

fn summary_for(findings: &[Finding]) -> AuditSummary {
    let errors = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    let warnings = findings.len().saturating_sub(errors);
    AuditSummary {
        files_scanned: 12,
        errors,
        warnings,
        waived_count: 0,
        stale_waivers: 0,
        score: if errors > 0 { 65 } else { 90 },
        duration_ms: 42,
    }
}

fn mk(
    rule_id: &str,
    severity: Severity,
    file: &str,
    line: usize,
    what: &str,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: Lang::Rust,
        layer: Layer::StaticD0,
        severity,
        file: file.to_string(),
        line,
        what: what.to_string(),
        why: "prevents production failures".to_string(),
        fix: format!("fix {rule_id}"),
        snippet: snippet.to_string(),
    }
}

#[test]
fn agent_output_orders_by_priority_severity_count_and_actionable_before_fp() {
    let findings = vec![
        // P3 warning (count 1)
        mk(
            "CORE_TODO",
            Severity::Warning,
            "src/misc/note.rs",
            5,
            "todo marker",
            "// TODO: cleanup",
        ),
        // P1 error (count 1)
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/api/src/handler.rs",
            12,
            "unwrap in prod",
            "val.unwrap()",
        ),
        // P0 security warning (count 1) vs P0 security error (count 1)
        mk(
            "SEC_WEAK_HASH",
            Severity::Warning,
            "crates/auth/src/hash.rs",
            22,
            "weak hash",
            "md5::compute(x)",
        ),
        mk(
            "SEC_SHELL_INJECTION",
            Severity::Error,
            "crates/cli/src/exec.rs",
            30,
            "shell injection",
            "Command::new(\"sh\")",
        ),
        // Rule with both actionable and likely-fp hits (non-prod warning path)
        mk(
            "RUST_CLONE_DENSITY",
            Severity::Warning,
            "tests/alpha_test.rs",
            9,
            "excessive clone",
            "a.clone()",
        ),
        mk(
            "RUST_CLONE_DENSITY",
            Severity::Warning,
            "crates/api/src/service.rs",
            44,
            "excessive clone",
            "b.clone()",
        ),
    ];

    let out = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Agent,
        &RenderOptions {
            verbosity: Verbosity::Verbose,
            ..RenderOptions::default()
        },
    );

    assert!(out.starts_with("UNSLOPPY_REPORT v1 | verdict=FAIL"));
    assert!(!out.contains('\x1b'), "agent output must be zero-ANSI");
    assert!(out.contains("HOTSPOTS:"));
    assert!(out.contains("RULES:"));
    assert!(out.contains("NEXT:"));

    let pos_p0_err = out.find("- [P0/ERROR] SEC_SHELL_INJECTION");
    let pos_p0_warn = out.find("- [P0/WARN] SEC_WEAK_HASH");
    let pos_p1_err = out.find("- [P1/ERROR] RUST_PROD_UNWRAP");
    let pos_p2_warn = out.find("- [P2/WARN] RUST_CLONE_DENSITY");
    let pos_p3_warn = out.find("- [P3/WARN] CORE_TODO");
    assert!(pos_p0_err.is_some());
    assert!(pos_p0_warn.is_some());
    assert!(pos_p1_err.is_some());
    assert!(pos_p2_warn.is_some());
    assert!(pos_p3_warn.is_some());
    assert!(pos_p0_err < pos_p0_warn);
    assert!(pos_p0_warn < pos_p1_err);
    assert!(pos_p1_err < pos_p2_warn);
    assert!(pos_p2_warn < pos_p3_warn);

    // Within RUST_CLONE_DENSITY, actionable prod hit must appear before [likely-fp] test hit
    let pos_prod = out.find("@ crates/api/src/service.rs:44");
    let pos_fp = out.find("@ tests/alpha_test.rs:9 [likely-fp]");
    assert!(pos_prod.is_some());
    assert!(pos_fp.is_some());
    assert!(pos_prod < pos_fp);
}

#[test]
fn agent_output_emits_top_hotspots_and_collapses_same_file_lines_in_non_verbose_mode() {
    let findings = vec![
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/cli/src/main.rs",
            88,
            "unwrap in prod",
            "c.unwrap()",
        ),
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/cli/src/main.rs",
            12,
            "unwrap in prod",
            "a.unwrap()",
        ),
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/cli/src/main.rs",
            45,
            "unwrap in prod",
            "b.unwrap()",
        ),
        mk(
            "CORE_TODO",
            Severity::Warning,
            "src/api/routes.rs",
            7,
            "todo marker",
            "// TODO",
        ),
    ];

    let normal = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Agent,
        &RenderOptions {
            verbosity: Verbosity::Normal,
            ..RenderOptions::default()
        },
    );
    assert!(
        normal.contains(
            "HOTSPOTS: crates/cli/src (3 findings, 1 rule) · src/api (1 finding, 1 rule)"
        ),
        "unexpected hotspots line:\n{normal}"
    );
    assert!(
        normal.contains("  @ crates/cli/src/main.rs:12,45,88 (x3)"),
        "expected collapsed same-file lines in normal mode:\n{normal}"
    );

    let verbose = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Agent,
        &RenderOptions {
            verbosity: Verbosity::Verbose,
            ..RenderOptions::default()
        },
    );
    assert!(verbose.contains("  @ crates/cli/src/main.rs:12 | `a.unwrap()`"));
    assert!(verbose.contains("  @ crates/cli/src/main.rs:45 | `b.unwrap()`"));
    assert!(verbose.contains("  @ crates/cli/src/main.rs:88 | `c.unwrap()`"));
}

#[test]
fn agent_output_caps_multi_rule_groups_with_recall_hint_and_uncaps_single_rule() {
    let mut findings = Vec::new();
    for i in 1..=25 {
        findings.push(mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            &format!("crates/api/src/mod_{i:02}.rs"),
            i * 3,
            "unwrap in prod",
            "x.unwrap()",
        ));
    }
    // Single-rule report must be completely uncapped (100% of sites)
    let single_normal = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Agent,
        &RenderOptions {
            verbosity: Verbosity::Normal,
            ..RenderOptions::default()
        },
    );
    assert!(!single_normal.contains("more in"));
    assert!(single_normal.contains("crates/api/src/mod_25.rs:75"));

    // Add a second distinct rule to activate multi-rule capping (8 normal, 20 verbose)
    findings.push(mk(
        "CORE_TODO",
        Severity::Warning,
        "crates/cli/src/util.rs",
        9,
        "todo marker",
        "// TODO",
    ));

    let multi_normal = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Agent,
        &RenderOptions {
            verbosity: Verbosity::Normal,
            ..RenderOptions::default()
        },
    );
    assert!(
        multi_normal.contains(
            "  +17 more in 17 file(s) [run: unsloppy check --rule RUST_PROD_UNWRAP --format agent --verbose]"
        ),
        "expected normal cap of 8 with exact recall line:\n{multi_normal}"
    );

    let multi_verbose = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Agent,
        &RenderOptions {
            verbosity: Verbosity::Verbose,
            ..RenderOptions::default()
        },
    );
    assert!(
        multi_verbose.contains(
            "  +5 more in 5 file(s) [run: unsloppy check --rule RUST_PROD_UNWRAP --format agent --verbose]"
        ),
        "expected verbose cap of 20 with exact recall line:\n{multi_verbose}"
    );
}

#[test]
fn agent_output_compresses_excess_likely_fp_and_emits_standalone_wave_actions_and_shards() {
    let mut findings = vec![
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/api/src/a.rs",
            10,
            "unwrap in prod",
            "a.unwrap()",
        ),
        mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            "crates/cli/src/b.rs",
            20,
            "unwrap in prod",
            "b.unwrap()",
        ),
    ];
    for i in 1..=6 {
        findings.push(mk(
            "CORE_TODO",
            Severity::Warning,
            &format!("tests/case_{i}_test.rs"),
            i * 2,
            "todo marker",
            "// TODO",
        ));
    }

    let out = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Agent,
        &RenderOptions {
            verbosity: Verbosity::Normal,
            ..RenderOptions::default()
        },
    );

    assert!(
        out.contains("  +3 likely-fp suppressed (pass --rule CORE_TODO to inspect)"),
        "expected excess likely-fp suppression:\n{out}"
    );
    assert!(out.contains("WAVES:"));
    assert!(
        out.contains("action=ast-rewrite"),
        "expected standalone action hint:\n{out}"
    );
    assert!(
        out.contains("- shards: shard-1="),
        "expected disjoint worker shards in WAVES:\n{out}"
    );
    assert!(out.contains("[run: --shard N/"));
    let lower = out.to_ascii_lowercase();
    assert!(!lower.contains("tokensave_"));
    assert!(!lower.contains("rtk"));
}

#[test]
fn human_verbose_caps_multi_rule_cards_over_30_hits_and_shows_all_for_single_rule() {
    let mut findings = Vec::new();
    for i in 1..=35 {
        findings.push(mk(
            "RUST_PROD_UNWRAP",
            Severity::Error,
            &format!("src/f_{i:02}.rs"),
            i + 1,
            "unwrap in prod",
            "x.unwrap()",
        ));
    }

    let opts = RenderOptions {
        group_by: GroupBy::Rule,
        verbosity: Verbosity::Verbose,
        ..RenderOptions::default()
    };

    let single = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Human,
        &opts,
    );
    assert!(single.contains("35."));
    assert!(!single.contains("more in"));

    findings.push(mk(
        "CORE_TODO",
        Severity::Warning,
        "src/other.rs",
        4,
        "todo marker",
        "// TODO",
    ));
    let multi = render_check_with_options(
        &findings,
        &summary_for(&findings),
        OutputFormat::Human,
        &opts,
    );
    assert!(
        multi.contains(
            "… +5 more in 5 files (run: unsloppy check --rule RUST_PROD_UNWRAP --verbose)"
        ),
        "expected verbose multi-rule overflow hint:\n{multi}"
    );
}

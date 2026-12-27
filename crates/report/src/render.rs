//! Self-explanatory renderers for audit findings, gate summaries, and verification receipts.

use serde_json::{Value, json};
use unsloppy_schema::types::{
    AuditSummary, Finding, OutputFormat, Severity, Status, StepResult, VerificationReceipt,
};
use unsloppy_sys::{Style, Tone, sanitize_terminal_text};

use crate::batch_hints::{
    batch_hints_to_json, build_batch_hints, file_summaries_to_json, summarize_by_file,
};
use crate::concurrency::build_concurrency_plan_json;
use crate::diff::ReceiptDiff;
use crate::organize::{build_facets_summary_json, build_organized_json};
use crate::render_opts::{
    RenderOptions, finding_to_json, score_colored, score_meter_bar, shape_top_level_json,
};

/// Formats `unsloppy check` findings and summary into Human, JSON, SARIF 2.1.0, or GitHub Annotations.
#[must_use]
pub fn render_check(findings: &[Finding], summary: &AuditSummary, format: OutputFormat) -> String {
    render_check_with_options(findings, summary, format, &RenderOptions::default())
}

/// Formats `unsloppy check` findings with explicit grouping, verbosity, and JSON field/section shaping.
#[must_use]
pub fn render_check_with_options(
    findings: &[Finding],
    summary: &AuditSummary,
    format: OutputFormat,
    opts: &RenderOptions,
) -> String {
    match format {
        OutputFormat::Human => crate::render_human::render_check_human(findings, summary, opts),
        OutputFormat::Agent => crate::render_agent::render_check_agent(findings, summary, opts),
        OutputFormat::Json => render_check_json(findings, summary, opts),
        OutputFormat::Jsonl => crate::render_formats::render_check_jsonl(findings, summary, opts),
        OutputFormat::Markdown => {
            crate::render_formats::render_check_markdown(findings, summary, opts)
        }
        OutputFormat::Tsv => crate::render_formats::render_check_tsv(findings, opts),
        OutputFormat::Compact => crate::render_formats::render_check_compact(findings, summary),
        OutputFormat::Sarif => crate::sarif::render_check_sarif(findings),
        OutputFormat::Github => render_check_github(findings),
    }
}

/// Renders a self-explanatory summary of `unsloppy gate` steps and resulting receipt.
#[must_use]
pub fn render_gate_human(steps: &[StepResult], receipt: &VerificationReceipt) -> String {
    let style = Style::stdout();
    let mut out = style.section("Verification Gate");
    let mut pass_count = 0usize;
    let mut fail_count = 0usize;
    let mut degraded_count = 0usize;
    let mut total_ms = 0u64;
    for step in steps {
        total_ms = total_ms.saturating_add(step.duration_ms);
        let badge = match step.status {
            Status::Pass => {
                pass_count += 1;
                style.pill(Tone::PassPill, "PASS")
            }
            Status::Fail => {
                fail_count += 1;
                style.pill(Tone::ErrorPill, "FAIL")
            }
            Status::Degraded => {
                degraded_count += 1;
                if step.summary.starts_with("Skipped:") {
                    style.pill(Tone::WarnPill, "SKIP")
                } else {
                    style.pill(Tone::WarnPill, "DEGR")
                }
            }
        };
        let dur_tone = if step.duration_ms < 1_000 {
            Tone::Green
        } else if step.duration_ms < 10_000 {
            Tone::Cyan
        } else {
            Tone::Yellow
        };
        let timing = style.paint(dur_tone, &format!("{:>6} ms", step.duration_ms));
        let summary_tone = match step.status {
            Status::Pass => None,
            Status::Fail => Some(Tone::BrightRedBold),
            Status::Degraded => Some(Tone::Yellow),
        };
        out.push_str(&format!(
            "  {badge}  {:<22} {timing}  {}\n",
            style.paint(Tone::WhiteBold, &step.name),
            style.paint_prose_with_code(
                summary_tone,
                Tone::BrightCyan,
                &sanitize_terminal_text(&step.summary),
            ),
        ));
        for detail in &step.details {
            let clean = sanitize_terminal_text(detail);
            let trimmed = clean.trim_start();
            let det_tone = if trimmed.starts_with("error[") || trimmed.starts_with("error:") {
                Tone::BrightRedBold
            } else if trimmed.starts_with("-->") {
                Tone::BrightCyan
            } else if trimmed.starts_with("help:") {
                Tone::Green
            } else if trimmed.starts_with("warning") {
                Tone::Yellow
            } else {
                Tone::Dim
            };
            out.push_str(&format!(
                "             {} {}\n",
                style.paint(Tone::Dim, "│"),
                style.paint(det_tone, &clean),
            ));
        }
    }
    out.push_str(&format!(
        "\n  {} {} · {} · {} · {}\n\n",
        style.paint(Tone::Dim, "Gate Summary :"),
        style.paint(Tone::Green, &format!("{pass_count} passed")),
        style.paint(Tone::Yellow, &format!("{degraded_count} degraded")),
        style.paint(
            if fail_count > 0 {
                Tone::RedBold
            } else {
                Tone::Dim
            },
            &format!("{fail_count} failed")
        ),
        style.paint(Tone::Dim, &format!("{total_ms} ms total")),
    ));
    out.push_str(&render_receipt_human(receipt));
    out
}

/// Renders a human-readable receipt trust verdict explaining whether every step ran honestly on clean committed code.
#[must_use]
pub fn render_receipt_human(receipt: &VerificationReceipt) -> String {
    let style = Style::stdout();
    let mut out = String::new();
    let trust_badge = receipt_trust_badge(receipt);
    let (verdict_pill, styled_badge) = if receipt.status == Status::Fail {
        (
            style.pill(Tone::ErrorPill, "FAIL"),
            style.paint(Tone::BrightRedBold, trust_badge),
        )
    } else if receipt.tainted {
        (
            style.pill(Tone::WarnPill, "TAINTED"),
            style.paint(Tone::BrightYellowBold, trust_badge),
        )
    } else {
        (
            style.pill(Tone::PassPill, "CLEAN"),
            style.paint(Tone::BrightGreenBold, trust_badge),
        )
    };
    out.push_str(&format!(
        "{} {verdict_pill} {styled_badge}\n",
        style.paint(Tone::Bold, "Receipt Verdict:")
    ));
    out.push_str(&format!(
        "  {} {}\n",
        style.paint(Tone::Dim, "Generated At :"),
        receipt.generated_at
    ));
    let commit = receipt
        .git_head
        .as_deref()
        .unwrap_or("(not a git repository)");
    let dirty_suffix = if receipt.git_dirty {
        format!(
            " {}",
            style.paint(Tone::Yellow, "(dirty uncommitted working tree)")
        )
    } else {
        String::new()
    };
    out.push_str(&format!(
        "  {} {}{dirty_suffix}\n",
        style.paint(Tone::Dim, "Git Commit   :"),
        style.paint(Tone::Cyan, commit)
    ));
    let score_text = format!("{}/100", receipt.audit.score);
    let styled_score = score_colored(
        style,
        receipt.audit.errors,
        receipt.audit.warnings,
        &score_text,
    );
    let meter = score_meter_bar(
        style,
        receipt.audit.score,
        receipt.audit.errors,
        receipt.audit.warnings,
    );
    out.push_str(&format!(
        "  {} {styled_score} {meter} ({} files, {} errors, {} warnings, {} waived)\n",
        style.paint(Tone::Dim, "Audit Score  :"),
        receipt.audit.files_scanned,
        receipt.audit.errors,
        receipt.audit.warnings,
        receipt.audit.waived_count
    ));
    if receipt.tests.passed > 0 || receipt.tests.ignored > 0 {
        out.push_str(&format!(
            "  {} {} passed, {} ignored\n",
            style.paint(Tone::Dim, "Tests        :"),
            style.paint(Tone::Green, &receipt.tests.passed.to_string()),
            receipt.tests.ignored
        ));
    }
    if !receipt.taint_reasons.is_empty() {
        out.push_str(&format!(
            "  {}\n",
            style.paint(Tone::YellowBold, "Why Tainted  :")
        ));
        for reason in &receipt.taint_reasons {
            out.push_str(&format!(
                "    {} {}\n",
                style.paint(Tone::Yellow, "-"),
                sanitize_terminal_text(reason)
            ));
        }
    }
    out
}

/// Renders a human-readable `inspect --diff` comparison.
#[must_use]
pub fn render_diff_human(diff: &ReceiptDiff) -> String {
    let style = Style::stdout();
    let mut out = String::new();
    let base_sha = diff.base_git_head.as_deref().unwrap_or("(unknown)");
    let head_sha = diff.head_git_head.as_deref().unwrap_or("(unknown)");
    let range = style.paint(Tone::Dim, &format!("(base={base_sha} -> head={head_sha})"));
    if diff.regressed {
        out.push_str(&format!(
            "{} {} {range}\n",
            style.paint(Tone::Bold, "Receipt Diff:"),
            style.paint(Tone::RedBold, "REGRESSION DETECTED")
        ));
        for reason in &diff.regression_reasons {
            out.push_str(&format!(
                "  {} {}\n",
                style.paint(Tone::Red, "-"),
                sanitize_terminal_text(reason)
            ));
        }
    } else {
        out.push_str(&format!(
            "{} {} {range} {}\n",
            style.paint(Tone::Bold, "Receipt Diff:"),
            style.paint(Tone::GreenBold, "OK"),
            style.paint(
                Tone::Dim,
                "— no regressions in errors, warnings, waivers, unsafe code, or missing checks"
            )
        ));
    }
    out
}

fn render_check_json(findings: &[Finding], summary: &AuditSummary, opts: &RenderOptions) -> String {
    let finding_vals: Vec<Value> = findings.iter().map(|f| finding_to_json(f, opts)).collect();

    let root = json!({
        "summary": {
            "files_scanned": summary.files_scanned,
            "errors": summary.errors,
            "warnings": summary.warnings,
            "waived_count": summary.waived_count,
            "stale_waivers": summary.stale_waivers,
            "score": summary.score,
            "duration_ms": summary.duration_ms,
        },
        "facets": build_facets_summary_json(findings),
        "organized": build_organized_json(findings, opts.group_by),
        "by_file": file_summaries_to_json(&summarize_by_file(findings)),
        "batch_hints": batch_hints_to_json(&build_batch_hints(findings)),
        "concurrency_plan": build_concurrency_plan_json(findings),
        "findings": finding_vals,
    });
    let shaped = shape_top_level_json(root, opts);
    format!("{shaped:#}\n")
}

fn receipt_trust_badge(receipt: &VerificationReceipt) -> &'static str {
    if receipt.status == Status::Fail && receipt.tainted {
        "FAILED (and TAINTED — see reasons below)"
    } else if receipt.status == Status::Fail {
        "FAILED"
    } else if receipt.tainted {
        "TAINTED (incomplete verification, uncommitted edits, or manual safety assumptions — see reasons below)"
    } else {
        "CLEAN (UNTAINTED — all checks ran on committed code with zero waivers)"
    }
}

fn render_check_github(findings: &[Finding]) -> String {
    let mut out = String::new();
    for f in findings {
        let level = match f.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        let msg = sanitize_terminal_text(&format!("[{}] {} — Fix: {}", f.rule_id, f.what, f.fix));
        out.push_str(&format!(
            "::{level} file={},line={}::{msg}\n",
            f.file, f.line
        ));
    }
    out
}

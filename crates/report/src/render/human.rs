//! Human-readable and quiet-mode terminal renderers for `unsloppy check`.

use std::collections::{BTreeMap, BTreeSet};

use super::batch::render_batch_plan;
use super::human_helpers::{
    LocMode, clean_finding_what, format_counts, group_findings_sorted, render_check_quiet,
    render_compact_file_locations, render_pass_line, strip_redundant_file_prefix,
};
use super::verbose::{VerboseOverflow, render_verbose_group};
use crate::organize::{GroupBy, classify_finding, finding_priority};
use crate::render_opts::{RenderOptions, Verbosity, priority_tone, score_colored, score_meter_bar};
use unsloppy_schema::types::{AuditSummary, Finding, Severity};
use unsloppy_sys::{Style, Tone, sanitize_terminal_text};

pub(crate) fn render_check_human(
    findings: &[Finding],
    summary: &AuditSummary,
    opts: &RenderOptions,
) -> String {
    let style = Style::stdout();
    if findings.is_empty() {
        return render_pass_line(style, summary, opts.verbosity);
    }

    if opts.verbosity == Verbosity::Quiet {
        return render_check_quiet(style, findings, summary, opts.group_by);
    }

    let fp_total = findings
        .iter()
        .filter(|f| classify_finding(f).possible_false_positive)
        .count();
    let mut out = String::new();
    render_legend(&mut out, style, findings, fp_total);

    let distinct_rules: BTreeSet<&str> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    let verbose_overflow = if distinct_rules.len() > 1 {
        VerboseOverflow::CapPerRule
    } else {
        VerboseOverflow::ShowAll
    };

    if opts.group_by == GroupBy::Rule {
        render_rule_grouped_human(&mut out, style, findings, opts.verbosity, verbose_overflow);
    } else {
        render_bucketed_human(&mut out, style, findings, opts, verbose_overflow);
    }

    render_batch_plan(&mut out, style, findings, opts.verbosity);
    render_footer_summary(&mut out, style, findings, summary, opts.verbosity, fp_total);
    out
}

fn render_legend(out: &mut String, style: Style, findings: &[Finding], fp_total: usize) {
    let has_new = findings.iter().any(|f| f.what.starts_with("+ "));
    let has_worsened = findings.iter().any(|f| f.what.starts_with("↑ "));
    let sep = style.paint(Tone::Dim, " · ");
    let mut parts = vec![
        format!(
            "{}{}",
            style.paint(Tone::BrightRedBold, "ERROR"),
            style.paint(Tone::Dim, "=blocking")
        ),
        format!(
            "{}{}",
            style.paint(Tone::BrightYellowBold, "WARN"),
            style.paint(Tone::Dim, "=review")
        ),
        format!(
            "{}/{}/{}/{}{}",
            style.paint(Tone::BrightRedBold, "P0"),
            style.paint(Tone::BrightYellowBold, "P1"),
            style.paint(Tone::BrightMagentaBold, "P2"),
            style.paint(Tone::BrightBlueBold, "P3"),
            style.paint(Tone::Dim, "=priority")
        ),
    ];
    if has_new {
        parts.push(format!(
            "{}{}",
            style.paint(Tone::BrightGreenBold, "+"),
            style.paint(Tone::Dim, "=new")
        ));
    }
    if has_worsened {
        parts.push(format!(
            "{}{}",
            style.paint(Tone::BrightRedBold, "↑"),
            style.paint(Tone::Dim, "=worsened")
        ));
    }
    if fp_total > 0 {
        parts.push(format!(
            "{}{}",
            style.paint(Tone::BrightMagentaBold, "~"),
            style.paint(Tone::Dim, "=likely false positive")
        ));
    }
    out.push_str(&format!(
        "{} {}\n\n",
        style.paint(Tone::Dim, "Legend:"),
        parts.join(&sep),
    ));
}

fn render_bucketed_human(
    out: &mut String,
    style: Style,
    findings: &[Finding],
    opts: &RenderOptions,
    verbose_overflow: VerboseOverflow,
) {
    let grouped = group_findings_sorted(findings, opts.group_by);
    let loc_mode = if opts.group_by == GroupBy::File {
        LocMode::LineOnly
    } else {
        LocMode::FileAndLine
    };
    for (bucket, items) in grouped {
        let errs = items
            .iter()
            .filter(|f| f.severity == Severity::Error)
            .count();
        let warns = items.len().saturating_sub(errs);
        let counts = format_counts(style, errs, warns);
        out.push_str(&format!(
            "{} {} ({counts})\n",
            style.paint(Tone::BlueBold, "▸"),
            style.paint(Tone::CyanBold, &sanitize_terminal_text(&bucket)),
        ));
        render_bucket_rules(
            out,
            style,
            &items,
            loc_mode,
            opts.verbosity,
            verbose_overflow,
        );
        out.push_str("\n\n");
    }
}

fn render_footer_summary(
    out: &mut String,
    style: Style,
    findings: &[Finding],
    summary: &AuditSummary,
    verbosity: Verbosity,
    fp_total: usize,
) {
    let verdict = if summary.errors > 0 {
        style.pill(Tone::ErrorPill, "FAIL")
    } else {
        style.pill(Tone::WarnPill, "WARN")
    };
    let counts = format_counts(style, summary.errors, summary.warnings);
    let prio_chips = format_priority_breakdown(style, findings);
    let fp_part = if fp_total > 0 {
        format!(
            " {}",
            style.paint(Tone::BrightMagenta, &format!("({fp_total} likely-fp)"))
        )
    } else {
        String::new()
    };
    let waived_part = if summary.waived_count > 0 {
        format!(
            " · {}",
            style.paint(Tone::Dim, &format!("{} waived", summary.waived_count))
        )
    } else {
        String::new()
    };
    let score_str = score_colored(
        style,
        summary.errors,
        summary.warnings,
        &format!("{}/100", summary.score),
    );
    let score_bar = score_meter_bar(style, summary.score, summary.errors, summary.warnings);
    let duration_tone = if summary.duration_ms < 1_000 {
        Tone::Green
    } else if summary.duration_ms < 5_000 {
        Tone::Cyan
    } else {
        Tone::Yellow
    };
    out.push_str(&format!(
        "{verdict}  {counts}{fp_part}{waived_part} · {prio_chips} · {} files · {} · score {score_str} {score_bar}\n",
        style.paint(Tone::BrightCyan, &summary.files_scanned.to_string()),
        style.paint(duration_tone, &format!("{} ms", summary.duration_ms)),
    ));
    if verbosity == Verbosity::Verbose && (summary.errors > 0 || summary.warnings > 0) {
        out.push_str(&format!(
            "{} {}\n",
            style.paint(Tone::Dim, "Waive:"),
            style.paint(
                Tone::BrightCyan,
                "unsloppy waive <RULE_ID> --reason \"<concrete invariant >= 12 chars>\""
            )
        ));
    }
}

fn format_priority_breakdown(style: Style, findings: &[Finding]) -> String {
    let mut counts = [0usize; 4];
    for f in findings {
        let (_, rank, _) = finding_priority(f);
        if let Some(slot) = counts.get_mut(usize::from(rank)) {
            *slot += 1;
        }
    }
    let labels = [
        ("P0", Tone::BrightRedBold),
        ("P1", Tone::BrightYellowBold),
        ("P2", Tone::BrightMagentaBold),
        ("P3", Tone::BrightBlueBold),
    ];
    let parts: Vec<String> = counts
        .iter()
        .enumerate()
        .filter(|(_, c)| **c > 0)
        .map(|(i, c)| style.paint(labels[i].1, &format!("{}:{c}", labels[i].0)))
        .collect();
    parts.join(" ")
}

/// Renders all findings grouped by unique `rule_id` so `why`, `fix`, and `complexity` appear once.
fn render_rule_grouped_human(
    out: &mut String,
    style: Style,
    findings: &[Finding],
    verbosity: Verbosity,
    verbose_overflow: VerboseOverflow,
) {
    let mut by_rule: BTreeMap<(&str, &str), Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        by_rule
            .entry((f.rule_id.as_str(), f.fix.trim()))
            .or_default()
            .push(f);
    }
    let mut groups: Vec<Vec<&Finding>> = by_rule.into_values().collect();
    for group in &mut groups {
        group.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.line.cmp(&b.line)));
    }
    groups.sort_by(|a, b| {
        finding_priority(a[0])
            .1
            .cmp(&finding_priority(b[0]).1)
            .then_with(|| b.len().cmp(&a.len()))
            .then_with(|| a[0].rule_id.cmp(&b[0].rule_id))
    });

    for (idx, group) in groups.iter().enumerate() {
        if idx > 0 {
            out.push_str("\n\n");
        }
        render_rule_entry(
            out,
            style,
            group,
            LocMode::FileAndLine,
            "",
            verbosity,
            verbose_overflow,
        );
    }
    out.push_str("\n\n");
}

/// Groups findings within a bucket by `rule_id` so identical issues share `why` and `fix`.
fn render_bucket_rules(
    out: &mut String,
    style: Style,
    items: &[&Finding],
    loc_mode: LocMode,
    verbosity: Verbosity,
    verbose_overflow: VerboseOverflow,
) {
    let mut by_rule: Vec<(&str, Vec<&Finding>)> = Vec::new();
    for f in items {
        if let Some((_, list)) = by_rule.iter_mut().find(|(id, _)| *id == f.rule_id.as_str()) {
            list.push(f);
        } else {
            by_rule.push((f.rule_id.as_str(), vec![f]));
        }
    }

    for (idx, (_, group)) in by_rule.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        render_rule_entry(
            out,
            style,
            group,
            loc_mode,
            "  ",
            verbosity,
            verbose_overflow,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextSharing {
    Shared,
    PerItem,
}

struct RuleCardCtx<'a> {
    style: Style,
    rail: &'a str,
    rail_tone: Tone,
    indent: &'a str,
    loc_mode: LocMode,
    what_sharing: TextSharing,
    why_sharing: TextSharing,
    fix_sharing: TextSharing,
}

fn render_rule_entry(
    out: &mut String,
    style: Style,
    group: &[&Finding],
    loc_mode: LocMode,
    indent: &str,
    verbosity: Verbosity,
    verbose_overflow: VerboseOverflow,
) {
    if verbosity == Verbosity::Verbose {
        render_verbose_group(out, style, group, indent, verbose_overflow);
        return;
    }
    let first = group[0];
    let (rail_tone, sev_pill) = match first.severity {
        Severity::Error => (Tone::Red, style.pill(Tone::ErrorPill, "ERROR")),
        Severity::Warning => (Tone::Yellow, style.pill(Tone::WarnPill, "WARN")),
    };
    let rail = style.paint(rail_tone, "│");
    let first_what = clean_finding_what(first);
    let what_sharing = if group.len() > 1
        && !first_what.is_empty()
        && group.iter().all(|f| clean_finding_what(f) == first_what)
    {
        TextSharing::Shared
    } else {
        TextSharing::PerItem
    };
    let first_why = first.why.trim();
    let why_sharing = if !first_why.is_empty() && group.iter().all(|f| f.why.trim() == first_why) {
        TextSharing::Shared
    } else {
        TextSharing::PerItem
    };
    let first_fix = first.fix.trim();
    let fix_sharing = if !first_fix.is_empty() && group.iter().all(|f| f.fix.trim() == first_fix) {
        TextSharing::Shared
    } else {
        TextSharing::PerItem
    };
    let ctx = RuleCardCtx {
        style,
        rail: &rail,
        rail_tone,
        indent,
        loc_mode,
        what_sharing,
        why_sharing,
        fix_sharing,
    };

    render_rule_card_header(out, &ctx, sev_pill, group, &first_what);
    if what_sharing == TextSharing::Shared && loc_mode == LocMode::FileAndLine {
        render_compact_file_locations(out, style, &rail, rail_tone, indent, group);
    } else {
        let sample_cap: usize = 8;
        let shown = group.len().min(sample_cap);
        for f in &group[..shown] {
            render_rule_card_row(out, &ctx, f);
        }
        if group.len() > shown {
            render_rule_card_overflow(out, &ctx, &group[shown..]);
        }
    }
    out.push_str(&format!("{indent}{}\n", style.paint(rail_tone, "╰───")));
}

fn format_meta_summary(group: &[&Finding], fac: &crate::organize::FindingFacets) -> String {
    let unique_files: BTreeSet<&str> = group.iter().map(|f| f.file.as_str()).collect();
    let file_label = if unique_files.len() == 1 {
        "file"
    } else {
        "files"
    };
    let hit_suffix = if group.len() == 1 { "" } else { "s" };
    if fac.tool != "unsloppy" {
        format!(
            "{} hit{hit_suffix} · {} {file_label} · {} · {}",
            group.len(),
            unique_files.len(),
            fac.complexity,
            fac.tool
        )
    } else {
        format!(
            "{} hit{hit_suffix} · {} {file_label} · {}",
            group.len(),
            unique_files.len(),
            fac.complexity
        )
    }
}

fn render_rule_card_header(
    out: &mut String,
    ctx: &RuleCardCtx<'_>,
    sev_pill: String,
    group: &[&Finding],
    first_what: &str,
) {
    let first = group[0];
    let style = ctx.style;
    let indent = ctx.indent;
    let rail = ctx.rail;
    let (prio, _, _) = finding_priority(first);
    let fac = classify_finding(first);
    let meta_summary = format_meta_summary(group, &fac);
    out.push_str(&format!(
        "{indent}{} {sev_pill} {} {} {}\n",
        style.paint(ctx.rail_tone, "╭─"),
        style.paint(priority_tone(prio), prio),
        style.paint(Tone::WhiteBold, &first.rule_id),
        style.paint(Tone::Blue, &format!("({meta_summary})")),
    ));
    if ctx.what_sharing == TextSharing::Shared {
        out.push_str(&format!(
            "{indent}{rail} {} {}\n",
            style.paint(Tone::CyanBold, "what:"),
            style.paint_prose_with_code(
                None,
                Tone::BrightCyan,
                &sanitize_terminal_text(first_what)
            ),
        ));
    }
    if ctx.why_sharing == TextSharing::Shared {
        out.push_str(&format!(
            "{indent}{rail} {}  {}\n",
            style.paint(Tone::YellowBold, "why:"),
            style.paint_prose_with_code(
                Some(Tone::Dim),
                Tone::BrightCyan,
                &sanitize_terminal_text(first.why.trim())
            ),
        ));
    }
    if ctx.fix_sharing == TextSharing::Shared {
        out.push_str(&format!(
            "{indent}{rail} {}  {}\n",
            style.paint(Tone::BrightGreenBold, "fix:"),
            style.paint_prose_with_code(
                Some(Tone::Green),
                Tone::BrightCyan,
                &sanitize_terminal_text(first.fix.trim())
            ),
        ));
    }
}

fn render_rule_card_row(out: &mut String, ctx: &RuleCardCtx<'_>, f: &Finding) {
    let style = ctx.style;
    let indent = ctx.indent;
    let rail = ctx.rail;
    let item_fac = classify_finding(f);
    let loc = if ctx.loc_mode == LocMode::LineOnly {
        format!(
            ":{}",
            style.paint(Tone::BrightYellowBold, &f.line.to_string())
        )
    } else {
        format!(
            "{}{}{}",
            style.paint(Tone::BrightCyan, &sanitize_terminal_text(&f.file)),
            style.paint(Tone::Dim, ":"),
            style.paint(Tone::BrightYellowBold, &f.line.to_string())
        )
    };
    let fp_mark = if item_fac.possible_false_positive {
        format!(" {}", style.paint(Tone::BrightMagentaBold, "~"))
    } else {
        String::new()
    };
    let raw_what = clean_finding_what(f);
    let compact_what = strip_redundant_file_prefix(&raw_what, &f.file);
    out.push_str(&format!(
        "{indent}{rail} {} {loc}{fp_mark}  {}\n",
        style.paint(ctx.rail_tone, "•"),
        style.paint_prose_with_code(
            None,
            Tone::BrightMagenta,
            &sanitize_terminal_text(compact_what)
        ),
    ));
    if f.severity == Severity::Error && !f.snippet.trim().is_empty() {
        let trimmed = sanitize_terminal_text(f.snippet.trim());
        let preview = if trimmed.chars().count() > 110 {
            let head: String = trimmed.chars().take(107).collect();
            format!("{head}…")
        } else {
            trimmed
        };
        out.push_str(&format!(
            "{indent}{rail}     {} {} {}\n",
            style.paint(Tone::Dim, &format!("{:>4} │", f.line)),
            style.paint(Tone::BrightRedBold, "▸"),
            style.paint(Tone::Cyan, &preview),
        ));
    }
    if ctx.why_sharing == TextSharing::PerItem && !f.why.trim().is_empty() {
        out.push_str(&format!(
            "{indent}{rail}     {} {}\n",
            style.paint(Tone::YellowBold, "why:"),
            style.paint_prose_with_code(
                Some(Tone::Dim),
                Tone::BrightCyan,
                &sanitize_terminal_text(f.why.trim())
            ),
        ));
    }
    if ctx.fix_sharing == TextSharing::PerItem && !f.fix.trim().is_empty() {
        out.push_str(&format!(
            "{indent}{rail}     {} {}\n",
            style.paint(Tone::BrightGreenBold, "fix:"),
            style.paint_prose_with_code(
                Some(Tone::Green),
                Tone::BrightCyan,
                &sanitize_terminal_text(f.fix.trim())
            ),
        ));
    }
}

fn render_rule_card_overflow(out: &mut String, ctx: &RuleCardCtx<'_>, hidden_items: &[&Finding]) {
    let hidden_files: BTreeSet<&str> = hidden_items.iter().map(|f| f.file.as_str()).collect();
    let fl = if hidden_files.len() == 1 {
        "file"
    } else {
        "files"
    };
    out.push_str(&format!(
        "{}{} {}\n",
        ctx.indent,
        ctx.rail,
        ctx.style.paint(
            Tone::Dim,
            &format!(
                "… +{} more in {} {fl} (pass `-v` / `--verbose` to show all)",
                hidden_items.len(),
                hidden_files.len()
            )
        )
    ));
}

//! Deduplicated, box-framed verbose terminal renderer for `unsloppy check -v` / `--verbose`.
//!
//! Prints shared rule metadata (`What`, `Why`, `Fix`, `Meta`, facets) once per rule group and
//! lists every matching occurrence with its `file:line`, unique per-hit detail (if distinct),
//! false-positive note, and syntax-colored code snippet, giving humans and agents full context
//! without repeating identical boilerplate hundreds of times.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use unsloppy_schema::types::{Finding, Severity};
use unsloppy_sys::{Style, Tone, sanitize_terminal_text};

use crate::organize::{classify_finding, finding_priority};
use crate::render_opts::priority_tone;

/// Maximum occurrences displayed per rule card when multiple distinct rules are present.
const VERBOSE_MULTI_RULE_CAP: usize = 30;

/// Controls whether verbose rule cards display every occurrence or cap large multi-rule groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VerboseOverflow {
    /// Single distinct rule in the report: display 100% of occurrences.
    ShowAll,
    /// Multiple distinct rules in the report: cap very large groups and emit a recall hint.
    CapPerRule,
}

/// Renders findings in `group` with full diagnostic metadata (`What`, `Why`, `Fix`,
/// `FP?`, `Meta`, `Code`, and full facet tags) deduplicated once per rule card.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WhatDisplay {
    Shared,
    PerItem,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BulletStyle {
    Numbered,
    Dot,
}

struct VerboseCardCtx<'a> {
    style: Style,
    border: &'a str,
    indent: &'a str,
    what_display: WhatDisplay,
    bullet_style: BulletStyle,
}

pub(crate) fn render_verbose_group(
    out: &mut String,
    style: Style,
    group: &[&Finding],
    indent: &str,
    overflow: VerboseOverflow,
) {
    let Some(first) = group.first().copied() else {
        return;
    };
    let border = style.paint(Tone::Dim, "│");
    let first_what = first.what.trim();
    let what_display = if group.iter().all(|f| f.what.trim() == first_what) {
        WhatDisplay::Shared
    } else {
        WhatDisplay::PerItem
    };
    let bullet_style = if group.len() > 1 {
        BulletStyle::Numbered
    } else {
        BulletStyle::Dot
    };
    let ctx = VerboseCardCtx {
        style,
        border: &border,
        indent,
        what_display,
        bullet_style,
    };
    render_verbose_header(out, &ctx, first, group.len());

    let shown = match overflow {
        VerboseOverflow::ShowAll => group.len(),
        VerboseOverflow::CapPerRule => group.len().min(VERBOSE_MULTI_RULE_CAP),
    };
    for (idx, f) in group[..shown].iter().enumerate() {
        render_verbose_item(out, &ctx, idx, f);
    }
    if group.len() > shown {
        render_verbose_overflow(out, &ctx, &first.rule_id, &group[shown..]);
    }
    let _ = writeln!(out, "{indent}{}", style.paint(Tone::Dim, "╰───"));
}

fn render_verbose_header(
    out: &mut String,
    ctx: &VerboseCardCtx<'_>,
    first: &Finding,
    group_len: usize,
) {
    let style = ctx.style;
    let indent = ctx.indent;
    let border = ctx.border;
    let (prio, _, prio_reason) = finding_priority(first);
    let fac = classify_finding(first);
    let sev = match first.severity {
        Severity::Error => style.pill(Tone::ErrorPill, "ERROR"),
        Severity::Warning => style.pill(Tone::WarnPill, "WARN"),
    };
    let count_badge = if group_len > 1 {
        format!(
            " {}",
            style.paint(Tone::BrightCyan, &format!("(×{group_len})"))
        )
    } else {
        String::new()
    };
    let facets = style.paint(
        Tone::Blue,
        &format!(
            "[{} · {} · {} · {} · {}]",
            fac.finding_type, fac.tool, fac.stage, fac.complexity, fac.certainty
        ),
    );
    let _ = writeln!(
        out,
        "{indent}{} {sev} {} {}{count_badge}  {facets}",
        style.paint(Tone::Dim, "╭─"),
        style.paint(priority_tone(prio), prio),
        style.paint(Tone::Bold, &first.rule_id),
    );
    let first_what = first.what.trim();
    if ctx.what_display == WhatDisplay::Shared && !first_what.is_empty() {
        let _ = writeln!(
            out,
            "{indent}{border} {} {}",
            style.paint(Tone::Dim, "What:"),
            sanitize_terminal_text(first_what)
        );
    }
    if !first.why.trim().is_empty() {
        let _ = writeln!(
            out,
            "{indent}{border} {} {}",
            style.paint(Tone::Yellow, "Why :"),
            sanitize_terminal_text(first.why.trim())
        );
    }
    if !first.fix.trim().is_empty() {
        let _ = writeln!(
            out,
            "{indent}{border} {} {}",
            style.paint(Tone::GreenBold, "Fix :"),
            style.paint(Tone::Green, &sanitize_terminal_text(first.fix.trim()))
        );
    }
    let _ = writeln!(
        out,
        "{indent}{border} {} {}",
        style.paint(Tone::Dim, "Meta:"),
        style.paint(
            Tone::Blue,
            &format!(
                "lang={} · layer={} · priority={} ({prio_reason})",
                first.lang.as_str(),
                first.layer.as_str(),
                prio,
            )
        )
    );
}

fn render_verbose_item(out: &mut String, ctx: &VerboseCardCtx<'_>, idx: usize, f: &Finding) {
    let style = ctx.style;
    let indent = ctx.indent;
    let border = ctx.border;
    let item_fac = classify_finding(f);
    let loc = format!(
        "{}:{}",
        style.paint(Tone::Cyan, &sanitize_terminal_text(&f.file)),
        style.paint(Tone::Bold, &f.line.to_string())
    );
    let ws_tag = if item_fac.workspace.is_empty() || item_fac.workspace == "." {
        String::new()
    } else {
        format!(
            " {}",
            style.paint(Tone::Dim, &format!("[{}]", item_fac.workspace))
        )
    };
    let fp_badge = if item_fac.possible_false_positive {
        format!(" {}", style.paint(Tone::MagentaBold, "[likely-fp]"))
    } else {
        String::new()
    };
    let bullet = match ctx.bullet_style {
        BulletStyle::Numbered => format!("{:>3}.", idx + 1),
        BulletStyle::Dot => "  •".to_string(),
    };
    let _ = writeln!(
        out,
        "{indent}{border} {} {loc}{ws_tag}{fp_badge}",
        style.paint(Tone::Dim, &bullet),
    );
    if ctx.what_display == WhatDisplay::PerItem && !f.what.trim().is_empty() {
        let _ = writeln!(
            out,
            "{indent}{border}      {} {}",
            style.paint(Tone::Dim, "What:"),
            sanitize_terminal_text(f.what.trim())
        );
    }
    if let Some(reason) = item_fac.false_positive_reason {
        let _ = writeln!(
            out,
            "{indent}{border}      {} {}",
            style.paint(Tone::MagentaBold, "FP? :"),
            style.paint(Tone::Magenta, reason)
        );
    }
    if !f.snippet.trim().is_empty() {
        let _ = writeln!(
            out,
            "{indent}{border}      {} {}",
            style.paint(Tone::Dim, &format!("{:>4} │", f.line)),
            style.paint(Tone::Cyan, &sanitize_terminal_text(f.snippet.trim()))
        );
    }
}

fn render_verbose_overflow(
    out: &mut String,
    ctx: &VerboseCardCtx<'_>,
    rule_id: &str,
    hidden_items: &[&Finding],
) {
    let hidden_files: BTreeSet<&str> = hidden_items.iter().map(|f| f.file.as_str()).collect();
    let file_label = if hidden_files.len() == 1 {
        "file"
    } else {
        "files"
    };
    let _ = writeln!(
        out,
        "{}{} {}",
        ctx.indent,
        ctx.border,
        ctx.style.paint(
            Tone::Dim,
            &format!(
                "… +{} more in {} {file_label} (run: unsloppy check --rule {} --verbose)",
                hidden_items.len(),
                hidden_files.len(),
                sanitize_terminal_text(rule_id),
            )
        )
    );
}

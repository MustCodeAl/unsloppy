//! Deduplicated, box-framed verbose terminal renderer for `unsloppy check -v` / `--verbose`.
//!
//! Prints shared rule metadata (`What`, `Why`, `Fix`, `Meta`, facets) once per rule group and
//! lists every matching occurrence with its `file:line`, unique per-hit detail (if distinct),
//! false-positive note, and syntax-colored code snippet — giving humans and agents full context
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
    let (prio, _, prio_reason) = finding_priority(first);
    let fac = classify_finding(first);
    let sev = match first.severity {
        Severity::Error => style.pill(Tone::ErrorPill, "ERROR"),
        Severity::Warning => style.pill(Tone::WarnPill, "WARN"),
    };
    let border = style.paint(Tone::Dim, "│");
    let count_badge = if group.len() > 1 {
        format!(
            " {}",
            style.paint(Tone::BrightCyan, &format!("(×{})", group.len()))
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
    let uniform_what = group.iter().all(|f| f.what.trim() == first_what);
    if uniform_what && !first_what.is_empty() {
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

    let shown = match overflow {
        VerboseOverflow::ShowAll => group.len(),
        VerboseOverflow::CapPerRule => group.len().min(VERBOSE_MULTI_RULE_CAP),
    };

    for (idx, f) in group[..shown].iter().enumerate() {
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
        let bullet = if group.len() > 1 {
            format!("{:>3}.", idx + 1)
        } else {
            "  •".to_string()
        };
        let _ = writeln!(
            out,
            "{indent}{border} {} {loc}{ws_tag}{fp_badge}",
            style.paint(Tone::Dim, &bullet),
        );
        if !uniform_what && !f.what.trim().is_empty() {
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

    if group.len() > shown {
        let hidden = group.len() - shown;
        let hidden_files: BTreeSet<&str> = group[shown..].iter().map(|f| f.file.as_str()).collect();
        let file_label = if hidden_files.len() == 1 {
            "file"
        } else {
            "files"
        };
        let _ = writeln!(
            out,
            "{indent}{border} {}",
            style.paint(
                Tone::Dim,
                &format!(
                    "… +{hidden} more in {} {file_label} (run: unsloppy check --rule {} --verbose)",
                    hidden_files.len(),
                    sanitize_terminal_text(&first.rule_id),
                )
            )
        );
    }

    let _ = writeln!(out, "{indent}{}", style.paint(Tone::Dim, "╰───"));
}

//! Compact location, pass-line, quiet-mode, and sorting helpers for human check output.

use std::collections::BTreeMap;

use crate::batch_hints::finding_priority;
use crate::organize::{GroupBy, classify_finding, group_key};
use crate::render_opts::{Verbosity, priority_tone, score_colored, score_meter_bar};
use core_contract::types::{AuditSummary, Finding, Severity};
use core_io::{Style, Tone, sanitize_terminal_text};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum LocMode {
    LineOnly,
    FileAndLine,
}

pub(crate) fn clean_finding_what(f: &Finding) -> String {
    if classify_finding(f).possible_false_positive {
        f.what
            .replace(" [unmatched rename/move]", "")
            .trim()
            .to_string()
    } else {
        f.what.trim().to_string()
    }
}

pub(crate) fn strip_redundant_file_prefix<'a>(what: &'a str, file: &str) -> &'a str {
    let prefix_single = format!("File '{file}' ");
    if let Some(rest) = what.strip_prefix(&prefix_single) {
        return rest;
    }
    let prefix_tick = format!("File `{file}` ");
    if let Some(rest) = what.strip_prefix(&prefix_tick) {
        return rest;
    }
    what
}

pub(crate) fn render_compact_file_locations(
    out: &mut String,
    style: Style,
    rail: &str,
    rail_tone: Tone,
    indent: &str,
    group: &[&Finding],
) {
    let mut by_file: BTreeMap<&str, (Vec<usize>, bool)> = BTreeMap::new();
    for f in group {
        let entry = by_file
            .entry(f.file.as_str())
            .or_insert_with(|| (Vec::new(), false));
        entry.0.push(f.line);
        if classify_finding(f).possible_false_positive {
            entry.1 = true;
        }
    }
    let mut rows: Vec<(&str, Vec<usize>, bool)> = by_file
        .into_iter()
        .map(|(file, (mut lines, fp))| {
            lines.sort_unstable();
            lines.dedup();
            (file, lines, fp)
        })
        .collect();
    rows.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(b.0)));

    let file_cap = 8usize;
    let shown_files = rows.len().min(file_cap);
    let pad_width = rows[..shown_files]
        .iter()
        .map(|(file, _, _)| file.len())
        .max()
        .unwrap_or(0)
        .min(52);

    for (file, lines, is_fp) in &rows[..shown_files] {
        let clean_file = sanitize_terminal_text(file);
        let padding = " ".repeat(pad_width.saturating_sub(clean_file.len()));
        let line_cap = 8usize;
        let shown_lines: Vec<String> = lines
            .iter()
            .take(line_cap)
            .map(|l| style.paint(Tone::BrightYellowBold, &l.to_string()))
            .collect();
        let line_tail = if lines.len() > line_cap {
            format!(
                " {}",
                style.paint(Tone::Dim, &format!("(+{} more)", lines.len() - line_cap))
            )
        } else {
            String::new()
        };
        let fp_mark = if *is_fp {
            format!(" {}", style.paint(Tone::BrightMagentaBold, "~"))
        } else {
            String::new()
        };
        let label = if lines.len() == 1 { "line" } else { "lines" };
        out.push_str(&format!(
            "{indent}{rail} {} {}{padding} {} {} {}{line_tail}{fp_mark}\n",
            style.paint(rail_tone, "•"),
            style.paint(Tone::BrightCyan, &clean_file),
            style.paint(Tone::Dim, ":"),
            style.paint(Tone::Dim, label),
            shown_lines.join(&style.paint(Tone::Dim, ", ")),
        ));
    }

    if rows.len() > shown_files {
        let rem_files = rows.len() - shown_files;
        let rem_hits: usize = rows[shown_files..].iter().map(|(_, ls, _)| ls.len()).sum();
        let fl = if rem_files == 1 { "file" } else { "files" };
        out.push_str(&format!(
            "{indent}{rail} {}\n",
            style.paint(
                Tone::Dim,
                &format!(
                    "… +{rem_hits} more across {rem_files} {fl} (pass `-v` / `--verbose` to show all)"
                )
            )
        ));
    }
}

pub(crate) fn format_collapsed_locations(
    style: Style,
    group: &[&Finding],
    loc_mode: LocMode,
) -> String {
    if loc_mode == LocMode::LineOnly {
        let mut lines: Vec<usize> = group.iter().map(|f| f.line).collect();
        lines.sort_unstable();
        lines.dedup();
        let joined: Vec<String> = lines.iter().map(ToString::to_string).collect();
        return format!("lines {}", style.paint(Tone::Bold, &joined.join(", ")));
    }

    let mut by_file: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for f in group {
        by_file.entry(f.file.as_str()).or_default().push(f.line);
    }
    let parts: Vec<String> = by_file
        .into_iter()
        .map(|(file, mut lines)| {
            lines.sort_unstable();
            lines.dedup();
            let ls: Vec<String> = lines.iter().map(ToString::to_string).collect();
            format!(
                "{}:{}",
                style.paint(Tone::Cyan, &sanitize_terminal_text(file)),
                style.paint(Tone::Bold, &ls.join(","))
            )
        })
        .collect();
    parts.join("; ")
}

pub(crate) fn format_counts(style: Style, errs: usize, warns: usize) -> String {
    let err_label = if errs == 1 { "error" } else { "errors" };
    let warn_label = if warns == 1 { "warning" } else { "warnings" };
    match (errs, warns) {
        (0, 0) => style.paint(Tone::Green, "0 issues"),
        (e, 0) => style.paint(Tone::RedBold, &format!("{e} {err_label}")),
        (0, w) => style.paint(Tone::YellowBold, &format!("{w} {warn_label}")),
        (e, w) => format!(
            "{}, {}",
            style.paint(Tone::RedBold, &format!("{e} {err_label}")),
            style.paint(Tone::YellowBold, &format!("{w} {warn_label}")),
        ),
    }
}

pub(crate) fn render_pass_line(
    style: Style,
    summary: &AuditSummary,
    verbosity: Verbosity,
) -> String {
    let waived_part = if summary.waived_count > 0 {
        format!(
            " · {}",
            style.paint(Tone::Dim, &format!("{} waived", summary.waived_count))
        )
    } else {
        String::new()
    };
    if verbosity == Verbosity::Quiet {
        return format!(
            "{} {} files{waived_part} · score {}/100 · {}ms\n",
            style.paint(Tone::GreenBold, "PASS"),
            summary.files_scanned,
            summary.score,
            summary.duration_ms
        );
    }
    format!(
        "{}  {} files{waived_part} · {} · score {} {}\n",
        style.pill(Tone::PassPill, "PASS"),
        style.paint(Tone::BrightCyan, &summary.files_scanned.to_string()),
        style.paint(Tone::Green, &format!("{} ms", summary.duration_ms)),
        style.paint(Tone::BrightGreenBold, &format!("{}/100", summary.score)),
        score_meter_bar(style, summary.score, 0, 0),
    )
}

pub(crate) fn render_check_quiet(
    style: Style,
    findings: &[Finding],
    summary: &AuditSummary,
    group_by: GroupBy,
) -> String {
    let mut out = String::new();
    let mut by_rule: BTreeMap<&str, Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        by_rule.entry(f.rule_id.as_str()).or_default().push(f);
    }
    let mut groups: Vec<Vec<&Finding>> = by_rule.into_values().collect();
    groups.sort_by(|a, b| {
        finding_priority(a[0])
            .1
            .cmp(&finding_priority(b[0]).1)
            .then_with(|| b.len().cmp(&a.len()))
            .then_with(|| a[0].rule_id.cmp(&b[0].rule_id))
    });
    let _ = group_by;
    for group in groups {
        let first = group[0];
        let (prio, _, _) = finding_priority(first);
        let sev = match first.severity {
            Severity::Error => style.paint(Tone::RedBold, "ERROR"),
            Severity::Warning => style.paint(Tone::YellowBold, "WARN"),
        };
        let locs = format_collapsed_locations(style, &group, LocMode::FileAndLine);
        out.push_str(&format!(
            "{sev} {} {} {locs} — {}\n",
            style.paint(priority_tone(prio), prio),
            style.paint(Tone::Bold, &first.rule_id),
            style.paint(Tone::Green, &sanitize_terminal_text(&first.fix)),
        ));
    }
    let counts = format_counts(style, summary.errors, summary.warnings);
    let score_str = score_colored(
        style,
        summary.errors,
        summary.warnings,
        &format!("{}/100", summary.score),
    );
    out.push_str(&format!(
        "{counts} · score {score_str} · {}ms\n",
        summary.duration_ms
    ));
    out
}

pub(crate) fn group_findings_sorted<'a>(
    findings: &'a [Finding],
    group_by: GroupBy,
) -> Vec<(String, Vec<&'a Finding>)> {
    let mut map: BTreeMap<String, Vec<&'a Finding>> = BTreeMap::new();
    for f in findings {
        map.entry(group_key(f, group_by)).or_default().push(f);
    }
    let mut rows: Vec<(String, Vec<&'a Finding>)> = map.into_iter().collect();
    for (_, items) in &mut rows {
        items.sort_by(|a, b| {
            let ap = finding_priority(a).1;
            let bp = finding_priority(b).1;
            ap.cmp(&bp)
                .then_with(|| a.file.cmp(&b.file))
                .then_with(|| a.line.cmp(&b.line))
        });
    }
    rows
}

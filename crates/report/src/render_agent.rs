//! Dedicated zero-ANSI, rule-deduplicated diagnostic brief renderer for AI coding agents.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use unsloppy_schema::types::{AuditSummary, Finding, Severity};
use unsloppy_sys::sanitize_terminal_text;

use crate::batch_hints::{BatchEditHint, build_batch_hints};
use crate::concurrency::partition_disjoint_shards;
use crate::organize::{classify_finding, finding_priority};
use crate::render_opts::{RenderOptions, Verbosity};

/// Maximum hotspot entries printed in the agent `HOTSPOTS:` summary line.
const AGENT_HOTSPOT_LIMIT: usize = 5;
/// Per-rule occurrence cap in normal/quiet agent mode when multiple distinct rules are present.
const AGENT_NORMAL_CAP: usize = 8;
/// Per-rule occurrence cap in verbose agent mode when multiple distinct rules are present.
const AGENT_VERBOSE_CAP: usize = 20;
/// Maximum `likely-fp` occurrences expanded per rule group when multiple distinct rules are present.
const AGENT_LIKELY_FP_CAP: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuleCapPolicy {
    Uncapped,
    Capped(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WhatUniformity {
    Uniform,
    PerHit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitCategory {
    Actionable,
    LikelyFalsePositive,
}

struct HotspotAcc<'a> {
    count: usize,
    errors: usize,
    rules: BTreeSet<&'a str>,
}

struct CollapsedFileHits<'a> {
    min_priority_rank: u8,
    count: usize,
    lines: Vec<usize>,
    first_finding: &'a Finding,
}

/// Renders a dedicated zero-ANSI, rule-deduplicated diagnostic brief engineered for AI coding agents.
///
/// Orders actionable findings before likely false positives, surfaces top directory/file hotspots,
/// caps large multi-rule groups with deterministic recall commands, collapses same-file lines in
/// non-verbose mode, and emits standalone batch remediation wave hints.
#[must_use]
pub(crate) fn render_check_agent(
    findings: &[Finding],
    summary: &AuditSummary,
    opts: &RenderOptions,
) -> String {
    let verdict = if summary.errors > 0 {
        "FAIL"
    } else if summary.warnings > 0 {
        "WARN"
    } else {
        "PASS"
    };
    let mut out = String::with_capacity(512 + findings.len().saturating_mul(96));
    let _ = writeln!(
        out,
        "UNSLOPPY_REPORT v1 | verdict={verdict} | errors={} | warnings={} | waived={} | score={}/100 | files={} | {}ms",
        summary.errors,
        summary.warnings,
        summary.waived_count,
        summary.score,
        summary.files_scanned,
        summary.duration_ms
    );
    if findings.is_empty() {
        out.push_str("STATUS: CLEAN (zero active findings)\n");
        return out;
    }

    render_agent_hotspots(&mut out, findings);

    let groups = sort_and_group_agent_findings(findings);
    let distinct_rules: BTreeSet<&str> = findings.iter().map(|f| f.rule_id.as_str()).collect();
    let cap_policy = if distinct_rules.len() <= 1 {
        RuleCapPolicy::Uncapped
    } else {
        let cap = match opts.verbosity {
            Verbosity::Verbose => AGENT_VERBOSE_CAP,
            Verbosity::Normal | Verbosity::Quiet => AGENT_NORMAL_CAP,
        };
        RuleCapPolicy::Capped(cap)
    };

    out.push_str("RULES:\n");
    for group in &groups {
        render_agent_rule_group(&mut out, group, opts.verbosity, cap_policy);
    }

    render_agent_waves(&mut out, findings);
    out
}

fn render_agent_hotspots(out: &mut String, findings: &[Finding]) {
    let distinct_dirs: BTreeSet<String> = findings
        .iter()
        .map(|f| classify_finding(f).directory)
        .collect();
    let use_directories = distinct_dirs.len() >= 2;

    let mut buckets: BTreeMap<String, HotspotAcc<'_>> = BTreeMap::new();
    for f in findings {
        let label = if use_directories {
            classify_finding(f).directory
        } else {
            f.file.clone()
        };
        let entry = buckets.entry(label).or_insert_with(|| HotspotAcc {
            count: 0,
            errors: 0,
            rules: BTreeSet::new(),
        });
        entry.count += 1;
        if f.severity == Severity::Error {
            entry.errors += 1;
        }
        entry.rules.insert(f.rule_id.as_str());
    }

    let mut ranked: Vec<(String, HotspotAcc<'_>)> = buckets.into_iter().collect();
    ranked.sort_by(|(la, a), (lb, b)| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.errors.cmp(&a.errors))
            .then_with(|| b.rules.len().cmp(&a.rules.len()))
            .then_with(|| la.cmp(lb))
    });

    let parts: Vec<String> = ranked
        .into_iter()
        .take(AGENT_HOTSPOT_LIMIT)
        .map(|(label, acc)| {
            let f_word = if acc.count == 1 {
                "finding"
            } else {
                "findings"
            };
            let r_count = acc.rules.len();
            let r_word = if r_count == 1 { "rule" } else { "rules" };
            format!(
                "{} ({} {f_word}, {r_count} {r_word})",
                sanitize_terminal_text(&label),
                acc.count,
            )
        })
        .collect();
    if !parts.is_empty() {
        let _ = writeln!(out, "HOTSPOTS: {}", parts.join(" · "));
    }
}

fn hit_sort_rank(f: &Finding) -> u8 {
    if classify_finding(f).possible_false_positive {
        1
    } else {
        0
    }
}

const fn severity_sort_rank(severity: Severity) -> u8 {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
    }
}

fn agent_group_sort_key<'a>(group: &[&'a Finding]) -> (u8, u8, Reverse<usize>, &'a str, &'a str) {
    let min_prio = group
        .iter()
        .map(|f| finding_priority(f).1)
        .min()
        .unwrap_or(3);
    let min_sev = group
        .iter()
        .map(|f| severity_sort_rank(f.severity))
        .min()
        .unwrap_or(1);
    let (rule_id, fix) = group
        .first()
        .copied()
        .map_or(("", ""), |first| (first.rule_id.as_str(), first.fix.trim()));
    (min_prio, min_sev, Reverse(group.len()), rule_id, fix)
}

fn sort_and_group_agent_findings(findings: &[Finding]) -> Vec<Vec<&Finding>> {
    let mut by_rule: BTreeMap<(&str, &str), Vec<&Finding>> = BTreeMap::new();
    for f in findings {
        by_rule
            .entry((f.rule_id.as_str(), f.fix.trim()))
            .or_default()
            .push(f);
    }

    let mut groups: Vec<Vec<&Finding>> = by_rule.into_values().collect();
    for group in &mut groups {
        group.sort_by(|a, b| {
            hit_sort_rank(a)
                .cmp(&hit_sort_rank(b))
                .then_with(|| finding_priority(a).1.cmp(&finding_priority(b).1))
                .then_with(|| severity_sort_rank(a.severity).cmp(&severity_sort_rank(b.severity)))
                .then_with(|| a.file.cmp(&b.file))
                .then_with(|| a.line.cmp(&b.line))
        });
    }
    groups.sort_by(|a, b| agent_group_sort_key(a).cmp(&agent_group_sort_key(b)));
    groups
}

fn render_agent_rule_group(
    out: &mut String,
    group: &[&Finding],
    verbosity: Verbosity,
    cap_policy: RuleCapPolicy,
) {
    let Some(first) = group.first().copied() else {
        return;
    };
    let (prio, _, _) = group
        .iter()
        .copied()
        .min_by_key(|f| finding_priority(f).1)
        .map_or_else(|| finding_priority(first), finding_priority);
    let sev = if group.iter().any(|f| f.severity == Severity::Error) {
        "ERROR"
    } else {
        "WARN"
    };
    let fac = classify_finding(first);
    let rule_id = sanitize_terminal_text(&first.rule_id);
    let _ = writeln!(
        out,
        "- [{prio}/{sev}] {rule_id} (x{}) | tool={} | type={} | complexity={} | fix: {}",
        group.len(),
        fac.tool,
        fac.finding_type,
        fac.complexity,
        sanitize_terminal_text(first.fix.trim()),
    );
    if verbosity == Verbosity::Verbose {
        if !first.why.trim().is_empty() {
            let _ = writeln!(out, "  why: {}", sanitize_terminal_text(first.why.trim()));
        }
        let _ = writeln!(
            out,
            "  meta: lang={} layer={} stage={} certainty={}",
            first.lang.as_str(),
            first.layer.as_str(),
            fac.stage,
            fac.certainty,
        );
    }
    let first_what = first.what.trim();
    let what_uniformity = if group.iter().all(|f| f.what.trim() == first_what) {
        WhatUniformity::Uniform
    } else {
        WhatUniformity::PerHit
    };
    if what_uniformity == WhatUniformity::Uniform
        && !first_what.is_empty()
        && verbosity != Verbosity::Quiet
    {
        let _ = writeln!(out, "  what: {}", sanitize_terminal_text(first_what));
    }

    let mut actionable: Vec<&Finding> = Vec::new();
    let mut likely_fp: Vec<&Finding> = Vec::new();
    for &f in group {
        if classify_finding(f).possible_false_positive {
            likely_fp.push(f);
        } else {
            actionable.push(f);
        }
    }

    let (shown_actionable_len, shown_fp_len) = match cap_policy {
        RuleCapPolicy::Uncapped => (actionable.len(), likely_fp.len()),
        RuleCapPolicy::Capped(cap) => {
            let act_shown = actionable.len().min(cap);
            let remaining = cap.saturating_sub(act_shown);
            let fp_shown = likely_fp.len().min(AGENT_LIKELY_FP_CAP).min(remaining);
            (act_shown, fp_shown)
        }
    };

    render_agent_occurrences(
        out,
        &actionable[..shown_actionable_len],
        HitCategory::Actionable,
        what_uniformity,
        verbosity,
    );
    render_agent_occurrences(
        out,
        &likely_fp[..shown_fp_len],
        HitCategory::LikelyFalsePositive,
        what_uniformity,
        verbosity,
    );

    if actionable.len() > shown_actionable_len {
        let hidden = &actionable[shown_actionable_len..];
        let hidden_files: BTreeSet<&str> = hidden.iter().map(|f| f.file.as_str()).collect();
        let _ = writeln!(
            out,
            "  +{} more in {} file(s) [run: unsloppy check --rule {rule_id} --format agent --verbose]",
            hidden.len(),
            hidden_files.len(),
        );
    }
    if likely_fp.len() > shown_fp_len {
        let suppressed_fp = likely_fp.len() - shown_fp_len;
        let _ = writeln!(
            out,
            "  +{suppressed_fp} likely-fp suppressed (pass --rule {rule_id} to inspect)",
        );
    }
}

fn render_agent_occurrences(
    out: &mut String,
    items: &[&Finding],
    category: HitCategory,
    what_uniformity: WhatUniformity,
    verbosity: Verbosity,
) {
    if items.is_empty() {
        return;
    }
    let fp_tag = match category {
        HitCategory::Actionable => "",
        HitCategory::LikelyFalsePositive => " [likely-fp]",
    };

    if verbosity != Verbosity::Verbose && what_uniformity == WhatUniformity::Uniform {
        let mut by_file: BTreeMap<&str, CollapsedFileHits<'_>> = BTreeMap::new();
        for &f in items {
            let rank = finding_priority(f).1;
            let entry = by_file
                .entry(f.file.as_str())
                .or_insert_with(|| CollapsedFileHits {
                    min_priority_rank: rank,
                    count: 0,
                    lines: Vec::new(),
                    first_finding: f,
                });
            entry.min_priority_rank = entry.min_priority_rank.min(rank);
            entry.count += 1;
            entry.lines.push(f.line);
        }
        let mut rows: Vec<(&str, CollapsedFileHits<'_>)> = by_file.into_iter().collect();
        rows.sort_by(|(fa, a), (fb, b)| {
            a.min_priority_rank
                .cmp(&b.min_priority_rank)
                .then_with(|| fa.cmp(fb))
        });

        for (file, mut hit) in rows {
            let clean_file = sanitize_terminal_text(file);
            if hit.count > 1 {
                hit.lines.sort_unstable();
                hit.lines.dedup();
                let joined: Vec<String> = hit.lines.iter().map(ToString::to_string).collect();
                let _ = writeln!(
                    out,
                    "  @ {clean_file}:{} (x{}){fp_tag}",
                    joined.join(","),
                    hit.count,
                );
            } else {
                let f = hit.first_finding;
                let snippet = sanitize_terminal_text(f.snippet.trim());
                if snippet.is_empty() || verbosity == Verbosity::Quiet {
                    let _ = writeln!(out, "  @ {clean_file}:{}{fp_tag}", f.line);
                } else {
                    let _ = writeln!(out, "  @ {clean_file}:{}{fp_tag} | `{snippet}`", f.line);
                }
            }
        }
        return;
    }

    for f in items {
        let snippet = sanitize_terminal_text(f.snippet.trim());
        let detail = if what_uniformity == WhatUniformity::PerHit && !f.what.trim().is_empty() {
            format!(" | {}", sanitize_terminal_text(f.what.trim()))
        } else {
            String::new()
        };
        if snippet.is_empty() || verbosity == Verbosity::Quiet {
            let _ = writeln!(
                out,
                "  @ {}:{}{fp_tag}{detail}",
                sanitize_terminal_text(&f.file),
                f.line
            );
        } else {
            let _ = writeln!(
                out,
                "  @ {}:{}{fp_tag}{detail} | `{snippet}`",
                sanitize_terminal_text(&f.file),
                f.line
            );
        }
    }
}

fn render_agent_waves(out: &mut String, findings: &[Finding]) {
    let hints = build_batch_hints(findings);
    let repeatable: Vec<&BatchEditHint> = hints.iter().filter(|h| h.count >= 2).collect();
    let shards = partition_disjoint_shards(findings);
    let has_parallel_shards = shards.parallel_shards.len() >= 2;
    let has_serial = !shards.serial_shards.is_empty();

    if !repeatable.is_empty() || has_parallel_shards {
        out.push_str("WAVES:\n");
        for (idx, h) in repeatable.iter().take(6).enumerate() {
            let targets: Vec<String> = h
                .targets
                .iter()
                .take(4)
                .map(|t| sanitize_terminal_text(&t.file))
                .collect();
            let _ = writeln!(
                out,
                "- wave={} prio={} strategy={} action={} parallel={} rule={} count={} files={} sample=[{}]",
                idx + 1,
                h.priority,
                h.strategy,
                h.action,
                h.parallel_safe,
                sanitize_terminal_text(&h.rule_id),
                h.count,
                h.targets.len(),
                targets.join(", "),
            );
        }
        if has_parallel_shards {
            let total = shards.parallel_shards.len();
            let shard_parts: Vec<String> = shards
                .parallel_shards
                .iter()
                .take(6)
                .map(|s| {
                    let fc = s.owned_files.len();
                    let fl = if fc == 1 { "file" } else { "files" };
                    format!(
                        "{}={} ({fc} {fl})",
                        s.shard_id,
                        sanitize_terminal_text(&s.scope),
                    )
                })
                .collect();
            let overflow_note = if total > 6 {
                format!(" (+{} more)", total - 6)
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "- shards: {}{overflow_note} [run: --shard N/{total}]",
                shard_parts.join(" · "),
            );
        }
        if has_serial && (!repeatable.is_empty() || has_parallel_shards) {
            let serial_files: Vec<String> = shards
                .serial_shards
                .iter()
                .take(4)
                .map(|s| sanitize_terminal_text(&s.scope))
                .collect();
            let extra = if shards.serial_shards.len() > 4 {
                format!(", +{} more", shards.serial_shards.len() - 4)
            } else {
                String::new()
            };
            let _ = writeln!(out, "- serial: [{}{extra}]", serial_files.join(", "));
        }
    }

    out.push_str("NEXT:\n");
    out.push_str("- verify: unsloppy check --changed --strict --format agent --verbose\n");
    if !repeatable.is_empty() || has_parallel_shards {
        out.push_str("- batch : unsloppy plan --script python -o fix.py\n");
    }
}

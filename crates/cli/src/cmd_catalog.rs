//! Command handlers for `unsloppy rules` and `unsloppy waivers`.

use std::path::Path;

use serde_json::{Value, json};
use unsloppy_engine::pack::LanguagePack;
use unsloppy_policy::load_project_waivers;
use unsloppy_scan::rules::rule_matches_query;
use unsloppy_schema::time::{is_waiver_expired, today_ymd};
use unsloppy_schema::types::{Lang, OutputFormat, RuleSpec};
use unsloppy_sys::{Style, Tone, sanitize_terminal_text};

use crate::args::CliOutput;
use crate::io_out::{write_diag_suggestion, write_out};

/// Lists deterministic rules (`unsloppy rules list`).
pub(crate) fn handle_rules_list(
    lang: Option<Lang>,
    query: Option<&str>,
    format: OutputFormat,
    packs: &[&dyn LanguagePack],
) -> i32 {
    let q = query.map(str::to_ascii_lowercase);
    let mut rules: Vec<&RuleSpec> = Vec::new();
    for spec in unsloppy_scan::rules::CORE_RULES {
        rules.push(spec);
    }
    for pack in packs {
        for spec in pack.rules() {
            rules.push(spec);
        }
    }
    rules.retain(|r| {
        let lang_ok = lang.is_none_or(|l| r.lang == l);
        let q_ok = q
            .as_deref()
            .is_none_or(|needle| rule_matches_query(r, needle));
        lang_ok && q_ok
    });

    if format == OutputFormat::Json {
        let vals: Vec<Value> = rules
            .iter()
            .map(|r| {
                json!({
                    "id": r.id,
                    "lang": r.lang.as_str(),
                    "layer": r.layer.as_str(),
                    "severity": r.default_severity.as_str(),
                    "summary": r.summary,
                    "why": r.why,
                    "fix": r.fix,
                })
            })
            .collect();
        let root = json!({ "total": vals.len(), "rules": vals });
        write_out(&format!("{root:#}\n"));
    } else if format == OutputFormat::Markdown {
        let mut out = format!(
            "## unsloppy rules ({})\n\n| ID | Lang | Sev | Summary |\n|---|---|---|---|\n",
            rules.len()
        );
        for r in &rules {
            out.push_str(&format!(
                "| `{}` | {} | {} | {} |\n",
                r.id,
                r.lang.as_str(),
                r.default_severity.as_str(),
                r.summary
            ));
        }
        write_out(&out);
    } else {
        let style = Style::stdout();
        let mut out = style.section(&format!("Deterministic Rules ({})", rules.len()));
        for r in &rules {
            out.push_str(&format!(
                "  {} [{} · {}]: {}\n",
                style.paint(Tone::Bold, r.id),
                style.paint(Tone::Cyan, r.lang.as_str()),
                style.paint(Tone::Yellow, r.default_severity.as_str()),
                r.summary,
            ));
        }
        write_out(&out);
    }
    0
}

/// Shows one deterministic rule in full (`unsloppy rules show <RULE_ID>`).
pub(crate) fn handle_rules_show(
    rule_id: &str,
    output: CliOutput,
    packs: &[&dyn LanguagePack],
) -> i32 {
    let mut found: Option<&RuleSpec> = unsloppy_scan::rules::CORE_RULES
        .iter()
        .find(|r| r.id.eq_ignore_ascii_case(rule_id));
    if found.is_none() {
        for pack in packs {
            if let Some(r) = pack
                .rules()
                .iter()
                .find(|r| r.id.eq_ignore_ascii_case(rule_id))
            {
                found = Some(r);
                break;
            }
        }
    }
    if let Some(r) = found {
        render_rule_details(
            &RuleDetailsView {
                id: r.id,
                lang: r.lang.as_str(),
                layer: r.layer.as_str(),
                severity: r.default_severity.as_str(),
                summary: r.summary,
                why: r.why,
                fix: r.fix,
            },
            output,
        );
        return 0;
    }
    if let Some(b) = unsloppy_scan::rules::lookup_barrierlab_rule_info(rule_id) {
        render_rule_details(
            &RuleDetailsView {
                id: &b.id,
                lang: b.lang.as_str(),
                layer: b.layer.as_str(),
                severity: b.default_severity.as_str(),
                summary: &b.summary,
                why: &b.why,
                fix: &b.fix,
            },
            output,
        );
        return 0;
    }
    write_diag_suggestion(
        format!("Unknown rule '{rule_id}'."),
        "Run `unsloppy rules list` to inspect valid rule IDs.",
    );
    1
}

struct RuleDetailsView<'a> {
    id: &'a str,
    lang: &'a str,
    layer: &'a str,
    severity: &'a str,
    summary: &'a str,
    why: &'a str,
    fix: &'a str,
}

fn render_rule_details(view: &RuleDetailsView<'_>, output: CliOutput) {
    if output == CliOutput::Json {
        let val = json!({
            "id": view.id,
            "lang": view.lang,
            "layer": view.layer,
            "severity": view.severity,
            "summary": view.summary,
            "why": view.why,
            "fix": view.fix,
        });
        write_out(&format!("{val:#}\n"));
    } else {
        let style = Style::stdout();
        write_out(&format!(
            "{} [{} · {} · {}]\n  {} {}\n  {} {}\n  {} {}\n",
            style.paint(Tone::Bold, view.id),
            style.paint(Tone::Cyan, view.lang),
            style.paint(Tone::Blue, view.layer),
            style.paint(Tone::Yellow, view.severity),
            style.paint(Tone::Dim, "What:"),
            view.summary,
            style.paint(Tone::Yellow, "Why :"),
            view.why,
            style.paint(Tone::GreenBold, "Fix :"),
            style.paint(Tone::Green, view.fix),
        ));
    }
}

/// Lists or validates `.unsloppy/waivers.json` (`unsloppy waivers list|check`).
pub(crate) fn handle_waivers(root: &Path, check_mode: WaiversMode, output: CliOutput) -> i32 {
    let (waivers, _parse_findings) = load_project_waivers(root);
    let today = today_ymd();
    let mut expired = 0usize;
    let rows: Vec<Value> = waivers
        .iter()
        .map(|w| {
            let is_exp = is_waiver_expired(w, &today);
            if is_exp {
                expired += 1;
            }
            json!({
                "rule": w.rule,
                "file": w.file,
                "reason": w.reason,
                "added_at": w.added_at,
                "expires_on": w.expires_on,
                "expired": is_exp,
            })
        })
        .collect();

    if output == CliOutput::Json {
        let val = json!({
            "total": rows.len(),
            "expired": expired,
            "waivers": rows,
        });
        write_out(&format!("{val:#}\n"));
    } else {
        let style = Style::stdout();
        if waivers.is_empty() {
            write_out(&format!(
                "{} 0 active waivers in `.unsloppy/waivers.json`.\n",
                style.paint(Tone::GreenBold, "WAIVERS")
            ));
        } else {
            let mut out = style.section(&format!("Project Waivers ({})", waivers.len()));
            for w in &waivers {
                let is_exp = is_waiver_expired(w, &today);
                let tag = if is_exp {
                    style.paint(Tone::RedBold, "[EXPIRED]")
                } else {
                    style.paint(Tone::GreenBold, "[ACTIVE ]")
                };
                let scope = w.file.as_deref().unwrap_or("(repo-wide)");
                out.push_str(&format!(
                    "  {tag} {} {}: {}\n",
                    style.paint(Tone::Bold, &w.rule),
                    style.paint(Tone::Cyan, scope),
                    sanitize_terminal_text(&w.reason)
                ));
            }
            write_out(&out);
        }
    }

    if check_mode == WaiversMode::Check && expired > 0 {
        2
    } else {
        0
    }
}

/// Whether `unsloppy waivers` is listing or enforcing zero expired waivers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaiversMode {
    List,
    Check,
}

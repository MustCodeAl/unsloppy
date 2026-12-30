//! Command handlers for `status`, `plan`, `rules`, and `waivers`.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use unsloppy_engine::pack::{LanguagePack, ProbeLevel};
use unsloppy_engine::runner::{CheckOptions, ScanScope, run_check, run_doctor};
use unsloppy_harnesses::sync::{SyncMode, sync_harnesses};
use unsloppy_policy::load_project_waivers;
use unsloppy_report::batch_hints::check_triage_json;
use unsloppy_report::batch_script::{BatchScriptOptions, generate_batch_script};
use unsloppy_report::builder::receipt_from_json;
use unsloppy_report::concurrency::build_concurrency_plan_json;
use unsloppy_report::organize::{
    GroupBy, build_facets_summary_json, build_organized_json, classify_finding,
};
use unsloppy_report::render_opts::Verbosity;
use unsloppy_schema::config::load_repo_config;
use unsloppy_schema::time::{ExpiryCheck, check_expiry, today_ymd};
use unsloppy_schema::types::{Lang, OutputFormat};
use unsloppy_sys::{Style, Tone, sanitize_terminal_text};

use crate::args::PlanScriptConfig;
use crate::io_out::{write_eyre_suggestion, write_out};

/// Runs unified repository health snapshot (`unsloppy status`).
pub(crate) fn handle_status(
    root: &Path,
    format: OutputFormat,
    verbosity: Verbosity,
    packs: &[&dyn LanguagePack],
) -> i32 {
    let doctor = run_doctor(root, packs);
    let doc_blocking = doctor
        .iter()
        .filter(|c| c.level == ProbeLevel::Blocking)
        .count();
    let doc_degraded = doctor
        .iter()
        .filter(|c| c.level == ProbeLevel::Degraded)
        .count();
    let doc_ok = doctor.len().saturating_sub(doc_blocking + doc_degraded);

    let check_res = run_check(root, &CheckOptions::default_now(), packs);
    let (errors, warnings, score, files_scanned, fp_count) = match &check_res {
        Ok(rep) => {
            let fp = rep
                .findings
                .iter()
                .filter(|f| classify_finding(f).possible_false_positive)
                .count();
            (
                rep.summary.errors,
                rep.summary.warnings,
                rep.summary.score,
                rep.summary.files_scanned,
                fp,
            )
        }
        Err(_) => (0, 0, 0, 0, 0),
    };

    let receipt_path = root.join(".unsloppy/receipt.json");
    let receipt_status = match fs::read_to_string(receipt_path) {
        Ok(raw) => match receipt_from_json(&raw) {
            Ok(rec) if rec.tainted => format!("{} (tainted)", rec.status.as_str()),
            Ok(rec) => format!("{} (clean)", rec.status.as_str()),
            Err(_) => "malformed".to_string(),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => "none".to_string(),
        Err(err) => format!("unreadable ({})", err.kind()),
    };

    let today = today_ymd();
    let waivers = load_project_waivers(root).0;
    let expired_waivers = waivers
        .iter()
        .filter(|w| {
            w.expires_on
                .as_deref()
                .is_some_and(|d| check_expiry(d, &today) == ExpiryCheck::Expired)
        })
        .count();

    let sync_state = match sync_harnesses(root, SyncMode::Check) {
        Ok(rep) if rep.in_sync => format!("in-sync ({})", rep.total_files),
        Ok(rep) => format!("drifted ({}/{})", rep.drifted.len(), rep.total_files),
        Err(_) => "unknown".to_string(),
    };

    if format == OutputFormat::Json {
        let val = json!({
            "doctor": { "ok": doc_ok, "degraded": doc_degraded, "blocking": doc_blocking },
            "check": {
                "files_scanned": files_scanned,
                "errors": errors,
                "warnings": warnings,
                "possible_false_positives": fp_count,
                "score": score,
            },
            "receipt": receipt_status,
            "waivers": { "total": waivers.len(), "expired": expired_waivers },
            "ai_sync": sync_state,
        });
        write_out(&format!("{val:#}\n"));
    } else if format == OutputFormat::Markdown {
        write_out(&format!(
            "## unsloppy status\n\n| Dimension | Value |\n|---|---|\n| Doctor | {doc_ok} ok · {doc_degraded} degraded · {doc_blocking} blocking |\n| Static D0 | score {score}/100 ({errors} errors · {warnings} warnings · {files_scanned} files) |\n| Receipt | {receipt_status} |\n| Waivers | {} active ({expired_waivers} expired) |\n| AI Sync | {sync_state} |\n",
            waivers.len()
        ));
    } else if verbosity == Verbosity::Quiet {
        let style = Style::stdout();
        write_out(&format!(
            "{} doc:{doc_ok}/{doc_degraded}/{doc_blocking} d0:{errors}err/{warnings}warn score:{score}/100 rcpt:{receipt_status} wv:{}/{expired_waivers} sync:{sync_state}\n",
            style.paint(Tone::CyanBold, "STATUS"),
            waivers.len()
        ));
    } else {
        let style = Style::stdout();
        let mut out = style.section("unsloppy status");
        out.push_str(&format!(
            "  {} {} ok · {} degraded · {} blocking\n",
            style.paint(Tone::Dim, "Doctor  :"),
            style.paint(Tone::Green, &doc_ok.to_string()),
            style.paint(Tone::Yellow, &doc_degraded.to_string()),
            style.paint(Tone::RedBold, &doc_blocking.to_string()),
        ));
        out.push_str(&format!(
            "  {} score {} ({} · {} · {} files)\n",
            style.paint(Tone::Dim, "Static  :"),
            style.paint(
                if errors > 0 {
                    Tone::RedBold
                } else {
                    Tone::GreenBold
                },
                &format!("{score}/100")
            ),
            style.paint(Tone::RedBold, &format!("{errors} errors")),
            style.paint(Tone::YellowBold, &format!("{warnings} warnings")),
            files_scanned,
        ));
        out.push_str(&format!(
            "  {} {}\n",
            style.paint(Tone::Dim, "Receipt :"),
            style.paint(Tone::Cyan, &receipt_status),
        ));
        out.push_str(&format!(
            "  {} {} active ({} expired)\n",
            style.paint(Tone::Dim, "Waivers :"),
            waivers.len(),
            expired_waivers,
        ));
        out.push_str(&format!(
            "  {} {}\n",
            style.paint(Tone::Dim, "AI Sync :"),
            style.paint(Tone::Blue, &sync_state),
        ));
        write_out(&out);
    }

    if doc_blocking > 0 || errors > 0 || expired_waivers > 0 {
        2
    } else {
        0
    }
}

/// Parameters for `unsloppy plan` dispatch.
pub(crate) struct PlanRequest<'a> {
    pub(crate) root: &'a Path,
    pub(crate) scope: ScanScope,
    pub(crate) lang: Option<Lang>,
    pub(crate) group_by: GroupBy,
    pub(crate) format: OutputFormat,
    pub(crate) verbosity: Verbosity,
    pub(crate) script: Option<&'a PlanScriptConfig>,
    pub(crate) out_file: Option<&'a Path>,
}

/// Emits prioritized concurrency wave & batch-edit plan (`unsloppy plan`).
pub(crate) fn handle_plan(req: &PlanRequest<'_>, packs: &[&dyn LanguagePack]) -> i32 {
    let mut opts = CheckOptions::default_now();
    opts.scope = req.scope;
    opts.lang_filter = req.lang;
    match run_check(req.root, &opts, packs) {
        Ok(rep) => {
            let rendered = if let Some(sc) = req.script {
                let max_lines = load_repo_config(req.root).map_or(450, |c| c.max_prod_file_lines);
                let script_opts = BatchScriptOptions::new(sc.format)
                    .scope(sc.scope)
                    .false_positives(sc.false_positives)
                    .rules(sc.rules.iter().cloned())
                    .max_file_lines(max_lines);
                let generated = generate_batch_script(&rep.findings, &script_opts);
                if req.format == OutputFormat::Json {
                    format!("{:#}\n", generated.to_json_value())
                } else {
                    generated.content
                }
            } else {
                let (by_file, batch_hints) = check_triage_json(&rep.findings);
                let plan = build_concurrency_plan_json(&rep.findings);
                let facets = build_facets_summary_json(&rep.findings);
                let organized = build_organized_json(&rep.findings, req.group_by);

                if req.format == OutputFormat::Json {
                    let val = json!({
                        "errors": rep.summary.errors,
                        "warnings": rep.summary.warnings,
                        "score": rep.summary.score,
                        "facets": facets,
                        "organized": organized,
                        "by_file": by_file,
                        "batch_hints": batch_hints,
                        "concurrency_plan": plan,
                    });
                    format!("{val:#}\n")
                } else if req.format == OutputFormat::Markdown {
                    render_plan_markdown(&plan, &organized, rep.findings.len())
                } else {
                    render_plan_human(&plan, &organized, rep.findings.len(), req.verbosity)
                }
            };
            if let Some(target) = req.out_file {
                if let Err(err) = unsloppy_sys::atomic_write(target, rendered.as_bytes()) {
                    write_eyre_suggestion(
                        format!(
                            "Failed writing plan output to '{}': {err}",
                            target.display()
                        ),
                        "Verify the destination directory exists and is writable.",
                    );
                    return 1;
                }
            } else {
                write_out(&rendered);
            }
            0
        }
        Err(err) => {
            write_eyre_suggestion(
                format!("Plan failed: {err}"),
                "Run `unsloppy config` to validate `unsloppy.toml` settings.",
            );
            1
        }
    }
}

fn render_plan_markdown(plan: &Value, organized: &Value, total: usize) -> String {
    let waves = plan.get("total_waves").and_then(Value::as_u64).unwrap_or(0);
    let max_p = plan
        .get("max_parallel_agents")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    let mut out = format!(
        "## unsloppy remediation plan ({total} findings · {waves} wave(s) · max {max_p} parallel)\n\n"
    );
    if let Some(arr) = plan.get("waves").and_then(Value::as_array) {
        for w in arr {
            let num = w.get("wave").and_then(Value::as_u64).unwrap_or(0);
            let mode = w
                .get("execution_mode")
                .and_then(Value::as_str)
                .unwrap_or("parallel");
            let count = w.get("tasks").and_then(Value::as_array).map_or(0, Vec::len);
            out.push_str(&format!("- **Wave {num}** (`{mode}`): {count} task(s)\n"));
        }
    }
    let dim = organized
        .get("group_by")
        .and_then(Value::as_str)
        .unwrap_or("file");
    let groups = organized
        .get("total_groups")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    out.push_str(&format!("\nGrouped by `{dim}`: {groups} bucket(s).\n"));
    out
}

fn render_plan_human(
    plan: &Value,
    organized: &Value,
    total: usize,
    verbosity: Verbosity,
) -> String {
    let style = Style::stdout();
    let waves = plan.get("total_waves").and_then(Value::as_u64).unwrap_or(0);
    let max_p = plan
        .get("max_parallel_agents")
        .and_then(Value::as_u64)
        .unwrap_or(1);
    if total == 0 {
        return format!(
            "{} 0 findings — nothing to schedule.\n",
            style.paint(Tone::GreenBold, "PLAN")
        );
    }
    if verbosity == Verbosity::Quiet {
        return format!(
            "{} {total} findings · {waves} wave(s) · max {max_p} parallel\n",
            style.paint(Tone::CyanBold, "PLAN")
        );
    }
    let mut out = style.section("Remediation & Concurrency Plan");
    out.push_str(&format!(
        "  {} {total} findings · {} wave(s) · max {} parallel agent(s)\n",
        style.paint(Tone::Dim, "Summary:"),
        style.paint(Tone::Bold, &waves.to_string()),
        style.paint(Tone::CyanBold, &max_p.to_string()),
    ));
    if let Some(arr) = plan.get("waves").and_then(Value::as_array) {
        for w in arr {
            let num = w.get("wave").and_then(Value::as_u64).unwrap_or(0);
            let mode = w
                .get("execution_mode")
                .and_then(Value::as_str)
                .unwrap_or("parallel");
            let tasks = w.get("tasks").and_then(Value::as_array);
            let count = tasks.map_or(0, Vec::len);
            out.push_str(&format!(
                "  {} Wave {num} [{}] — {count} non-conflicting task(s)\n",
                style.paint(Tone::BlueBold, "▸"),
                style.paint(Tone::Cyan, mode),
            ));
            if verbosity == Verbosity::Verbose
                && let Some(ts) = tasks
            {
                for t in ts {
                    let target = t.get("target").and_then(Value::as_str).unwrap_or(".");
                    let prio = t.get("priority").and_then(Value::as_str).unwrap_or("P2");
                    out.push_str(&format!(
                        "      [{prio}] {}\n",
                        style.paint(Tone::Cyan, &sanitize_terminal_text(target))
                    ));
                }
            }
        }
    }
    if let Some(dim) = organized.get("group_by").and_then(Value::as_str) {
        let gcount = organized
            .get("total_groups")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        out.push_str(&format!(
            "  {} {gcount} group(s) by `{dim}`\n",
            style.paint(Tone::Dim, "Buckets:")
        ));
    }
    out
}

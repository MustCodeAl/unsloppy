//! Command handlers wiring CLI inputs to `unsloppy-engine`, language packs, `unsloppy-harnesses`, and `unsloppy-mcp`.

use std::path::Path;

use serde_json::{Value, json};
use unsloppy_engine::pack::{LanguagePack, doctor_checks_to_json, render_doctor_human};
use unsloppy_engine::runner::{
    ApplyMode, CheckOptions, GateOptions, ScanScope, run_check, run_doctor, run_gate, run_init,
};
use unsloppy_lang_go::GoPack;
use unsloppy_lang_rust::RustPack;
use unsloppy_lang_ts::TypeScriptPack;
use unsloppy_lang_wire::WirePack;
use unsloppy_report::organize::FindingFilter;
use unsloppy_report::render::{
    format_companion_summary_line, render_check_with_options, render_gate_human,
};
use unsloppy_report::render_opts::RenderOptions;
use unsloppy_schema::types::{Phase, StrictMode};

use crate::args::{CliOutput, Command, TaintPolicy, completion_script, parse_args, usage_spec_kdl};
use crate::cmd_ai::{
    handle_ai_crate_context, handle_ai_hooks, handle_ai_review_copy, handle_ai_sync,
};
use crate::cmd_arch::handle_dsm;
use crate::cmd_catalog::{WaiversMode, handle_rules_list, handle_rules_show, handle_waivers};
use crate::cmd_lifecycle::{PlanRequest, handle_plan, handle_status};
use crate::cmd_manage::{
    InstallExtras, InstallRequest, UninstallRequest, UpgradeRequest, handle_config, handle_install,
    handle_uninstall, handle_upgrade,
};
use crate::cmd_mcp::handle_mcp_action;
use crate::cmd_receipt::{handle_inspect, handle_selftest, handle_waive};
use crate::cmd_rust::{handle_deps, handle_timings};
use crate::io_out::{write_diag_suggestion, write_out};

static RUST_PACK: RustPack = RustPack;
static GO_PACK: GoPack = GoPack;
static TS_PACK: TypeScriptPack = TypeScriptPack;
static WIRE_PACK: WirePack = WirePack;
static ALL_PACKS: &[&dyn LanguagePack] = &[&RUST_PACK, &GO_PACK, &TS_PACK, &WIRE_PACK];

/// Dispatches CLI arguments and returns POSIX-style exit code (`0` pass, `1` error, `2` failed check/gate/diff).
#[must_use]
pub(crate) fn dispatch(raw_args: &[String]) -> i32 {
    let cmd = match parse_args(raw_args) {
        Ok(c) => c,
        Err(msg) => {
            write_diag_suggestion(
                msg,
                "Run `unsloppy --help` to inspect available subcommands and flags.",
            );
            return 1;
        }
    };

    let packs = ALL_PACKS;

    match dispatch_primary(cmd, packs) {
        Ok(code) => code,
        Err(other) => dispatch_governance_and_tools(*other, packs),
    }
}

fn dispatch_primary(
    cmd: Command,
    packs: &'static [&'static dyn LanguagePack],
) -> Result<i32, Box<Command>> {
    Ok(match cmd {
        Command::Help(rendered) => {
            write_out(&rendered);
            0
        }
        Command::Version => {
            write_out(&format!("unsloppy {}\n", env!("CARGO_PKG_VERSION")));
            0
        }
        Command::Doctor { root, output } => handle_doctor(&root, packs, output),
        Command::Init {
            root,
            apply,
            output,
        } => handle_init(&root, apply, packs, output),
        Command::Install {
            root,
            method,
            version,
            hooks,
            mcp,
            all,
            dry_run,
            output,
        } => handle_install(InstallRequest {
            cwd: &root,
            method,
            version: version.as_deref(),
            extras: match (hooks || all, mcp || all) {
                (true, true) => InstallExtras::HooksAndMcp,
                (true, false) => InstallExtras::Hooks,
                (false, true) => InstallExtras::Mcp,
                (false, false) => InstallExtras::BinaryOnly,
            },
            mode: if dry_run {
                ApplyMode::DryRun
            } else {
                ApplyMode::Apply
            },
            output,
        }),
        Command::Upgrade {
            root,
            method,
            version,
            check,
            force,
            dry_run,
            output,
        } => handle_upgrade(UpgradeRequest {
            cwd: &root,
            method_arg: method,
            target_version: version.as_deref(),
            check_only: check,
            force,
            dry_run,
            output,
        }),
        Command::Uninstall {
            root,
            method,
            mcp,
            all,
            dry_run,
            output,
        } => handle_uninstall(UninstallRequest {
            cwd: &root,
            method_arg: method,
            remove_mcp: mcp,
            all,
            dry_run,
            output,
        }),
        Command::Config { root, output } => handle_config(&root, output),
        Command::Check {
            root,
            scope,
            strict,
            lang,
            format,
            out_file,
            jobs,
            filter,
            render,
        } => handle_check(
            &CheckDispatch {
                root: &root,
                scope,
                strict,
                lang,
                format,
                out_file: out_file.as_deref(),
                jobs,
                filter: &filter,
                render: &render,
            },
            packs,
        ),
        Command::Status {
            root,
            format,
            verbosity,
        } => handle_status(&root, format, verbosity, packs),
        Command::Plan {
            root,
            scope,
            lang,
            group_by,
            format,
            verbosity,
            script,
            out_file,
        } => handle_plan(
            &PlanRequest {
                root: &root,
                scope,
                lang,
                group_by,
                format,
                verbosity,
                script: script.as_ref(),
                out_file: out_file.as_deref(),
            },
            packs,
        ),
        Command::RulesList {
            lang,
            query,
            format,
        } => handle_rules_list(lang, query.as_deref(), format, packs),
        Command::RulesShow { rule_id, output } => handle_rules_show(&rule_id, output, packs),
        other => return Err(Box::new(other)),
    })
}

fn dispatch_governance_and_tools(cmd: Command, packs: &'static [&'static dyn LanguagePack]) -> i32 {
    match cmd {
        Command::WaiversList { root, output } => handle_waivers(&root, WaiversMode::List, output),
        Command::WaiversCheck { root, output } => handle_waivers(&root, WaiversMode::Check, output),
        Command::Gate {
            root,
            phase,
            strict,
            taint,
            fail_fast,
            lang,
            skip,
            only,
            timeout_secs,
            with,
            receipt,
            jobs,
            output,
        } => handle_gate(
            GateDispatch {
                root: &root,
                phase,
                strict,
                taint,
                fail_fast,
                lang,
                skip,
                only,
                timeout_secs,
                with,
                receipt,
                jobs,
                output,
            },
            packs,
        ),
        Command::Inspect {
            root,
            receipt,
            diff,
            output,
        } => handle_inspect(&root, &receipt, diff.as_ref(), output),
        Command::Waive {
            root,
            rule,
            reason,
            file,
            expires_on,
            output,
        } => handle_waive(
            &root,
            &rule,
            &reason,
            file.as_deref(),
            expires_on.as_deref(),
            packs,
            output,
        ),
        Command::Deps { root, output } => handle_deps(&root, output),
        Command::Dsm { root, output } => handle_dsm(&root, output),
        Command::Timings { root, file, output } => handle_timings(&root, file.as_deref(), output),
        Command::AiSync { out, mode, output } => handle_ai_sync(&out, mode, output),
        Command::AiReviewCopy { output } => handle_ai_review_copy(output),
        Command::AiCrateContext {
            root,
            crate_name,
            mode,
            output,
        } => handle_ai_crate_context(&root, crate_name.as_deref(), mode, output),
        Command::AiHooks {
            root,
            provider,
            backend,
            mode,
            output,
        } => handle_ai_hooks(&root, provider, backend, mode, output),
        Command::Selftest { keep, output } => handle_selftest(keep, packs, output),
        Command::Mcp(action) => handle_mcp_action(&action, packs),
        Command::Completions { target } => match completion_script(target) {
            Ok(rendered) => {
                write_out(&rendered);
                0
            }
            Err(err) => {
                write_diag_suggestion(
                    format!("Completion/MCP generation error: {err}"),
                    "Run `unsloppy completions --help` to inspect supported targets.",
                );
                1
            }
        },
        Command::Spec => {
            write_out(&usage_spec_kdl());
            0
        }
        _ => 1,
    }
}

fn handle_doctor(root: &Path, packs: &[&dyn LanguagePack], output: CliOutput) -> i32 {
    let checks = run_doctor(root, packs);
    let has_blocking = unsloppy_engine::pack::checks_have_blocker(&checks);
    if output == CliOutput::Json {
        let val = doctor_checks_to_json(&checks);
        write_out(&format!("{val:#}\n"));
    } else {
        write_out(&render_doctor_human(&checks));
    }
    if has_blocking { 2 } else { 0 }
}

fn handle_init(
    root: &Path,
    apply: ApplyMode,
    packs: &[&dyn LanguagePack],
    output: CliOutput,
) -> i32 {
    match run_init(root, apply, packs) {
        Ok(actions) => {
            if output == CliOutput::Json {
                let arr: Vec<Value> = actions
                    .into_iter()
                    .map(|a| {
                        json!({
                            "path": a.rel_path,
                            "disposition": a.disposition,
                            "purpose": a.purpose,
                        })
                    })
                    .collect();
                let mode_str = match apply {
                    ApplyMode::DryRun => "dry-run",
                    ApplyMode::Apply => "apply",
                };
                let root_obj = json!({ "mode": mode_str, "actions": arr });
                write_out(&format!("{root_obj:#}\n"));
            } else {
                let heading = match apply {
                    ApplyMode::DryRun => {
                        "=== Init Plan (dry-run preview; pass `--apply` to write files) ===\n"
                    }
                    ApplyMode::Apply => "=== Init Applied ===\n",
                };
                write_out(heading);
                for a in &actions {
                    write_out(&format!(
                        "  [{:<6}] {:<30}: {}\n",
                        a.disposition, a.rel_path, a.purpose
                    ));
                }
            }
            0
        }
        Err(err) => {
            write_diag_suggestion(
                format!("Init failed: {err}"),
                "Check directory permissions or preview planned files with `unsloppy init --dry-run`.",
            );
            1
        }
    }
}

struct CheckDispatch<'a> {
    root: &'a Path,
    scope: ScanScope,
    strict: StrictMode,
    lang: Option<unsloppy_schema::types::Lang>,
    format: unsloppy_schema::types::OutputFormat,
    out_file: Option<&'a Path>,
    jobs: Option<usize>,
    filter: &'a FindingFilter,
    render: &'a RenderOptions,
}

struct GateDispatch<'a> {
    root: &'a Path,
    phase: Phase,
    strict: StrictMode,
    taint: TaintPolicy,
    fail_fast: unsloppy_engine::pack::FailFastMode,
    lang: Option<unsloppy_schema::types::Lang>,
    skip: Vec<String>,
    only: Vec<String>,
    timeout_secs: Option<u64>,
    with: Vec<String>,
    receipt: Option<String>,
    jobs: Option<usize>,
    output: CliOutput,
}

fn handle_check(req: &CheckDispatch<'_>, packs: &[&dyn LanguagePack]) -> i32 {
    if matches!(
        req.format,
        unsloppy_schema::types::OutputFormat::Json
            | unsloppy_schema::types::OutputFormat::Jsonl
            | unsloppy_schema::types::OutputFormat::Sarif
            | unsloppy_schema::types::OutputFormat::Agent
    ) {
        unsloppy_sys::set_color_choice(unsloppy_sys::ColorChoice::Never);
    }
    let mut opts = CheckOptions::default_now();
    opts.scope = req.scope;
    opts.lang_filter = req.lang;
    opts.tool_filter.clone_from(&req.filter.tool);
    opts.jobs = req.jobs;
    match run_check(req.root, &opts, packs) {
        Ok(mut rep) => {
            if !req.filter.is_empty() {
                rep.findings.retain(|f| req.filter.matches(f));
                unsloppy_engine::runner::recompute_summary_counts(&mut rep);
            }
            let mut rendered =
                render_check_with_options(&rep.findings, &rep.summary, req.format, req.render);
            if req.format == unsloppy_schema::types::OutputFormat::Human
                && req.render.verbosity == unsloppy_report::render_opts::Verbosity::Verbose
            {
                let summary_line = format_companion_summary_line(
                    &rep.companions,
                    Some(rep.scheduler.parallel_speedup),
                );
                rendered.push_str(&summary_line);
            }
            if let Some(target) = req.out_file {
                if let Err(err) = unsloppy_sys::atomic_write(target, rendered.as_bytes()) {
                    write_diag_suggestion(
                        format!("Failed writing output to '{}': {err}", target.display()),
                        "Verify the destination directory exists and is writable.",
                    );
                    return 1;
                }
            } else {
                write_out(&rendered);
            }
            if rep.summary.errors > 0
                || (req.strict == StrictMode::Strict && rep.summary.warnings > 0)
            {
                2
            } else {
                0
            }
        }
        Err(err) => {
            write_diag_suggestion(
                format!("Check failed: {err}"),
                "Run `unsloppy config` to validate `unsloppy.toml` and layered configuration sources.",
            );
            1
        }
    }
}

fn handle_gate(req: GateDispatch<'_>, packs: &[&dyn LanguagePack]) -> i32 {
    let mut opts = GateOptions::default_now(req.phase);
    opts.lang_filter = req.lang;
    opts.skip_steps = req.skip;
    opts.with_steps = req.with;
    opts.fail_fast = req.fail_fast;
    opts.receipt_path = req.receipt;
    opts.strict = req.strict;
    opts.timeout_secs = req.timeout_secs;
    opts.only_steps = req.only;
    opts.jobs = req.jobs;
    let outcome = run_gate(req.root, opts, packs);
    match outcome {
        Ok(rep) => {
            if req.output == CliOutput::Json {
                match unsloppy_report::builder::receipt_to_json(&rep.receipt) {
                    Ok(json) => write_out(&json),
                    Err(err) => {
                        write_diag_suggestion(
                            format!("Gate failed: {err}"),
                            "Re-run `unsloppy gate` or inspect receipt serialization state.",
                        );
                        return 1;
                    }
                }
            } else {
                let mut rendered = render_gate_human(&rep.steps, &rep.receipt);
                rendered.push_str(&format_companion_summary_line(
                    &rep.companions,
                    Some(rep.scheduler.parallel_speedup),
                ));
                write_out(&rendered);
            }
            let failed = !rep.passed() || (req.taint == TaintPolicy::Reject && rep.receipt.tainted);
            if failed { 2 } else { 0 }
        }
        Err(err) => {
            write_diag_suggestion(
                format!("Gate failed: {err}"),
                "Run `unsloppy doctor` and `unsloppy config` to diagnose missing tools or malformed configuration.",
            );
            1
        }
    }
}

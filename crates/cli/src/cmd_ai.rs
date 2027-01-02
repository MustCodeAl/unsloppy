//! CLI handlers for `unsloppy ai` (`sync`, `review-copy`, `crate-context`, `hooks`).

use std::path::Path;

use serde_json::json;
use unsloppy_harnesses::hooks::{HookMode, HookProvider, HooksBackend, install_hooks_with_backend};
use unsloppy_harnesses::review_packet::build_copy_review_packet;
use unsloppy_harnesses::sync::{SyncMode, sync_harnesses};
use unsloppy_lang_rust::crate_context::{
    build_crate_context, inspect_crate_surface, write_crate_context,
};

use crate::args::{CliOutput, CrateContextMode, all_help_pages};
use crate::io_out::{write_diag_suggestion, write_json_or_text, write_out};

pub(crate) fn handle_ai_sync(out_dir: &Path, mode: SyncMode, output: CliOutput) -> i32 {
    match sync_harnesses(out_dir, mode) {
        Ok(rep) => {
            if output == CliOutput::Json {
                let val = rep.to_json_value();
                write_out(&format!("{val:#}\n"));
            } else if mode == SyncMode::Check {
                if rep.in_sync {
                    write_out(&format!(
                        "OK: All {} generated plugin/skill/agent files match canonical `ai/` sources.\n",
                        rep.total_files
                    ));
                } else {
                    write_out("DRIFT DETECTED: Generated harness files are out of sync:\n");
                    for d in &rep.drifted {
                        write_out(&format!("  - {d}\n"));
                    }
                    write_out("Run `unsloppy ai sync` to regenerate them cleanly.\n");
                }
            } else {
                write_out(&format!(
                    "Synced {} harness files ({} updated, {} unchanged).\n",
                    rep.total_files,
                    rep.written.len(),
                    rep.unchanged
                ));
            }
            if rep.in_sync { 0 } else { 2 }
        }
        Err(err) => {
            write_diag_suggestion(
                format!("AI sync failed: {err}"),
                "Verify output directory permissions and run `unsloppy ai sync --check`.",
            );
            1
        }
    }
}

pub(crate) fn handle_ai_review_copy(output: CliOutput) -> i32 {
    let helps = all_help_pages();
    let packet = build_copy_review_packet(
        &helps,
        &[
            unsloppy_scan::rules::CORE_RULES,
            unsloppy_lang_rust::rules_catalog::RUST_RULES,
            unsloppy_lang_go::rules_catalog::GO_RULES,
            unsloppy_lang_ts::rules_catalog::TS_RULES,
            unsloppy_lang_wire::rules_catalog::WIRE_RULES,
        ],
    );
    write_json_or_text(output, &json!({ "packet_markdown": packet }), &packet);
    0
}

pub(crate) fn handle_ai_crate_context(
    root: &Path,
    crate_name: Option<&str>,
    mode: CrateContextMode,
    output: CliOutput,
) -> i32 {
    if let Some(name) = crate_name {
        return match inspect_crate_surface(root, name) {
            Ok(api) => {
                if output == CliOutput::Json {
                    let val = api.to_json_value();
                    write_out(&format!("{val:#}\n"));
                } else {
                    write_out(&api.render_markdown());
                }
                0
            }
            Err(err) => {
                write_diag_suggestion(
                    format!("Crate API inspection failed: {err}"),
                    "Verify the crate name matches a package in `Cargo.toml` or workspace members.",
                );
                1
            }
        };
    }

    let res = match mode {
        CrateContextMode::WriteFile => write_crate_context(root).map(|(rep, p)| (rep, Some(p))),
        CrateContextMode::PrintOnly => build_crate_context(root).map(|rep| (rep, None)),
    };
    match res {
        Ok((rep, written_path)) => {
            if output == CliOutput::Json {
                let val = rep.to_json_value(written_path.as_deref());
                write_out(&format!("{val:#}\n"));
            } else {
                write_out(&rep.markdown);
                if let Some(p) = written_path {
                    write_out(&format!("\nWrote crate context to {}\n", p.display()));
                }
            }
            0
        }
        Err(err) => {
            write_diag_suggestion(
                format!("Crate context failed: {err}"),
                "Run inside a Rust project containing a valid `Cargo.toml` manifest.",
            );
            1
        }
    }
}

pub(crate) fn handle_ai_hooks(
    root: &Path,
    provider: HookProvider,
    backend: HooksBackend,
    mode: HookMode,
    output: CliOutput,
) -> i32 {
    match install_hooks_with_backend(root, provider, backend, mode) {
        Ok(rep) => {
            if output == CliOutput::Json {
                let val = rep.to_json_value();
                write_out(&format!("{val:#}\n"));
            } else {
                write_out(&rep.render_human());
            }
            if mode == HookMode::Check && !rep.in_sync {
                2
            } else {
                0
            }
        }
        Err(err) => {
            write_diag_suggestion(
                format!("Hooks install failed: {err}"),
                "Run `unsloppy hooks install --dry-run` to preview changes and inspect existing hook files.",
            );
            1
        }
    }
}

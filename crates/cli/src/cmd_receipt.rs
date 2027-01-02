//! CLI handlers for receipt inspection, human waivers, and live `selftest` probes.

use std::fs;
use std::path::Path;

use unsloppy_engine::pack::LanguagePack;
use unsloppy_engine::selftest::{SelftestKeepMode, run_selftest};
use unsloppy_policy::waiver::{record_project_waiver, waiver_to_json_value};
use unsloppy_report::builder::receipt_from_json;
use unsloppy_report::diff::{diff_receipts, diff_to_json};
use unsloppy_report::render::{render_diff_human, render_receipt_human};

use crate::args::CliOutput;
use crate::io_out::{CliDiagnostic, write_diag_err, write_diag_suggestion, write_out};

pub(crate) fn handle_inspect(
    root: &Path,
    receipt_rel: &Path,
    diff: Option<&(std::path::PathBuf, std::path::PathBuf)>,
    output: CliOutput,
) -> i32 {
    if let Some((base_rel, head_rel)) = diff {
        let base = match read_receipt(&root.join(base_rel), "base receipt") {
            Ok(r) => r,
            Err(err) => {
                write_diag_err(&err);
                return 1;
            }
        };
        let head = match read_receipt(&root.join(head_rel), "head receipt") {
            Ok(r) => r,
            Err(err) => {
                write_diag_err(&err);
                return 1;
            }
        };
        let result = diff_receipts(&base, &head);
        if output == CliOutput::Json {
            write_out(&diff_to_json(&result));
        } else {
            write_out(&render_diff_human(&result));
        }
        return if result.regressed { 2 } else { 0 };
    }

    let path = root.join(receipt_rel);
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            write_diag_suggestion(
                format!("Could not read receipt '{}': {e}", path.display()),
                "Run `unsloppy gate --receipt` first to generate `.unsloppy/receipt.json`.",
            );
            return 1;
        }
    };
    let receipt = match receipt_from_json(&raw) {
        Ok(r) => r,
        Err(e) => {
            write_diag_suggestion(
                format!("Malformed receipt: {e}"),
                "Generate a valid receipt with `unsloppy gate --receipt <path>`.",
            );
            return 1;
        }
    };
    if output == CliOutput::Json {
        write_out(&raw);
    } else {
        write_out(&render_receipt_human(&receipt));
    }
    0
}

fn read_receipt(
    path: &Path,
    label: &str,
) -> Result<unsloppy_schema::types::VerificationReceipt, CliDiagnostic> {
    let raw = fs::read_to_string(path).map_err(|e| {
        CliDiagnostic::with_help(
            format!("Could not read {label} '{}': {e}", path.display()),
            "Generate a valid receipt with `unsloppy gate --receipt <path>`.",
        )
    })?;
    receipt_from_json(&raw).map_err(|e| {
        CliDiagnostic::with_help(
            format!("Invalid {label}: {e}"),
            "Generate a valid receipt with `unsloppy gate --receipt <path>`.",
        )
    })
}

pub(crate) fn handle_waive(
    root: &Path,
    rule: &str,
    reason: &str,
    file: Option<&str>,
    expires_on: Option<&str>,
    packs: &[&dyn LanguagePack],
    output: CliOutput,
) -> i32 {
    let known_core = unsloppy_scan::rules::CORE_RULES
        .iter()
        .any(|r| r.id == rule);
    let known_pack = packs.iter().any(|p| p.rules().iter().any(|r| r.id == rule));
    if !known_core && !known_pack {
        write_diag_suggestion(
            format!("Unknown rule '{rule}'."),
            "Run `unsloppy check` or `unsloppy rules list` to see exact rule IDs emitted for your codebase.",
        );
        return 1;
    }

    match record_project_waiver(root, rule, reason, file, expires_on) {
        Ok(entry) => {
            if output == CliOutput::Json {
                let val = waiver_to_json_value(&entry);
                write_out(&format!("{val:#}\n"));
            } else {
                write_out(&format!(
                    "Recorded waiver for '{}' in .unsloppy/waivers.json.\nNote: active waivers mark verification receipts TAINTED until resolved.\n",
                    entry.rule
                ));
            }
            0
        }
        Err(err) => {
            write_diag_suggestion(
                format!("Waive rejected: {err}"),
                "Provide a concrete technical reason (>= 12 chars, no placeholder text) and valid YYYY-MM-DD expiry.",
            );
            1
        }
    }
}

pub(crate) fn handle_selftest(
    mode: SelftestKeepMode,
    packs: &[&dyn LanguagePack],
    output: CliOutput,
) -> i32 {
    let rep = run_selftest(packs, mode);
    if output == CliOutput::Json {
        let val = rep.to_json_value();
        write_out(&format!("{val:#}\n"));
    } else {
        write_out(&rep.render_human());
    }
    if rep.passed { 0 } else { 2 }
}

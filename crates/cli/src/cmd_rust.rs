//! CLI handlers for Rust lockfile audit (`unsloppy deps`) and build timing analysis (`unsloppy timings`).

use std::path::Path;

use unsloppy_lang_rust::deps::analyze_cargo_lock;
use unsloppy_lang_rust::timings::analyze_build_timings;

use crate::args::CliOutput;
use crate::io_out::{write_eyre_suggestion, write_out};

pub(crate) fn handle_deps(root: &Path, output: CliOutput) -> i32 {
    match analyze_cargo_lock(root) {
        Ok(rep) => {
            if output == CliOutput::Json {
                let val = rep.into_json_value();
                write_out(&format!("{val:#}\n"));
            } else {
                write_out(&rep.render_human());
            }
            0
        }
        Err(err) => {
            write_eyre_suggestion(
                format!("Deps check failed: {err}"),
                "Ensure `Cargo.lock` exists in the repository root (run `cargo generate-lockfile` if needed).",
            );
            1
        }
    }
}

pub(crate) fn handle_timings(root: &Path, file: Option<&Path>, output: CliOutput) -> i32 {
    match analyze_build_timings(root, file) {
        Ok(rep) => {
            if output == CliOutput::Json {
                let val = rep.into_json_value();
                write_out(&format!("{val:#}\n"));
            } else {
                write_out(&rep.render_human());
            }
            0
        }
        Err(err) => {
            write_eyre_suggestion(
                format!("Timings failed: {err}"),
                "Generate a timings report with `cargo build --timings` or pass `--file <path>`.",
            );
            1
        }
    }
}

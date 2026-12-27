//! CLI handler for workspace Dependency Structure Matrix (`unsloppy dsm`).

use std::path::Path;

use unsloppy_scan::dsm::{build_dsm, load_workspace_graph};
use unsloppy_schema::config::load_repo_config;

use crate::args::CliOutput;
use crate::io_out::{write_eyre_suggestion, write_out};

pub(crate) fn handle_dsm(root: &Path, output: CliOutput) -> i32 {
    let cfg = match load_repo_config(root) {
        Ok(c) => c,
        Err(err) => {
            write_eyre_suggestion(
                format!("DSM check failed: {err}"),
                "Run `unsloppy config` to validate `unsloppy.toml` and `crate_order` / `layer_order`.",
            );
            return 1;
        }
    };
    let graph = load_workspace_graph(root);
    let rep = build_dsm(&graph, &cfg.crate_order, &cfg.layer_order);
    let clean = rep.upper_violations.is_empty();
    if output == CliOutput::Json {
        let val = rep.to_json_value();
        write_out(&format!("{val:#}\n"));
    } else {
        write_out(&rep.render_human());
    }
    if clean { 0 } else { 2 }
}

//! `unsloppy` CLI entrypoint.

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod args;
mod cmd_ai;
mod cmd_arch;
mod cmd_catalog;
mod cmd_lifecycle;
mod cmd_manage;
mod cmd_mcp;
mod cmd_receipt;
mod cmd_rust;
mod commands;
mod io_out;

use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    let os_args: Vec<OsString> = std::env::args_os().collect();
    if let Some(response) = args::handle_runtime_endpoint(&os_args) {
        io_out::write_out(&response);
        return ExitCode::SUCCESS;
    }

    let raw_args: Vec<String> = os_args
        .into_iter()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let code = commands::dispatch(&raw_args);
    let byte = u8::try_from(code.clamp(0, 255)).unwrap_or(1);
    ExitCode::from(byte)
}

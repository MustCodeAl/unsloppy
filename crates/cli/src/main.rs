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
use std::io::IsTerminal as _;
use std::process::ExitCode;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EyreColorPolicy {
    Colored,
    Plain,
}

fn is_machine_format_value(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "json" | "jsonl" | "sarif" | "agent" | "tsv" | "compact" | "github"
    )
}

fn eyre_color_policy_from_args(raw_args: &[String]) -> Option<EyreColorPolicy> {
    let mut explicit_color: Option<EyreColorPolicy> = None;
    let mut idx = 0;
    while let Some(arg_str) = raw_args.get(idx) {
        let arg = arg_str.as_str();
        if arg == "--" {
            break;
        }
        if matches!(arg, "--json" | "--jsonl" | "--sarif" | "--agent") {
            return Some(EyreColorPolicy::Plain);
        }
        if let Some(val) = arg.strip_prefix("--format=")
            && is_machine_format_value(val)
        {
            return Some(EyreColorPolicy::Plain);
        }
        if arg == "--format" {
            if let Some(next) = raw_args.get(idx + 1) {
                if is_machine_format_value(next) {
                    return Some(EyreColorPolicy::Plain);
                }
                idx += 1;
            }
        } else if let Some(val) = arg.strip_prefix("--color=") {
            match val.trim().to_ascii_lowercase().as_str() {
                "never" => explicit_color = Some(EyreColorPolicy::Plain),
                "always" => explicit_color = Some(EyreColorPolicy::Colored),
                _ => {}
            }
        } else if arg == "--color"
            && let Some(next) = raw_args.get(idx + 1)
        {
            match next.trim().to_ascii_lowercase().as_str() {
                "never" => explicit_color = Some(EyreColorPolicy::Plain),
                "always" => explicit_color = Some(EyreColorPolicy::Colored),
                _ => {}
            }
            idx += 1;
        }
        idx += 1;
    }
    explicit_color
}

fn resolve_eyre_color_policy(raw_args: &[String]) -> EyreColorPolicy {
    if let Some(policy) = eyre_color_policy_from_args(raw_args) {
        return policy;
    }
    if std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
        || std::env::var("CLICOLOR").is_ok_and(|v| v == "0")
        || std::env::var("TERM").is_ok_and(|v| v.eq_ignore_ascii_case("dumb"))
    {
        return EyreColorPolicy::Plain;
    }
    if std::env::var("CLICOLOR_FORCE").is_ok_and(|v| !v.is_empty() && v != "0") {
        return EyreColorPolicy::Colored;
    }
    if std::io::stderr().is_terminal() {
        EyreColorPolicy::Colored
    } else {
        EyreColorPolicy::Plain
    }
}

fn install_eyre_hooks(raw_args: &[String]) {
    let mut builder = color_eyre::config::HookBuilder::default()
        .display_env_section(false)
        .display_location_section(false);
    if resolve_eyre_color_policy(raw_args) == EyreColorPolicy::Plain {
        builder = builder.theme(color_eyre::config::Theme::new());
    }
    let _ = builder.install();
}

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
    install_eyre_hooks(&raw_args);
    let code = commands::dispatch(&raw_args);
    let byte = u8::try_from(code.clamp(0, 255)).unwrap_or(1);
    ExitCode::from(byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vec_s(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn eyre_color_policy_disables_ansi_for_never_and_machine_formats() {
        assert_eq!(
            eyre_color_policy_from_args(&vec_s(&["--color", "never", "check"])),
            Some(EyreColorPolicy::Plain)
        );
        assert_eq!(
            eyre_color_policy_from_args(&vec_s(&["--color=never", "check"])),
            Some(EyreColorPolicy::Plain)
        );
        assert_eq!(
            eyre_color_policy_from_args(&vec_s(&["--color", "always", "check", "--json"])),
            Some(EyreColorPolicy::Plain)
        );
        assert_eq!(
            eyre_color_policy_from_args(&vec_s(&["check", "--format", "agent"])),
            Some(EyreColorPolicy::Plain)
        );
        assert_eq!(
            eyre_color_policy_from_args(&vec_s(&["check", "--agent"])),
            Some(EyreColorPolicy::Plain)
        );
        assert_eq!(
            eyre_color_policy_from_args(&vec_s(&["check", "--format=sarif"])),
            Some(EyreColorPolicy::Plain)
        );
        assert_eq!(
            eyre_color_policy_from_args(&vec_s(&["--color", "always", "check"])),
            Some(EyreColorPolicy::Colored)
        );
        assert_eq!(eyre_color_policy_from_args(&vec_s(&["check"])), None);
    }
}

//! `usage-rs` conformance tests and generated artifact drift checks (`completions/unsloppy.usage.kdl`,
//! `man/man1/unsloppy.1`, and `docs/CLI_REFERENCE.md`).

use std::path::PathBuf;

use usage_lib::Spec;
use usage_lib::docs::manpage::ManpageRenderer;
use usage_lib::docs::markdown::MarkdownRenderer;
use usage_rs::spec::CommandMeta;
use usage_rs::test::{self as harness, Page};

use super::UnsloppyCli;

fn repo_root() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn assert_or_update(rel_path: &str, generated: &str) {
    let path = repo_root().join(rel_path);
    if std::env::var_os("UNSLOPPY_UPDATE_COMPLETIONS").is_some() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create test directory");
        }
        std::fs::write(&path, generated).expect("write test fixture file");
        return;
    }
    let committed = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        committed == generated,
        "{rel_path} is stale — run: UNSLOPPY_UPDATE_COMPLETIONS=1 cargo test -p unsloppy-cli --bin unsloppy generated_artifacts_match_cli"
    );
}

fn collect_unhinted(command: &CommandMeta<'_>, path: &str, found: &mut Vec<String>) {
    for flag in command.flags().iter().filter(|flag| !flag.hide()) {
        if flag.flag().takes_value
            && flag.choices().is_empty()
            && flag.complete_type().is_none()
            && flag.complete().is_none()
        {
            let name = flag.flag().longs.first().copied().unwrap_or("?");
            found.push(format!("{path} --{name}"));
        }
    }
    for arg in command.args().iter().filter(|arg| !arg.hide()) {
        if arg.choices().is_empty() && arg.complete_type().is_none() && arg.complete().is_none() {
            found.push(format!("{path} <{}>", arg.arg().name));
        }
    }
    for sub in command.subcommands().iter().filter(|cmd| !cmd.hide()) {
        let name = format!("{path} {}", sub.cmd().name);
        collect_unhinted(sub, &name, found);
    }
}

#[test]
fn every_value_says_what_it_takes() {
    let mut found = Vec::new();
    collect_unhinted(UnsloppyCli::spec().root, "unsloppy", &mut found);
    assert!(
        found.is_empty(),
        "these CLI values fall back to filename completion; give each a value_hint, choices, or value_enum:\n{}",
        found.join("\n")
    );
}

#[test]
fn usage_spec_exposes_subcommands_completions_conflicts_and_defaults() {
    let cands = harness::candidates(UnsloppyCli::spec(), "unsloppy ch");
    assert!(cands.iter().any(|c| c == "check"));

    let lang_cands = harness::candidates(UnsloppyCli::spec(), "unsloppy check --lang ");
    assert!(lang_cands.iter().any(|c| c == "rust"));
    assert!(lang_cands.iter().any(|c| c == "typescript"));

    let color_cands = harness::candidates(UnsloppyCli::spec(), "unsloppy --color ");
    assert!(color_cands.iter().any(|c| c == "auto"));
    assert!(color_cands.iter().any(|c| c == "never"));

    let out_ans = harness::completion(UnsloppyCli::spec(), "unsloppy check --out ");
    assert_eq!(out_ans.files, Some(usage_rs::test::Files::Any));

    let kdl = UnsloppyCli::to_kdl();
    assert!(kdl.contains("bin unsloppy"));
    assert!(kdl.contains("effect"));
    assert!(kdl.contains("post-build"));
    assert!(kdl.contains("color"));
    assert!(kdl.contains("UNSLOPPY_GATE_TIMEOUT_SECS"));

    let ai_help = harness::help(UnsloppyCli::spec(), &["ai"], Page::Long);
    assert!(ai_help.contains("crate-context"));
    assert!(ai_help.contains("hooks"));

    // Unknown flag rejected
    let words = harness::argv(["check", "--definitely-unknown-flag"]);
    let err = harness::parse(UnsloppyCli::spec(), &words.words(), UnsloppyCli::parse_from)
        .expect_err("invalid CLI invocation should fail parsing");
    assert!(err.contains("unknown") || err.contains("definitely-unknown-flag"));

    // Conflicting --quiet + --verbose rejected declaratively by usage-rs
    let conflict = harness::argv(["check", "--quiet", "--verbose"]);
    assert!(
        UnsloppyCli::parse_from(&conflict.words()).is_err(),
        "expected --quiet + --verbose conflict error"
    );

    // Conflicting --json + --sarif rejected declaratively by usage-rs
    let fmt_conflict = harness::argv(["check", "--json", "--sarif"]);
    assert!(
        UnsloppyCli::parse_from(&fmt_conflict.words()).is_err(),
        "expected --json + --sarif conflict error"
    );

    // Bare --receipt uses default_missing without manual argv rewriting
    let bare = harness::argv(["gate", "--phase", "pre-commit", "--receipt"]);
    let parsed = UnsloppyCli::parse_from(&bare.words()).expect("parse CLI arguments");
    let receipt = if let Some(super::CliCommand::Gate(g)) = parsed.command {
        g.receipt
    } else {
        assert!(matches!(parsed.command, Some(super::CliCommand::Gate(_))));
        None
    };
    assert_eq!(receipt.as_deref(), Some(".unsloppy/receipt.json"));

    // Required arguments rejected when omitted
    let missing_reason = harness::argv(["waive", "RUST_PROD_UNWRAP"]);
    assert!(UnsloppyCli::parse_from(&missing_reason.words()).is_err());

    // ValueEnum alias accepted (`--lang ts`, `completions pwsh`)
    let ts_alias = harness::argv(["check", "--lang", "ts"]);
    assert!(UnsloppyCli::parse_from(&ts_alias.words()).is_ok());
    let pwsh_alias = harness::argv(["completions", "pwsh"]);
    assert!(UnsloppyCli::parse_from(&pwsh_alias.words()).is_ok());

    // Runtime help pages come dynamically from usage-rs (no manual HELP_* strings)
    let pages = super::all_help_pages();
    assert!(
        pages
            .iter()
            .any(|(topic, text)| topic == "root" && text.contains("check"))
    );
    assert!(
        pages
            .iter()
            .any(|(topic, text)| topic == "pre-commit" && text.contains("--changed"))
    );
    assert!(
        pages
            .iter()
            .any(|(topic, text)| topic == "gate" && text.contains("--receipt"))
    );
}

fn escape_mdx_cli_reference(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len() + 256);
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let mut in_code = false;
        for ch in line.chars() {
            match ch {
                '`' => {
                    in_code = !in_code;
                    out.push(ch);
                }
                '<' if !in_code => out.push_str("&lt;"),
                '>' if !in_code => out.push_str("&gt;"),
                '{' if !in_code => out.push_str("\\{"),
                '}' if !in_code => out.push_str("\\}"),
                _ => out.push(ch),
            }
        }
        out.push('\n');
    }
    out
}

#[test]
fn generated_artifacts_match_cli() {
    let kdl = UnsloppyCli::to_kdl();
    assert_or_update("completions/unsloppy.usage.kdl", &kdl);

    let spec: Spec = kdl.parse().expect("usage-lib parses emitted KDL spec");
    let man = ManpageRenderer::new(spec.clone())
        .with_section(1)
        .render()
        .expect("usage-lib renders man page");
    assert_or_update("man/man1/unsloppy.1", &man);

    let md = MarkdownRenderer::new(spec)
        .render_spec()
        .expect("usage-lib renders markdown reference");
    let cli_mdx = format!(
        "---\ntitle: \"CLI Reference\"\ndescription: \"Auto-generated command-by-command CLI reference for unsloppy from usage-rs.\"\n---\n\n<Badge color=\"orange\">v{}</Badge> <Badge color=\"blue\">usage-rs 7.7</Badge> <Badge color=\"gray\" stroke>Auto-Generated</Badge>\n\n<Note>\nGenerated directly from `completions/unsloppy.usage.kdl`. Run `UNSLOPPY_UPDATE_COMPLETIONS=1 cargo test -p unsloppy-cli --bin unsloppy generated_artifacts_match_cli` after changing CLI flags.\n</Note>\n\n{}",
        env!("CARGO_PKG_VERSION"),
        escape_mdx_cli_reference(&md)
    );
    assert_or_update("docs/cli-reference.mdx", &cli_mdx);

    let warp_fig =
        usage_ide_completions::render(UnsloppyCli::spec(), usage_ide_completions::IdeTarget::Warp);
    assert!(warp_fig.contains("const completionSpec: Fig.Spec"));
    assert!(warp_fig.contains("\"check\""));
    assert_or_update("completions/warp/unsloppy.ts", &warp_fig);

    let inshellisense = usage_ide_completions::render(
        UnsloppyCli::spec(),
        usage_ide_completions::IdeTarget::Inshellisense,
    );
    assert!(inshellisense.contains("/// <reference types=\"@withfig/autocomplete-types\" />"));
    let carapace = usage_ide_completions::render(
        UnsloppyCli::spec(),
        usage_ide_completions::IdeTarget::Carapace,
    );
    assert!(carapace.contains("name: \"unsloppy\"") || carapace.contains("name: unsloppy"));
    let nushell = usage_ide_completions::render(
        UnsloppyCli::spec(),
        usage_ide_completions::IdeTarget::Nushell,
    );
    assert!(nushell.contains("export extern"));
}

#[test]
fn mcp_bridge_completions_render_schema_and_sdk_modules() -> Result<(), Box<dyn std::error::Error>>
{
    use crate::args::{CompletionTarget, McpBridgeTarget, completion_script};

    let schema = completion_script(CompletionTarget::McpBridge(McpBridgeTarget::Schema))?;
    let parsed: serde_json::Value = serde_json::from_str(&schema)?;
    if parsed.as_array().is_none_or(Vec::is_empty) {
        return Err("expected non-empty MCP tool array".into());
    }
    if !schema.contains("unsloppy_") {
        return Err("expected bin-prefixed tool names".into());
    }

    let rmcp_src = completion_script(CompletionTarget::McpBridge(McpBridgeTarget::Rmcp))?;
    if !rmcp_src.contains("#[tool_router]") {
        return Err("expected #[tool_router] in rmcp codegen output".into());
    }

    let sdk_src = completion_script(CompletionTarget::McpBridge(McpBridgeTarget::RustSdk))?;
    if !sdk_src.contains("tool_box!") {
        return Err("expected tool_box! in rust-mcp-sdk codegen output".into());
    }
    Ok(())
}

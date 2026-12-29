//! Standalone multi-agent remediation prompt renderer for `unsloppy plan --script prompt`.

use std::fmt::Write as _;

use serde_json::Value;

use super::types::ScriptGroup;

/// Renders a wave-ordered, shard-partitioned Markdown brief for single or parallel coding agents.
#[must_use]
pub(super) fn render_prompt(
    groups: &[ScriptGroup],
    concurrency: &Value,
    max_file_lines: usize,
    verify_cmd: &str,
) -> String {
    if groups.is_empty() {
        return "No matching `unsloppy` findings in scope.\n".to_string();
    }
    let mut out = String::new();
    let _ = writeln!(out, "# Unsloppy Batch Remediation Brief\n");
    let _ = writeln!(
        out,
        "Resolve the findings below in **bottom-up** line order (`L<n>`) per file so earlier edits never shift later line numbers. Keep every production file <= **{max_file_lines} lines**; never weaken assertions or add bare `#[allow(...)]`.\n\n**Preferred edit toolkits**: use `tokensave` structural edits (`multi_str_replace` / `ast_grep_rewrite` / `replace_symbol`) first; for Python codemods use `ast-grep-py`, `tree-sitter-rust`, `libcst`, `tomlkit`, `ruamel.yaml`, `boltons.fileutils.atomic_save`, `filelock`, `typer`, and `unidiff`; for JS/TS scripts use `bun` with `@ast-grep/napi`, `magic-string`, `write-file-atomic`, `proper-lockfile`, `yaml`, `jsonc-parser`, `citty`, and `zod`; for short shell glue prefer `rg`, `fd`, `ast-grep`, `sd`, `jq`, `yq`, `sponge`, `lockf`, and `shuck`.\n"
    );

    let wave_a: Vec<&ScriptGroup> = groups.iter().filter(|g| g.wave == "A").collect();
    let wave_b: Vec<&ScriptGroup> = groups.iter().filter(|g| g.wave == "B").collect();

    if !wave_a.is_empty() {
        out.push_str("## Wave A: Blockers (P0/P1)\n\n");
        append_prompt_groups(&mut out, &wave_a);
    }
    if !wave_b.is_empty() {
        out.push_str("## Wave B: Cleanup & Maintainability (P2/P3)\n\n");
        append_prompt_groups(&mut out, &wave_b);
    }

    append_shard_schedule(&mut out, concurrency);

    if let Some(hazards) = concurrency.get("hazards").and_then(Value::as_array)
        && !hazards.is_empty()
    {
        out.push_str("## Concurrency & Serial-Barrier Notes\n\n");
        for h in hazards.iter().take(10) {
            let file = h.get("file").and_then(Value::as_str).unwrap_or("?");
            let kind = h.get("kind").and_then(Value::as_str).unwrap_or("hazard");
            let reason = h.get("reason").and_then(Value::as_str).unwrap_or("");
            let _ = writeln!(out, "- `{file}` (`{kind}`): {reason}");
        }
        out.push('\n');
    }

    out.push_str("## Verification\n\n```sh\n");
    for g in groups.iter().take(6) {
        let _ = writeln!(out, "{}", g.rule_verify_cmd);
    }
    let _ = writeln!(out, "{verify_cmd}\n```");
    out
}

fn append_prompt_groups(out: &mut String, groups: &[&ScriptGroup]) {
    for g in groups {
        let mode = if g.parallel_safety.is_parallel_safe() {
            "parallel-safe"
        } else {
            "serial-barrier"
        };
        let _ = writeln!(
            out,
            "- **{}** (`{}` · `{}` · `{}` · `{}` · {} hits): {}",
            g.rule_id, g.priority, g.action, g.patch_kind, mode, g.count, g.fix
        );
        for t in &g.targets {
            let lines: Vec<String> = t.lines_desc.iter().map(|n| format!("L{n}")).collect();
            let _ = writeln!(
                out,
                "  - `[{}]` `{}` ({})",
                t.shard_id,
                t.file,
                lines.join(", ")
            );
        }
    }
    out.push('\n');
}

fn append_shard_schedule(out: &mut String, concurrency: &Value) {
    let Some(waves) = concurrency.get("waves").and_then(Value::as_array) else {
        return;
    };
    let mut emitted_header = false;
    for wave in waves {
        let mode = wave.get("mode").and_then(Value::as_str).unwrap_or("");
        let Some(shards) = wave.get("shards").and_then(Value::as_array) else {
            continue;
        };
        if shards.is_empty() {
            continue;
        }
        if !emitted_header {
            out.push_str("## Disjoint Worker Shards\n\n");
            emitted_header = true;
        }
        for shard in shards {
            let id = shard
                .get("shard_id")
                .and_then(Value::as_str)
                .unwrap_or("shard");
            let scope = shard.get("scope").and_then(Value::as_str).unwrap_or(".");
            let flag = shard
                .get("script_flag")
                .and_then(Value::as_str)
                .unwrap_or("--serial-only");
            let files: Vec<&str> = shard
                .get("owned_files")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "- `{id}` (`{mode}` · scope=`{scope}` · `{flag}`): {}",
                files
                    .iter()
                    .map(|f| format!("`{f}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    }
    if emitted_header {
        out.push('\n');
    }
}

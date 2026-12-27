//! Python 3 AST-first (`tree-sitter-rust` + `ast-grep-py`, `stdlib` fallback) batch-fix renderer.

use super::types::{ScriptGroup, groups_to_json};

const PYTHON_TEMPLATE: &str = include_str!("batch_fix_template.py");

/// Renders a runnable Python 3 batch-fix script with `--dry-run`, `--apply`, `--shard N/M`,
/// `--engine <auto|ast|text>`, `--json`, AST/CST Rust recipes (`tree-sitter-rust` + `ast-grep-py`
/// with graceful stdlib line-recipe fallback), syntax-regression re-parse gating, `filelock`-guarded
/// atomic `os.replace` writes, `pathspec` `.gitignore` filtering, `unidiff` diff counts,
/// `tomlkit` manifest helpers, TTY-only `rich` diff highlighting, and per-rule verification.
#[must_use]
pub(super) fn render_python(
    groups: &[ScriptGroup],
    total_parallel_shards: usize,
    verify_cmd: &str,
) -> String {
    if groups.is_empty() {
        return "#!/usr/bin/env python3\n\"\"\"No matching unsloppy findings in scope.\"\"\"\nprint(\"No matching findings to remediate.\")\n".to_string();
    }
    let plan_raw =
        serde_json::to_string_pretty(&groups_to_json(groups)).unwrap_or_else(|_| "[]".to_string());
    let plan_literal = serde_json::to_string(&plan_raw).unwrap_or_else(|_| "\"[]\"".to_string());
    let verify_literal = serde_json::to_string(verify_cmd).unwrap_or_else(|_| {
        "\"unsloppy check --changed --strict --format agent --verbose\"".to_string()
    });
    let shard_count = total_parallel_shards.to_string();
    let shard_hint = total_parallel_shards.max(1).to_string();

    let tokens = [
        ("\"@@PLAN_JSON@@\"", plan_literal.as_str()),
        ("int(\"@@TOTAL_SHARDS@@\")", shard_count.as_str()),
        ("@@SHARD_HINT@@", shard_hint.as_str()),
        ("\"@@VERIFY_CMD@@\"", verify_literal.as_str()),
    ];
    substitute_once(PYTHON_TEMPLATE, &tokens)
}

/// Single-pass marker replacement so values embedded in one token cannot trigger another.
fn substitute_once(template: &str, tokens: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len() + 256);
    let mut rest = template;
    while !rest.is_empty() {
        let next = tokens
            .iter()
            .filter_map(|(needle, value)| rest.find(needle).map(|pos| (pos, *needle, *value)))
            .min_by_key(|(pos, _, _)| *pos);
        match next {
            Some((pos, needle, value)) => {
                out.push_str(&rest[..pos]);
                out.push_str(value);
                rest = &rest[pos + needle.len()..];
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

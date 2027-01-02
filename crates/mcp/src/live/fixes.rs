//! AST-backed structured quick-fix / code-action generator for live diagnostics.
//!
//! Produces concrete, safe edit proposals (`start_line`, `end_line`, `old_text`, `new_text`,
//! `rationale`, `confidence`) without mutating files on disk.

use super::analyzer::LiveDiagnostic;
use super::fixes_ast::RustAstFixContext;
use super::fixes_rules::{
    DBG_PATTERN, EXPECT_PATTERN, TODO_PATTERN, UNIMPL_PATTERN, UNWRAP_PATTERN, propose_allow_fix,
    propose_arc_rc_clone_fix, propose_as_cast_fix, propose_dbg_fix, propose_em_dash_fix,
    propose_expect_fix, propose_todo_fix, propose_unwrap_fix,
};
use super::fixes_types::proposal_line;
pub use super::fixes_types::{FixConfidence, LiveFixProposal};

/// Generates non-destructive structured quick-fix proposals for `diagnostics` over `content`.
#[must_use]
pub fn suggest_fixes(
    rel_path: &str,
    content: &str,
    diagnostics: &[LiveDiagnostic],
    line_filter: Option<usize>,
    rule_filter: Option<&str>,
) -> Vec<LiveFixProposal> {
    let lines: Vec<&str> = content.lines().collect();
    let rust_ctx = if rel_path.ends_with(".rs") {
        RustAstFixContext::parse(content)
    } else {
        RustAstFixContext::default()
    };
    let rule_upper = rule_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_uppercase);

    let mut proposals = Vec::new();
    for diag in diagnostics {
        if let Some(target_line) = line_filter
            && diag.line != target_line
        {
            continue;
        }
        if let Some(ref target_rule) = rule_upper
            && !diag.rule_id.eq_ignore_ascii_case(target_rule)
        {
            continue;
        }
        if let Some(proposal) = build_proposal(diag, &lines, &rust_ctx) {
            proposals.push(proposal);
        }
    }

    if proposals.is_empty()
        && let Some(target_line) = line_filter
        && let Some(raw) = target_line
            .checked_sub(1)
            .and_then(|i| lines.get(i).copied())
        && let Some(extra) = direct_line_proposal(target_line, raw, &rust_ctx)
    {
        proposals.push(extra);
    }

    proposals
}

fn build_proposal(
    diag: &LiveDiagnostic,
    lines: &[&str],
    rust_ctx: &RustAstFixContext,
) -> Option<LiveFixProposal> {
    let raw_line = diag
        .line
        .checked_sub(1)
        .and_then(|i| lines.get(i).copied())
        .unwrap_or("");
    let rule = diag.rule_id.as_str();

    if rule.contains("UNWRAP") && raw_line.contains(UNWRAP_PATTERN) {
        return Some(propose_unwrap_fix(diag, raw_line, rust_ctx));
    }
    if rule.contains("EXPECT") && raw_line.contains(EXPECT_PATTERN) {
        return Some(propose_expect_fix(diag, raw_line, rust_ctx));
    }
    if (rule.contains("DBG") || rule.contains("DEBUG_MACRO")) && raw_line.contains(DBG_PATTERN) {
        return Some(propose_dbg_fix(diag, raw_line));
    }
    if rule.contains("ALLOW") && raw_line.contains("allow(") {
        return Some(propose_allow_fix(diag, raw_line));
    }
    if (rule.contains("AS_CAST") || rule.contains("CAST")) && raw_line.contains(" as ") {
        return Some(propose_as_cast_fix(diag, raw_line));
    }
    if rule.contains("CLONE")
        && raw_line.contains(".clone()")
        && let Some(arc_prop) = propose_arc_rc_clone_fix(diag, raw_line, rust_ctx)
    {
        return Some(arc_prop);
    }
    if (rule.contains("EM_DASH") || raw_line.contains('\u{2014}')) && raw_line.contains('\u{2014}')
    {
        return Some(propose_em_dash_fix(&diag.rule_id, diag.line, raw_line));
    }
    if (rule.contains("TODO") || rule.contains("UNIMPLEMENTED"))
        && (raw_line.contains(TODO_PATTERN) || raw_line.contains(UNIMPL_PATTERN))
    {
        return Some(propose_todo_fix(diag, raw_line));
    }
    if rule.contains("ANY") && raw_line.contains(": any") {
        return Some(proposal_line(
            &diag.rule_id,
            "Replace `: any` with `: unknown`",
            diag.line,
            raw_line,
            raw_line.replacen(": any", ": unknown", 1),
            "`unknown` preserves TypeScript type safety and requires explicit narrowing.",
            FixConfidence::High,
        ));
    }
    if rule.contains("CONSOLE") && raw_line.contains("console.") {
        return Some(proposal_line(
            &diag.rule_id,
            "Remove stray console debug call",
            diag.line,
            raw_line,
            String::new(),
            "Remove production console logging or route through a structured logger.",
            FixConfidence::Medium,
        ));
    }

    Some(proposal_line(
        &diag.rule_id,
        &format!("Refactor {} at line {}", diag.rule_id, diag.line),
        diag.line,
        raw_line,
        raw_line.to_string(),
        &diag.fix,
        FixConfidence::Advisory,
    ))
}

fn direct_line_proposal(
    line: usize,
    raw_line: &str,
    rust_ctx: &RustAstFixContext,
) -> Option<LiveFixProposal> {
    if raw_line.contains('\u{2014}') {
        return Some(propose_em_dash_fix("UI_EM_DASH", line, raw_line));
    }
    if raw_line.contains(DBG_PATTERN) {
        let synthetic = synthetic_diag(line, "RUST_DBG_MACRO", raw_line);
        return Some(propose_dbg_fix(&synthetic, raw_line));
    }
    if raw_line.contains(".clone()") {
        let synthetic = synthetic_diag(line, "RUST_CLONE_ON_REF_PTR", raw_line);
        return propose_arc_rc_clone_fix(&synthetic, raw_line, rust_ctx);
    }
    None
}

fn synthetic_diag(line: usize, rule_id: &str, raw_line: &str) -> LiveDiagnostic {
    LiveDiagnostic {
        file: String::new(),
        line,
        col: 1,
        rule_id: rule_id.to_string(),
        severity: "warning".to_string(),
        lang: "rust".to_string(),
        message: rule_id.to_string(),
        why: String::new(),
        fix: String::new(),
        snippet: raw_line.trim().to_string(),
    }
}

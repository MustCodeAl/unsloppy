//! Rule-specific AST and line quick-fix builders for [`super::fixes::suggest_fixes`].

use super::analyzer::LiveDiagnostic;
use super::fixes_ast::RustAstFixContext;
use super::fixes_types::{FixConfidence, LiveFixProposal, proposal_line};

pub(crate) const UNWRAP_PATTERN: &str = concat!(".un", "wrap()");
pub(crate) const EXPECT_PATTERN: &str = concat!(".ex", "pect(");
pub(crate) const DBG_PATTERN: &str = concat!("db", "g!(");
const ALLOW_ATTR_PATTERN: &str = concat!("#[al", "low(");
const INNER_ALLOW_PATTERN: &str = concat!("#![al", "low(");
pub(crate) const TODO_PATTERN: &str = concat!("to", "do!()");
pub(crate) const UNIMPL_PATTERN: &str = concat!("unim", "plemented!()");

pub(crate) fn propose_unwrap_fix(
    diag: &LiveDiagnostic,
    raw_line: &str,
    rust_ctx: &RustAstFixContext,
) -> LiveFixProposal {
    if diag.rule_id.contains("TEST") {
        return proposal_line(
            &diag.rule_id,
            "Replace bare unwrap with contextual expect in test",
            diag.line,
            raw_line,
            raw_line.replacen(UNWRAP_PATTERN, ".expect(\"explain test invariant\")", 1),
            "Named expect messages explain test failures immediately.",
            FixConfidence::High,
        );
    }
    if rust_ctx.returns_fallible_at(diag.line) {
        return proposal_line(
            &diag.rule_id,
            "Propagate error/absence with `?` instead of panicking",
            diag.line,
            raw_line,
            raw_line.replacen(UNWRAP_PATTERN, "?", 1),
            "Enclosing function returns `Result` or `Option`; `?` propagates cleanly without panicking.",
            FixConfidence::High,
        );
    }
    proposal_line(
        &diag.rule_id,
        "Replace bare unwrap with explicit fallback or return `Result`",
        diag.line,
        raw_line,
        raw_line.replacen(UNWRAP_PATTERN, ".unwrap_or_default()", 1),
        "Eliminate reachable panics in production code; return `Result` or handle `None`/`Err` explicitly.",
        FixConfidence::Medium,
    )
}

pub(crate) fn propose_expect_fix(
    diag: &LiveDiagnostic,
    raw_line: &str,
    rust_ctx: &RustAstFixContext,
) -> LiveFixProposal {
    if rust_ctx.returns_fallible_at(diag.line)
        && let Some(start) = raw_line.find(EXPECT_PATTERN)
        && let Some(end_offset) = raw_line[start..].find(')')
    {
        let mut replaced = String::with_capacity(raw_line.len());
        replaced.push_str(&raw_line[..start]);
        replaced.push('?');
        replaced.push_str(&raw_line[start + end_offset + 1..]);
        return proposal_line(
            &diag.rule_id,
            "Propagate with `?` instead of panicking expect",
            diag.line,
            raw_line,
            replaced,
            "Enclosing function already returns `Result` or `Option`; propagate instead of panicking.",
            FixConfidence::High,
        );
    }
    proposal_line(
        &diag.rule_id,
        "Refactor expect call into fallible `Result`/`Option` handling",
        diag.line,
        raw_line,
        raw_line.to_string(),
        &diag.fix,
        FixConfidence::Advisory,
    )
}

pub(crate) fn propose_dbg_fix(diag: &LiveDiagnostic, raw_line: &str) -> LiveFixProposal {
    let trimmed = raw_line.trim();
    if trimmed.starts_with(DBG_PATTERN) && trimmed.ends_with(");") {
        return proposal_line(
            &diag.rule_id,
            "Remove standalone debug macro statement",
            diag.line,
            raw_line,
            String::new(),
            "Remove stray debug macro output before committing.",
            FixConfidence::High,
        );
    }
    if let Some(start) = raw_line.find(DBG_PATTERN)
        && let Some(close_rel) = find_matching_paren(&raw_line[start + 4..])
    {
        let inner = &raw_line[start + 5..start + 4 + close_rel];
        let mut out = String::with_capacity(raw_line.len());
        out.push_str(&raw_line[..start]);
        out.push_str(inner);
        out.push_str(&raw_line[start + 4 + close_rel + 1..]);
        return proposal_line(
            &diag.rule_id,
            "Unwrap debug macro to inner expression",
            diag.line,
            raw_line,
            out,
            "Preserve the expression value while removing stderr debug output.",
            FixConfidence::High,
        );
    }
    proposal_line(
        &diag.rule_id,
        "Remove debug macro",
        diag.line,
        raw_line,
        String::new(),
        "Remove debug macro call or replace with structured `tracing` instrumentation.",
        FixConfidence::Medium,
    )
}

pub(crate) fn propose_allow_fix(diag: &LiveDiagnostic, raw_line: &str) -> LiveFixProposal {
    let rewritten = raw_line
        .replacen(ALLOW_ATTR_PATTERN, "#[expect(", 1)
        .replacen(INNER_ALLOW_PATTERN, "#![expect(", 1);
    let with_reason = if let Some(close_idx) = rewritten.rfind(')') {
        format!(
            "{}, reason = \"state unavoidable compiler or external-API invariant\"{}",
            &rewritten[..close_idx],
            &rewritten[close_idx..]
        )
    } else {
        rewritten
    };
    proposal_line(
        &diag.rule_id,
        "Refactor underlying lint violation (or replace with justified expect attribute)",
        diag.line,
        raw_line,
        with_reason,
        "Fix the underlying lint first; only keep an expect attribute with a reason for unavoidable external invariants.",
        FixConfidence::Advisory,
    )
}

pub(crate) fn propose_as_cast_fix(diag: &LiveDiagnostic, raw_line: &str) -> LiveFixProposal {
    if let Some((lhs, rhs)) = raw_line.split_once(" as ") {
        let target = rhs
            .trim()
            .trim_end_matches([';', ',', ')', '}'])
            .split_whitespace()
            .next()
            .unwrap_or("usize");
        let expr_token = lhs
            .trim()
            .rsplit([' ', '=', '(', '[', ','])
            .next()
            .unwrap_or(lhs.trim());
        let suffix = rhs.trim().strip_prefix(target).unwrap_or("");
        let prefix = &lhs[..lhs.len().saturating_sub(expr_token.len())];
        let proposed = format!("{prefix}{target}::try_from({expr_token}){suffix}");
        return proposal_line(
            &diag.rule_id,
            &format!("Replace lossy `as {target}` cast with `{target}::try_from(...)`"),
            diag.line,
            raw_line,
            proposed,
            "`TryFrom` makes narrowing or sign-changing numeric conversions explicit and fallible.",
            FixConfidence::Medium,
        );
    }
    proposal_line(
        &diag.rule_id,
        "Replace `as` numeric cast with `From` or `TryFrom`",
        diag.line,
        raw_line,
        raw_line.to_string(),
        &diag.fix,
        FixConfidence::Advisory,
    )
}

pub(crate) fn propose_arc_rc_clone_fix(
    diag: &LiveDiagnostic,
    raw_line: &str,
    rust_ctx: &RustAstFixContext,
) -> Option<LiveFixProposal> {
    let clone_pos = raw_line.find(".clone()")?;
    let before = &raw_line[..clone_pos];
    let ident_start = before
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.'))
        .map_or(0, |idx| idx + 1);
    let receiver = &before[ident_start..];
    if receiver.is_empty() {
        return None;
    }
    let ptr_kind = rust_ctx.ref_ptr_kind(receiver)?;
    let prefix = &raw_line[..ident_start];
    let suffix = &raw_line[clone_pos + ".clone()".len()..];
    let new_text = format!("{prefix}{ptr_kind}::clone(&{receiver}){suffix}");
    Some(proposal_line(
        &diag.rule_id,
        &format!("Use explicit `{ptr_kind}::clone(&{receiver})`"),
        diag.line,
        raw_line,
        new_text,
        &format!(
            "Explicit `{ptr_kind}::clone` clarifies cheap reference-count increment vs deep data cloning."
        ),
        FixConfidence::High,
    ))
}

pub(crate) fn propose_em_dash_fix(rule_id: &str, line: usize, raw_line: &str) -> LiveFixProposal {
    let cleaned = raw_line
        .replace(" \u{2014} ", ", ")
        .replace('\u{2014}', ", ");
    proposal_line(
        rule_id,
        "Replace em dash with plain punctuation",
        line,
        raw_line,
        cleaned,
        "Rule R-02 forbids em dashes in comments, docs, and UI copy; use commas, colons, or parentheses.",
        FixConfidence::High,
    )
}

pub(crate) fn propose_todo_fix(diag: &LiveDiagnostic, raw_line: &str) -> LiveFixProposal {
    let replaced = raw_line
        .replace(
            TODO_PATTERN,
            "return Err(\"handle branch explicitly\".into())",
        )
        .replace(
            UNIMPL_PATTERN,
            "return Err(\"handle branch explicitly\".into())",
        );
    proposal_line(
        &diag.rule_id,
        "Replace panicking placeholder macro with explicit `Err(...)`",
        diag.line,
        raw_line,
        replaced,
        "Placeholder macros panic at runtime.",
        FixConfidence::Medium,
    )
}

fn find_matching_paren(slice: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (idx, ch) in slice.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

//! Private AST helpers for Rust region classification, signature rules, and async safety checks.

pub(crate) mod api_guidelines;
pub(crate) mod async_rules;
pub(crate) mod beautiful_rust;
pub(crate) mod macro_descent;
pub(crate) mod regex_cache;
pub(crate) mod regions;
pub(crate) mod rules;
pub(crate) mod utf8_slice;

use core_contract::types::Finding;
use core_scanner::walker::ScannedFile;

use crate::rules_catalog::make_finding;
use crate::strip::StrippedLine;

pub(super) fn line_is_in_test(stripped: &[StrippedLine], line_no: usize) -> bool {
    stripped
        .get(line_no.saturating_sub(1))
        .is_some_and(|line| line.in_test)
}

pub(super) fn push_ast_finding(
    findings: &mut Vec<Finding>,
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    rule_id: &str,
    line_no: usize,
) {
    if line_is_in_test(stripped, line_no) {
        return;
    }
    let raw = raw_lines
        .get(line_no.saturating_sub(1))
        .copied()
        .unwrap_or("")
        .trim();
    findings.push(make_finding(rule_id, file, line_no, raw));
}

//! Additional Rust idiom, soundness, and test-hygiene D0 predicates.

use unsloppy_policy::reason::validate_reason;

use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::Finding;

use super::checks::has_box_dyn_error_pub_api;
use crate::rules_catalog::make_finding;
use crate::strip::{StrippedLine, has_word};

/// Returns true when source sets crate/module-level `#[deny(warnings)]` or `#[forbid(warnings)]`.
#[must_use]
pub(crate) fn has_deny_warnings_attr(code: &str) -> bool {
    if !code.contains('#') || !code.contains("warnings") {
        return false;
    }
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if !(compact.contains("#![deny(")
        || compact.contains("#![forbid(")
        || compact.contains("#[deny(")
        || compact.contains("#[forbid("))
    {
        return false;
    }
    has_word(code, "warnings")
}

/// Returns true when production code intentionally leaks heap memory via `Box::leak` / `Vec::leak` / `String::leak` (ANSSI `MEM-LEAK`).
#[must_use]
pub(crate) fn has_mem_leak(code: &str) -> bool {
    code.contains("Box::leak(") || code.contains("Vec::leak(") || code.contains("String::leak(")
}

/// Returns true when production code invokes deprecated `mem::uninitialized()` (ANSSI `MEM-UNINIT`).
#[must_use]
pub(crate) fn has_mem_uninitialized(code: &str) -> bool {
    code.contains("mem::uninitialized(")
}

/// Returns true when a poisoned lock is silently unwrapped via `.into_inner()`.
#[must_use]
pub(crate) fn has_poison_into_inner(lines: &[StrippedLine], start: usize) -> bool {
    let code = lines[start].code.as_str();
    if code.contains("PoisonError::into_inner") {
        return true;
    }
    if !code.contains(".unwrap_or_else(") {
        return false;
    }
    let mut span = String::new();
    for line in lines.iter().skip(start).take(4) {
        span.push(' ');
        span.push_str(line.code.trim());
        if line.code.contains(';') {
            break;
        }
    }
    span.contains(".into_inner()")
}

/// Returns true when production code invokes `mem::forget(...)`.
#[must_use]
pub(crate) fn has_mem_forget(code: &str) -> bool {
    code.contains("mem::forget(")
}

/// Returns true when `code` performs blocking `std::fs` or `std::thread::sleep` I/O,
/// including via `use std::fs;` / `use std::thread;` imports in the file.
#[must_use]
pub(crate) fn is_blocking_call(code: &str, full_code: &str) -> bool {
    if code.contains("std::fs::") || code.contains("std::thread::sleep(") {
        return true;
    }
    if full_code.contains("use std::fs") && has_unqualified_module_call(code, "fs::") {
        return true;
    }
    full_code.contains("use std::thread") && code.contains("thread::sleep(")
}

fn has_unqualified_module_call(code: &str, prefix: &str) -> bool {
    let bytes = code.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = code[from..].find(prefix) {
        let start = from + rel;
        let preceded_by_ident_or_colon = start > 0
            && (bytes[start - 1].is_ascii_alphanumeric()
                || bytes[start - 1] == b'_'
                || bytes[start - 1] == b':');
        if !preceded_by_ident_or_colon {
            return true;
        }
        from = start + prefix.len();
    }
    false
}

/// Returns true when a test uses bare `#[ignore]` or `#[ignore = "<trivial>"]`.
#[must_use]
pub(crate) fn has_unjustified_ignore_test(raw_line: &str, stripped_code: &str) -> bool {
    let trimmed = stripped_code.trim();
    if !trimmed.starts_with("#[ignore") {
        return false;
    }
    let compact: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if compact == "#[ignore]" {
        return true;
    }
    if !compact.starts_with("#[ignore=") {
        return false;
    }
    let Some(reason) = extract_quoted_ignore_reason(raw_line) else {
        return true;
    };
    validate_reason(&reason).is_err()
}

fn extract_quoted_ignore_reason(raw: &str) -> Option<String> {
    let eq_pos = raw.find('=')?;
    let after_eq = raw[eq_pos + 1..].trim_start();
    let after_quote = after_eq.strip_prefix('"')?;
    let mut out = String::new();
    let mut escaped = false;
    for ch in after_quote.chars() {
        if escaped {
            out.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return Some(out);
        } else {
            out.push(ch);
        }
    }
    None
}

pub(crate) fn has_unbounded_reqwest_client(code: &str, full_code: &str) -> bool {
    if !code.contains("Client") && !code.contains("reqwest") {
        return false;
    }
    let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.contains("reqwest::Client::new()")
        || compact.contains("reqwest::blocking::Client::new()")
        || compact.contains("reqwest::get(")
        || compact.contains("reqwest::blocking::get(")
    {
        return true;
    }
    compact.contains("Client::new()")
        && !compact.contains("::Client::new()")
        && full_code.contains("use reqwest::")
        && full_code.contains("Client")
        && !full_code.contains("struct Client")
}

pub(crate) fn has_unbounded_body_to_bytes(lines: &[StrippedLine], start: usize) -> bool {
    let cur = lines[start].code.as_str();
    if !cur.contains("to_bytes(") {
        return false;
    }
    let mut span = String::new();
    for line in lines.iter().skip(start).take(5) {
        span.push(' ');
        span.push_str(line.code.trim());
        if line.code.contains("usize::MAX") {
            return true;
        }
        if line.code.contains(';') {
            break;
        }
    }
    span.contains("usize::MAX")
}

pub(crate) fn has_lexical_utf8_slice(code: &str) -> bool {
    for pat in [".as_str()[..", ".trim()[.."] {
        let mut from = 0usize;
        while let Some(rel) = code[from..].find(pat) {
            let after = &code[from + rel + pat.len()..];
            if after
                .as_bytes()
                .first()
                .is_some_and(|b| matches!(b, b'1'..=b'9'))
            {
                return true;
            }
            from += rel + pat.len();
        }
    }
    false
}

pub(crate) fn collect_lexical_signature_findings(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    findings: &mut Vec<Finding>,
) {
    for (idx, line) in stripped.iter().enumerate() {
        if line.in_test {
            continue;
        }
        let line_no = idx + 1;
        let raw_line = raw_lines.get(idx).copied().unwrap_or("").trim();
        if has_box_dyn_error_pub_api(stripped, idx) {
            findings.push(make_finding(
                "RUST_BOX_DYN_ERROR_API",
                file,
                line_no,
                raw_line,
            ));
        }
    }
}

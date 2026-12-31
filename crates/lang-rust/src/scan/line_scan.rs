//! Per-line and file-level Rust D0 source rule checks invoked from [`super::source`].

use std::collections::BTreeSet;
use std::sync::OnceLock;

use bumpalo::Bump;
use bumpalo::collections::String as BumpString;
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::{FileScope, Finding};

use super::checks::{
    FileScanHints, has_piped_drain, has_sql_begin_deferred, has_std_mutex_across_await,
    is_silent_error_drop, is_unbounded_channel,
};
use super::idioms::{
    has_deny_warnings_attr, has_lexical_utf8_slice, has_mem_forget, has_mem_leak,
    has_mem_uninitialized, has_poison_into_inner, has_unbounded_body_to_bytes,
    has_unbounded_reqwest_client, is_blocking_call,
};
use super::test_mods::{
    ExpectAttrTarget, classify_panic_call, has_justified_expect_attr, is_lazy_static_init_line,
    missing_mod_target,
};
use crate::rules_catalog::make_finding;
use crate::strip::{StrippedLine, has_macro_call, has_method_call};

const CLONE_DENSITY_THRESHOLD: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ParseMode {
    Ast,
    Lexical,
}

pub(super) struct FileScanMeta<'a, 'bump> {
    pub(super) file: &'a ScannedFile,
    pub(super) path_index: &'a BTreeSet<&'a str>,
    pub(super) parse_mode: ParseMode,
    pub(super) hints: FileScanHints,
    pub(super) stripped: &'a [StrippedLine],
    pub(super) bump: &'bump Bump,
    pub(super) full_code_cell: OnceLock<&'bump str>,
}

impl<'bump> FileScanMeta<'_, 'bump> {
    pub(super) fn full_code(&self) -> &'bump str {
        self.full_code_cell.get_or_init(|| {
            let total_bytes: usize = self
                .stripped
                .iter()
                .filter(|l| !l.in_test)
                .map(|l| l.code.len().saturating_add(1))
                .sum();
            let mut out = BumpString::with_capacity_in(total_bytes, self.bump);
            for l in self.stripped {
                if !l.in_test {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&l.code);
                }
            }
            out.into_bump_str()
        })
    }
}

#[derive(Default)]
pub(super) struct FileScanAccum {
    pub(super) clone_count: usize,
    pub(super) prod_lines: usize,
    pub(super) piped_line: Option<(usize, String)>,
    pub(super) deflate_line: Option<(usize, String)>,
}

pub(super) fn scan_idiom_and_panic_line(
    meta: &FileScanMeta<'_, '_>,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    idx: usize,
    raw_line: &str,
    findings: &mut Vec<Finding>,
) {
    let file = meta.file;
    let hints = meta.hints;
    let is_prod = file.scope == FileScope::Production;
    let line = &stripped[idx];
    let code = line.code.as_str();
    let line_no = idx + 1;

    if hints.has(FileScanHints::WARNINGS_ATTR) && has_deny_warnings_attr(code) {
        findings.push(make_finding(
            "RUST_DENY_WARNINGS_IN_SRC",
            file,
            line_no,
            raw_line,
        ));
    }
    if hints.has(FileScanHints::INTO_INNER)
        && has_poison_into_inner(stripped, idx)
        && !has_justified_expect_attr(
            raw_lines,
            stripped,
            idx,
            ExpectAttrTarget::DisallowedMethods,
        )
    {
        findings.push(make_finding(
            "RUST_POISON_INTO_INNER",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_prod && hints.has(FileScanHints::MEM_CALL) {
        if has_mem_forget(code) {
            findings.push(make_finding("RUST_MEM_FORGET", file, line_no, raw_line));
        }
        if has_mem_leak(code) {
            findings.push(make_finding("RUST_MEM_LEAK", file, line_no, raw_line));
        }
        if has_mem_uninitialized(code) {
            findings.push(make_finding("RUST_UNINIT_MEMORY", file, line_no, raw_line));
        }
    }
    if is_prod
        && hints.has(FileScanHints::UNWRAP_OR_EXPECT)
        && let Some(kind) = classify_panic_call(code)
    {
        if line.in_drop_impl {
            findings.push(make_finding("RUST_DROP_PANIC", file, line_no, raw_line));
        } else if !is_lazy_static_init_line(stripped, idx)
            && !has_justified_expect_attr(raw_lines, stripped, idx, kind)
        {
            findings.push(make_finding("RUST_PROD_UNWRAP", file, line_no, raw_line));
        }
    }
    if is_prod
        && hints.has(FileScanHints::PANIC_MACRO)
        && (has_macro_call(code, "panic")
            || has_macro_call(code, "unimplemented")
            || has_macro_call(code, "unreachable"))
    {
        let rule_id = if line.in_drop_impl {
            "RUST_DROP_PANIC"
        } else {
            "RUST_PROD_PANIC"
        };
        findings.push(make_finding(rule_id, file, line_no, raw_line));
    }
    if meta.parse_mode == ParseMode::Lexical
        && line.in_async_fn
        && has_std_mutex_across_await(stripped, idx, meta.full_code())
    {
        findings.push(make_finding(
            "RUST_MUTEX_ACROSS_AWAIT",
            file,
            line_no,
            raw_line,
        ));
    }
    if meta.parse_mode == ParseMode::Lexical
        && line.in_async_fn
        && is_blocking_call(code, meta.full_code())
    {
        findings.push(make_finding(
            "RUST_BLOCKING_IN_ASYNC",
            file,
            line_no,
            raw_line,
        ));
    }
    if hints.has(FileScanHints::LET_UNDERSCORE) && is_silent_error_drop(stripped, idx) {
        findings.push(make_finding(
            "RUST_SILENT_ERROR_DROP",
            file,
            line_no,
            raw_line,
        ));
    }
}

pub(super) fn scan_resource_and_module_line(
    meta: &FileScanMeta<'_, '_>,
    stripped: &[StrippedLine],
    idx: usize,
    raw_line: &str,
    accum: &mut FileScanAccum,
    findings: &mut Vec<Finding>,
) {
    let file = meta.file;
    let hints = meta.hints;
    let is_prod = file.scope == FileScope::Production;
    let code = stripped[idx].code.as_str();
    let trimmed = code.trim();
    let line_no = idx + 1;

    if hints.has(FileScanHints::MEM_CALL) && code.contains("mem::transmute") {
        findings.push(make_finding("RUST_TRANSMUTE", file, line_no, raw_line));
    }
    if hints.has(FileScanHints::CHANNEL) && is_unbounded_channel(code) {
        findings.push(make_finding(
            "RUST_UNBOUNDED_CHANNEL",
            file,
            line_no,
            raw_line,
        ));
    }
    if hints.has(FileScanHints::PIPED_STDIO)
        && accum.piped_line.is_none()
        && code.contains("Stdio::piped(")
        && !code.contains(".stdin(")
    {
        accum.piped_line = Some((line_no, raw_line.to_string()));
    }
    if hints.has(FileScanHints::DEFLATE)
        && accum.deflate_line.is_none()
        && code.contains("DeflateDecoder::new")
    {
        accum.deflate_line = Some((line_no, raw_line.to_string()));
    }
    if (hints.has(FileScanHints::RUSQLITE_TX)
        && has_method_call(code, "transaction")
        && !code.contains(".await")
        && meta.full_code().contains("rusqlite"))
        || (hints.has(FileScanHints::SQL_DEFERRED) && has_sql_begin_deferred(raw_line))
    {
        findings.push(make_finding(
            "RUST_SQLITE_DEFERRED_TX",
            file,
            line_no,
            raw_line,
        ));
    }
    if meta.parse_mode == ParseMode::Lexical
        && (raw_line.contains("Regex::new(\"")
            || raw_line.contains("Regex::new(r\"")
            || raw_line.contains("Regex::new(r#"))
        && !raw_line.contains("OnceLock")
        && !raw_line.contains("LazyLock")
        && !trimmed.starts_with("static ")
    {
        findings.push(make_finding("RUST_UNCACHED_REGEX", file, line_no, raw_line));
    }
    if meta.parse_mode == ParseMode::Lexical && is_prod && has_lexical_utf8_slice(code) {
        findings.push(make_finding(
            "RUST_UTF8_BYTE_SLICE",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_prod
        && hints.has(FileScanHints::REQWEST)
        && (code.contains("Client") || code.contains("reqwest"))
        && has_unbounded_reqwest_client(code, meta.full_code())
    {
        findings.push(make_finding(
            "RUST_HTTP_CLIENT_NO_TIMEOUT",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_prod
        && hints.has(FileScanHints::BODY_TO_BYTES)
        && has_unbounded_body_to_bytes(stripped, idx)
    {
        findings.push(make_finding(
            "RUST_UNBOUNDED_BODY_TO_BYTES",
            file,
            line_no,
            raw_line,
        ));
    }
    if hints.has(FileScanHints::WILDCARD_USE)
        && trimmed.starts_with("pub use ")
        && trimmed.contains("::*;")
        && !trimmed.contains("self::*")
        && !trimmed.contains("super::*")
    {
        findings.push(make_finding(
            "RUST_WILDCARD_REEXPORT",
            file,
            line_no,
            raw_line,
        ));
    }
    if is_prod
        && hints.has(FileScanHints::MOD_DECL)
        && let Some(mod_name) = missing_mod_target(stripped, idx, file, meta.path_index)
    {
        let mut f = make_finding("RUST_MISSING_MOD_FILE", file, line_no, raw_line);
        f.what = format!(
            "Out-of-line `mod {mod_name};` in '{}' has no matching '{mod_name}.rs' or '{mod_name}/mod.rs'.",
            file.rel_path
        );
        findings.push(f);
    }
}

pub(super) fn append_file_level_findings(
    meta: &FileScanMeta<'_, '_>,
    accum: &FileScanAccum,
    findings: &mut Vec<Finding>,
) {
    let file = meta.file;
    if let Some((line_no, snip)) = &accum.piped_line {
        let full = meta.full_code();
        if full.contains(".spawn(") && !has_piped_drain(full) {
            findings.push(make_finding(
                "RUST_UNREAD_PIPED_STDIO",
                file,
                *line_no,
                snip,
            ));
        }
    }
    if let Some((line_no, snip)) = &accum.deflate_line {
        let full = meta.full_code();
        if full.contains(".read_to_end(") && !full.contains(".take(") {
            findings.push(make_finding("RUST_UNBOUNDED_DEFLATE", file, *line_no, snip));
        }
    }
    let clone_limit = CLONE_DENSITY_THRESHOLD.max(accum.prod_lines / 30);
    if file.scope == FileScope::Production && accum.clone_count >= clone_limit {
        let mut f = make_finding(
            "RUST_CLONE_DENSITY",
            file,
            1,
            &format!("{} .clone() calls", accum.clone_count),
        );
        f.what = format!(
            "File '{}' has {} `.clone()` calls (threshold: {CLONE_DENSITY_THRESHOLD}).",
            file.rel_path, accum.clone_count
        );
        findings.push(f);
    }
}

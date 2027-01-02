//! Helper predicates and assumption counters shared by `scan::source`.

use std::collections::BTreeSet;
use std::path::Path;

use unsloppy_policy::reason::validate_reason;
use unsloppy_scan::rules::extract_reason_attr;
use unsloppy_scan::walker::ScannedFile;
use unsloppy_schema::types::Finding;

use super::test_mods::{
    collect_until_balanced, extract_attr_lint_tokens, extract_safety_justification,
};
use crate::rules_catalog::make_finding;
use crate::strip::{StrippedLine, has_method_call, has_word};

pub(crate) const BROAD_ALLOW_GROUPS: &[&str] = &[
    "warnings",
    "unused",
    "rust_2018_idioms",
    "rust_2018_compatibility",
    "rust_2021_compatibility",
    "rust_2024_compatibility",
    "future_incompatible",
    "nonstandard_style",
    "let_underscore",
    "clippy::all",
    "clippy::pedantic",
    "clippy::nursery",
    "clippy::cargo",
    "clippy::restriction",
    "clippy::complexity",
    "clippy::style",
    "clippy::perf",
    "clippy::correctness",
    "clippy::suspicious",
    "rustdoc::all",
];

const FALLIBLE_DROP_METHODS: &[&str] = &[
    "send",
    "write",
    "write_all",
    "flush",
    "remove_file",
    "remove_dir_all",
    "create_dir_all",
    "rename",
    "copy",
    "set_permissions",
];

/// Cheap file-level substring hints precomputed once on raw Rust source so per-line loops
/// skip checks that cannot match anywhere in the file.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FileScanHints(u32);

impl FileScanHints {
    pub(crate) const UNSAFE: u32 = 1 << 0;
    pub(crate) const ALLOW_OR_EXPECT: u32 = 1 << 1;
    pub(crate) const IGNORE_ATTR: u32 = 1 << 2;
    pub(crate) const WARNINGS_ATTR: u32 = 1 << 3;
    pub(crate) const INTO_INNER: u32 = 1 << 4;
    pub(crate) const MEM_CALL: u32 = 1 << 5;
    pub(crate) const UNWRAP_OR_EXPECT: u32 = 1 << 6;
    pub(crate) const PANIC_MACRO: u32 = 1 << 7;
    pub(crate) const LET_UNDERSCORE: u32 = 1 << 8;
    pub(crate) const CHANNEL: u32 = 1 << 9;
    pub(crate) const PIPED_STDIO: u32 = 1 << 10;
    pub(crate) const DEFLATE: u32 = 1 << 11;
    pub(crate) const RUSQLITE_TX: u32 = 1 << 12;
    pub(crate) const SQL_DEFERRED: u32 = 1 << 13;
    pub(crate) const REQWEST: u32 = 1 << 14;
    pub(crate) const BODY_TO_BYTES: u32 = 1 << 15;
    pub(crate) const WILDCARD_USE: u32 = 1 << 16;
    pub(crate) const MOD_DECL: u32 = 1 << 17;
    pub(crate) const CLONE_CALL: u32 = 1 << 18;

    #[must_use]
    pub(crate) fn from_source(raw: &str) -> Self {
        let mut bits = 0u32;
        if raw.contains("unsafe") {
            bits |= Self::UNSAFE;
        }
        if raw.contains("allow(") || raw.contains("expect(") {
            bits |= Self::ALLOW_OR_EXPECT;
        }
        if raw.contains("#[ignore") {
            bits |= Self::IGNORE_ATTR;
        }
        if raw.contains("warnings") {
            bits |= Self::WARNINGS_ATTR;
        }
        if raw.contains("into_inner") {
            bits |= Self::INTO_INNER;
        }
        if raw.contains("mem::") || raw.contains("::leak(") {
            bits |= Self::MEM_CALL;
        }
        if raw.contains("unwrap") || raw.contains("expect") {
            bits |= Self::UNWRAP_OR_EXPECT;
        }
        if raw.contains('!')
            && (raw.contains("panic")
                || raw.contains("unimplemented")
                || raw.contains("unreachable"))
        {
            bits |= Self::PANIC_MACRO;
        }
        if raw.contains("_ =") {
            bits |= Self::LET_UNDERSCORE;
        }
        if raw.contains("unbounded") || raw.contains("mpsc::channel") {
            bits |= Self::CHANNEL;
        }
        if raw.contains("Stdio::piped(") {
            bits |= Self::PIPED_STDIO;
        }
        if raw.contains("DeflateDecoder::new") {
            bits |= Self::DEFLATE;
        }
        if raw.contains("rusqlite") && raw.contains("transaction") {
            bits |= Self::RUSQLITE_TX;
        }
        if raw.contains('"') && contains_ascii_icase(raw, b"deferred") {
            bits |= Self::SQL_DEFERRED;
        }
        if raw.contains("reqwest") {
            bits |= Self::REQWEST;
        }
        if raw.contains("to_bytes(") && raw.contains("usize::MAX") {
            bits |= Self::BODY_TO_BYTES;
        }
        if raw.contains("::*;") {
            bits |= Self::WILDCARD_USE;
        }
        if raw.contains("mod ") {
            bits |= Self::MOD_DECL;
        }
        if raw.contains(".clone()") {
            bits |= Self::CLONE_CALL;
        }
        Self(bits)
    }

    #[must_use]
    pub(crate) const fn has(self, mask: u32) -> bool {
        (self.0 & mask) != 0
    }
}

/// Checks `unsafe` justification comments and `#[allow]`/`#[expect]` lint attribute rules.
pub(crate) fn check_unsafe_and_lint_attrs(
    file: &ScannedFile,
    raw_lines: &[&str],
    stripped: &[StrippedLine],
    idx: usize,
    hints: FileScanHints,
    findings: &mut Vec<Finding>,
) {
    let line_no = idx + 1;
    let code = stripped[idx].code.trim();
    let raw = raw_lines.get(idx).copied().unwrap_or("").trim();

    if hints.has(FileScanHints::UNSAFE) && has_unsafe_token(code) {
        match extract_safety_justification(raw_lines, idx) {
            None => findings.push(make_finding("RUST_UNDOCUMENTED_UNSAFE", file, line_no, raw)),
            Some(ref text) if validate_reason(text).is_err() => {
                findings.push(make_finding("RUST_WEAK_SAFETY_COMMENT", file, line_no, raw));
            }
            Some(_) => {}
        }
    }

    if !hints.has(FileScanHints::ALLOW_OR_EXPECT) {
        return;
    }
    let is_allow = code.starts_with("#[allow(") || code.starts_with("#![allow(");
    let is_expect = code.starts_with("#[expect(") || code.starts_with("#![expect(");
    if !is_allow && !is_expect {
        return;
    }

    let (stripped_span, end_idx) = collect_until_balanced(stripped, idx, 32);
    let is_broad = is_allow && contains_broad_allow_group(&stripped_span);
    if is_broad {
        findings.push(make_finding("RUST_BROAD_ALLOW", file, line_no, raw));
    }

    let raw_span: String = raw_lines[idx..=end_idx].join(" ");
    if let Some(reason) = extract_reason_attr(&raw_span)
        && validate_reason(&reason).is_err()
    {
        findings.push(make_finding("RUST_TRIVIAL_LINT_REASON", file, line_no, raw));
    }
}

pub(crate) fn has_unsafe_token(code: &str) -> bool {
    if !has_word(code, "unsafe") || code.starts_with("#[") || code.contains("r#unsafe") {
        return false;
    }
    let after = code.split("unsafe").nth(1).unwrap_or("").trim_start();
    after.starts_with('{')
        || after.starts_with("fn ")
        || after.starts_with("impl")
        || after.starts_with("trait ")
        || after.starts_with("extern")
}

fn contains_broad_allow_group(stripped_span: &str) -> bool {
    extract_attr_lint_tokens(stripped_span)
        .iter()
        .any(|tok| BROAD_ALLOW_GROUPS.contains(&tok.as_str()))
}

pub(crate) fn push_trimmed_segment(buf: &mut String, code: &str) {
    buf.push(' ');
    buf.push_str(code.trim());
}

pub(crate) fn collect_fn_signature(lines: &[StrippedLine], start: usize) -> Option<String> {
    let first = lines[start].code.trim();
    if !has_word(first, "fn") {
        return None;
    }
    let mut joined = String::new();
    for l in lines.iter().skip(start).take(10) {
        push_trimmed_segment(&mut joined, &l.code);
        if l.code.contains('{') || l.code.contains(';') {
            break;
        }
    }
    Some(joined)
}

pub(crate) fn has_box_dyn_error_pub_api(lines: &[StrippedLine], start: usize) -> bool {
    let Some(sig) = collect_fn_signature(lines, start) else {
        return false;
    };
    has_word(&sig, "pub")
        && sig.contains("Box<")
        && has_word(&sig, "dyn")
        && (has_word(&sig, "Error") || sig.contains("std::error::Error"))
}

pub(crate) fn has_std_mutex_across_await(
    lines: &[StrippedLine],
    start: usize,
    full_code: &str,
) -> bool {
    let cur = &lines[start];
    if !cur.in_async_fn {
        return false;
    }
    let code = cur.code.as_str();
    let Some(lock_pos) = [".lock(", ".read(", ".write("]
        .iter()
        .filter_map(|pat| code.find(pat).map(|p| p + pat.len()))
        .min()
    else {
        return false;
    };
    if code.contains(".lock().await")
        || code.contains(".read().await")
        || code.contains(".write().await")
    {
        return false;
    }
    let file_uses_std_sync = code.contains("std::sync::Mutex")
        || code.contains("std::sync::RwLock")
        || full_code.contains("std::sync::Mutex")
        || full_code.contains("std::sync::RwLock")
        || full_code.contains("use std::sync::{");
    if !file_uses_std_sync {
        return false;
    }
    let mut scope_depth = 0isize;
    let first_tail = &code[lock_pos..];
    let rest_tails = lines
        .iter()
        .skip(start + 1)
        .take(60)
        .take_while(|l| l.in_async_fn)
        .map(|l| l.code.as_str());
    for segment in std::iter::once(first_tail).chain(rest_tails) {
        for (byte_i, ch) in segment.char_indices() {
            if segment[byte_i..].starts_with("drop(") {
                return false;
            }
            if segment[byte_i..].starts_with(".await") {
                return true;
            }
            if ch == '{' {
                scope_depth += 1;
            } else if ch == '}' {
                scope_depth -= 1;
                if scope_depth < 0 {
                    return false;
                }
            }
        }
    }
    false
}

pub(crate) fn is_silent_error_drop(lines: &[StrippedLine], start: usize) -> bool {
    let line_code = lines[start].code.as_str();
    let Some(pos) = line_code.find("let _ =") else {
        return false;
    };
    let mut stmt = String::from(&line_code[pos..]);
    if !stmt.contains(';') {
        for l in lines.iter().skip(start + 1).take(4) {
            push_trimmed_segment(&mut stmt, &l.code);
            if l.code.contains(';') {
                break;
            }
        }
    }
    if stmt.contains("?;")
        || stmt
            .trim_end()
            .trim_end_matches(';')
            .trim_end()
            .ends_with('?')
    {
        return false;
    }
    FALLIBLE_DROP_METHODS
        .iter()
        .any(|m| has_method_call(&stmt, m))
        || stmt.contains(".await")
}

pub(crate) fn is_unbounded_channel(code: &str) -> bool {
    if has_word(code, "unbounded_channel")
        && (code.contains("unbounded_channel(") || code.contains("unbounded_channel::"))
    {
        return true;
    }
    if code.contains("::unbounded(") {
        return true;
    }
    if let Some(pos) = code.find("mpsc::channel") {
        let rest = code[pos + "mpsc::channel".len()..].trim_start();
        let after_gen = if let Some(after) = rest.strip_prefix("::<") {
            after
                .split_once('>')
                .map_or("", |(_, tail)| tail.trim_start())
        } else {
            rest
        };
        return after_gen.starts_with("()");
    }
    false
}

fn contains_ascii_icase(haystack: &str, needle: &[u8]) -> bool {
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

pub(crate) fn has_sql_begin_deferred(raw_line: &str) -> bool {
    if !raw_line.contains('"')
        || !contains_ascii_icase(raw_line, b"begin")
        || !contains_ascii_icase(raw_line, b"deferred")
    {
        return false;
    }
    let mut in_quote = false;
    let mut escaped = false;
    let mut lit = String::new();
    for ch in raw_line.chars() {
        if in_quote {
            if escaped {
                lit.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                if literal_has_begin_deferred(&lit) {
                    return true;
                }
                lit.clear();
                in_quote = false;
            } else {
                lit.push(ch);
            }
        } else if ch == '"' {
            in_quote = true;
        }
    }
    false
}

fn literal_has_begin_deferred(lit: &str) -> bool {
    let upper = lit.to_ascii_uppercase();
    let mut words = upper.split_whitespace();
    while let Some(w) = words.next() {
        if w == "BEGIN" && words.next() == Some("DEFERRED") {
            return true;
        }
    }
    false
}

pub(crate) fn has_piped_drain(full_code: &str) -> bool {
    full_code.contains(".wait_with_output(")
        || full_code.contains(".stdout.take()")
        || full_code.contains(".stderr.take()")
        || full_code.contains("stdout.as_mut()")
        || full_code.contains("stderr.as_mut()")
        || full_code.contains("BufReader::new(stdout")
        || full_code.contains("BufReader::new(stderr")
        || full_code.contains("stdout.read_")
        || full_code.contains("stderr.read_")
}

fn join_rel(dir: &str, child: &str) -> String {
    if dir.is_empty() {
        child.to_string()
    } else {
        format!("{dir}/{child}")
    }
}

/// Returns `true` when `dir` is a Tauri desktop/mobile application host crate whose
/// `src/lib.rs` serves as the app entrypoint rather than a reusable library crate.
pub(crate) fn is_tauri_app_dir(dir: &Path) -> bool {
    dir.join("tauri.conf.json").is_file()
        || dir.join("tauri.conf.json5").is_file()
        || dir.join("Tauri.toml").is_file()
}

/// Precomputes which crate directories in `path_index` are non-Tauri library crates so
/// `is_library_source` avoids repeating `stat()` calls for every `.rs` file in the same crate.
#[must_use]
pub(crate) fn collect_library_crate_dirs<'a>(
    root: &Path,
    path_index: &BTreeSet<&'a str>,
) -> BTreeSet<&'a str> {
    let mut lib_dirs = BTreeSet::new();
    for &rel in path_index {
        let dir_rel = if rel == "Cargo.toml" {
            ""
        } else if let Some(dir) = rel.strip_suffix("/Cargo.toml") {
            dir
        } else {
            continue;
        };
        let is_tauri = if dir_rel.is_empty() {
            is_tauri_app_dir(root)
        } else {
            is_tauri_app_dir(&root.join(dir_rel))
        };
        if is_tauri {
            continue;
        }
        let lib_rel = join_rel(dir_rel, "src/lib.rs");
        if path_index.contains(lib_rel.as_str()) || root.join(lib_rel).is_file() {
            lib_dirs.insert(dir_rel);
        }
    }
    lib_dirs
}

pub(crate) fn is_library_source(
    root: &Path,
    file: &ScannedFile,
    path_index: &BTreeSet<&str>,
    library_crate_dirs: &BTreeSet<&str>,
) -> bool {
    if file.rel_path.ends_with("/src/main.rs")
        || file.rel_path == "src/main.rs"
        || file.rel_path.contains("/src/bin/")
        || file.rel_path.starts_with("src/bin/")
    {
        return false;
    }
    let mut rel_cur = file.rel_path.rsplit_once('/').map(|(d, _)| d);
    while let Some(dir_rel) = rel_cur {
        let cargo_rel = join_rel(dir_rel, "Cargo.toml");
        if path_index.contains(cargo_rel.as_str()) {
            return library_crate_dirs.contains(dir_rel);
        }
        rel_cur = if dir_rel.is_empty() {
            None
        } else {
            Some(dir_rel.rsplit_once('/').map_or("", |(p, _)| p))
        };
    }

    let mut cur = file.abs_path.parent();
    while let Some(dir) = cur {
        if dir.join("Cargo.toml").is_file() {
            if is_tauri_app_dir(dir) {
                return false;
            }
            return dir.join("src/lib.rs").is_file();
        }
        if dir == root {
            break;
        }
        cur = dir.parent();
    }
    false
}

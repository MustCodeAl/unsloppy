//! Configurable function-length (`CORE_FUNCTION_TOO_LONG`) and directory-width (`CORE_WIDE_DIRECTORY`) checks.

use std::collections::BTreeMap;

use unsloppy_schema::types::{FileScope, Finding, Lang, Severity};

use super::predicates::{CoreFindingSpec, core_finding, count_byte, is_generated_artifact};
use crate::walker::ScannedFile;

#[derive(Debug)]
struct ActiveFn {
    name: String,
    start_line: usize,
    brace_depth: isize,
    awaiting_open_brace: bool,
    logical_lines: usize,
}

#[derive(Debug, Default)]
struct LexState {
    in_block_comment: bool,
    raw_string_hashes: Option<usize>,
    in_template_literal: bool,
    in_double_quote: bool,
}

/// Scans production source lines for functions exceeding `max_fn_lines` logical lines.
pub(super) fn scan_long_functions(
    file: &ScannedFile,
    lines: &[&str],
    max_fn_lines: usize,
    out: &mut Vec<Finding>,
) {
    if file.scope != FileScope::Production
        || file.is_manifest
        || !matches!(file.lang, Lang::Rust | Lang::Go | Lang::TypeScript)
        || is_generated_artifact(&file.rel_path, lines)
    {
        return;
    }

    let mut in_test_mod = false;
    let mut test_brace_depth = 0isize;
    let mut lex = LexState::default();
    let mut active: Option<ActiveFn> = None;

    for (idx, raw_line) in lines.iter().copied().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();

        if file.lang == Lang::Rust {
            if trimmed.starts_with("#[cfg(test)]") || trimmed.starts_with("#[cfg(all(test") {
                in_test_mod = true;
                test_brace_depth = 0;
                active = None;
            }
            if in_test_mod {
                test_brace_depth += count_byte(trimmed, b'{') - count_byte(trimmed, b'}');
                if (test_brace_depth <= 0 && trimmed.contains('}'))
                    || (test_brace_depth == 0 && trimmed.ends_with(';'))
                {
                    in_test_mod = false;
                }
                continue;
            }
        }

        let started_in_multiline_literal =
            lex.raw_string_hashes.is_some() || lex.in_template_literal || lex.in_double_quote;
        let code = strip_comments_and_strings(raw_line, file.lang, &mut lex);
        let code_trimmed = code.trim();

        if active.is_none()
            && !started_in_multiline_literal
            && let Some(fn_name) = detect_fn_header(code_trimmed, file.lang)
        {
            active = Some(ActiveFn {
                name: fn_name,
                start_line: line_no,
                brace_depth: 0,
                awaiting_open_brace: true,
                logical_lines: 0,
            });
        }

        let Some(ref mut current) = active else {
            continue;
        };

        let opens = count_byte(code_trimmed, b'{');
        let closes = count_byte(code_trimmed, b'}');

        if current.awaiting_open_brace {
            if opens > 0 {
                current.awaiting_open_brace = false;
                current.brace_depth += opens - closes;
                current.logical_lines += 1;
            } else if code_trimmed.ends_with(';') {
                // Trait method or forward declaration without body.
                active = None;
                continue;
            } else if !code_trimmed.is_empty() && !started_in_multiline_literal {
                current.logical_lines += 1;
            }
        } else {
            current.brace_depth += opens - closes;
            if !code_trimmed.is_empty() && !started_in_multiline_literal {
                current.logical_lines += 1;
            }
        }

        if let Some(finished) = active.as_ref()
            && !finished.awaiting_open_brace
            && finished.brace_depth <= 0
        {
            if finished.logical_lines > max_fn_lines {
                out.push(core_finding(
                    CoreFindingSpec {
                        rule_id: "CORE_FUNCTION_TOO_LONG",
                        severity: Severity::Warning,
                        why: "Long functions mix distinct responsibilities and are harder to reason about, review, and test in isolation.",
                        fix: "Extract cohesive helper functions so each function performs one clear unit of work (or adjust `max_fn_lines` in `unsloppy.toml`).",
                    },
                    file,
                    finished.start_line,
                    format!(
                        "Function '{}' has {} logical lines, exceeding the {} line limit.",
                        finished.name, finished.logical_lines, max_fn_lines
                    ),
                    &format!("fn {} ({} lines)", finished.name, finished.logical_lines),
                ));
            }
            active = None;
        }
    }
}

/// Checks whether any directory contains more direct production source files than `max_dir_files`.
pub(super) fn scan_wide_directories(
    files: &[ScannedFile],
    max_dir_files: usize,
    lang_filter: Option<Lang>,
    out: &mut Vec<Finding>,
) {
    let mut by_dir: BTreeMap<&str, Vec<&ScannedFile>> = BTreeMap::new();
    for file in files {
        if file.scope != FileScope::Production || file.is_manifest || file.lang == Lang::Agnostic {
            continue;
        }
        if let Some(target) = lang_filter
            && target != Lang::Agnostic
            && target != Lang::CrossWire
            && file.lang != target
        {
            continue;
        }
        if file.rel_path.starts_with("completions/") || file.rel_path.contains("/completions/") {
            continue;
        }
        let dir = file.rel_path.rsplit_once('/').map_or(".", |(d, _)| d);
        by_dir.entry(dir).or_default().push(file);
    }

    for (dir, mut group) in by_dir {
        if group.len() <= max_dir_files {
            continue;
        }
        group.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
        if let Some(anchor) = group.first() {
            let count = group.len();
            out.push(core_finding(
                CoreFindingSpec {
                    rule_id: "CORE_WIDE_DIRECTORY",
                    severity: Severity::Warning,
                    why: "Flat directories with dozens of sibling files obscure domain boundaries and make navigation harder for humans and agents.",
                    fix: "Group related files into cohesive subdirectories (or tune `max_dir_files` in `unsloppy.toml`).",
                },
                anchor,
                1,
                format!(
                    "Directory '{dir}' contains {count} production source files, exceeding the {max_dir_files} file limit."
                ),
                &format!("directory files: {count} (limit {max_dir_files})"),
            ));
        }
    }
}

fn detect_fn_header(trimmed: &str, lang: Lang) -> Option<String> {
    if trimmed.is_empty() {
        return None;
    }
    match lang {
        Lang::Rust => detect_rust_fn(trimmed),
        Lang::Go => detect_go_fn(trimmed),
        Lang::TypeScript => detect_ts_fn(trimmed),
        Lang::Agnostic | Lang::CrossWire => None,
    }
}

fn detect_rust_fn(trimmed: &str) -> Option<String> {
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        let prev_ok = i == 0 || matches!(bytes[i - 1], b' ' | b'\t');
        if prev_ok && bytes[i..].starts_with(b"fn ") {
            let prefix = trimmed[..i].trim();
            if prefix_is_rust_fn_modifiers(prefix) {
                let rest = trimmed[i + 3..].trim_start();
                return extract_ident(rest);
            }
            return None;
        }
        i += 1;
    }
    None
}

fn prefix_is_rust_fn_modifiers(prefix: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let mut rest = prefix;
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix("pub(") {
            let Some(close) = after.find(')') else {
                return false;
            };
            rest = after[close + 1..].trim_start();
            continue;
        }
        let token_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let tok = &rest[..token_end];
        rest = rest[token_end..].trim_start();
        if matches!(
            tok,
            "pub" | "async" | "unsafe" | "const" | "default" | "extern"
        ) || tok.starts_with('"')
        {
            continue;
        }
        return false;
    }
    true
}

fn detect_go_fn(trimmed: &str) -> Option<String> {
    let rest = trimmed.strip_prefix("func ")?.trim_start();
    if let Some(after_recv) = rest.strip_prefix('(') {
        let close = after_recv.find(')')?;
        return extract_ident(after_recv[close + 1..].trim_start());
    }
    extract_ident(rest)
}

fn detect_ts_fn(trimmed: &str) -> Option<String> {
    let mut rest = trimmed;
    for kw in ["export ", "default ", "declare ", "async "] {
        if let Some(next) = rest.strip_prefix(kw) {
            rest = next.trim_start();
        }
    }
    let rest = rest.strip_prefix("function ")?.trim_start();
    let rest = rest.strip_prefix('*').map_or(rest, str::trim_start);
    extract_ident(rest)
}

fn extract_ident(s: &str) -> Option<String> {
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    if end == 0 {
        return None;
    }
    let ident = &s[..end];
    if ident
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
    {
        let after = s[end..].trim_start();
        if after.starts_with('(') || after.starts_with('<') {
            return Some(ident.to_string());
        }
    }
    None
}

fn strip_comments_and_strings(line: &str, lang: Lang, state: &mut LexState) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if state.in_block_comment {
            if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                state.in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }

        if let Some(hashes) = state.raw_string_hashes {
            if bytes[i] == b'"' && has_n_hashes(bytes, i + 1, hashes) {
                state.raw_string_hashes = None;
                i += 1 + hashes;
            } else {
                i += 1;
            }
            continue;
        }

        if state.in_template_literal {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 2;
            } else if bytes[i] == b'`' {
                state.in_template_literal = false;
                i += 1;
            } else {
                i += 1;
            }
            continue;
        }

        if state.in_double_quote {
            if bytes[i] == b'\\' && i + 1 < bytes.len() {
                i += 2;
            } else if bytes[i] == b'"' {
                state.in_double_quote = false;
                i += 1;
            } else {
                i += 1;
            }
            continue;
        }

        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            break;
        }
        if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            state.in_block_comment = true;
            i += 2;
            continue;
        }

        if lang == Lang::Rust
            && bytes[i] == b'r'
            && let Some((hashes, quote_idx)) = rust_raw_string_start(bytes, i)
        {
            state.raw_string_hashes = Some(hashes);
            i = quote_idx + 1;
            continue;
        }

        if matches!(lang, Lang::TypeScript | Lang::Go) && bytes[i] == b'`' {
            state.in_template_literal = true;
            i += 1;
            continue;
        }

        if bytes[i] == b'"' {
            state.in_double_quote = true;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == b'"' {
                    state.in_double_quote = false;
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            continue;
        }

        if bytes[i] == b'\'' && lang != Lang::Rust {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == b'\'' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            continue;
        }

        if lang == Lang::Rust && bytes[i] == b'\'' && is_rust_char_literal(bytes, i) {
            i += if bytes.get(i + 1) == Some(&b'\\') {
                4
            } else {
                3
            };
            continue;
        }

        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

fn has_n_hashes(bytes: &[u8], start: usize, n: usize) -> bool {
    if start + n > bytes.len() {
        return false;
    }
    bytes[start..start + n].iter().all(|&b| b == b'#')
}

fn rust_raw_string_start(bytes: &[u8], idx: usize) -> Option<(usize, usize)> {
    if idx > 0 && (bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_') {
        return None;
    }
    let mut j = idx + 1;
    let mut hashes = 0usize;
    while j < bytes.len() && bytes[j] == b'#' {
        hashes += 1;
        j += 1;
    }
    if j < bytes.len() && bytes[j] == b'"' {
        Some((hashes, j))
    } else {
        None
    }
}

fn is_rust_char_literal(bytes: &[u8], idx: usize) -> bool {
    if bytes.get(idx + 1) == Some(&b'\\') {
        bytes.get(idx + 3) == Some(&b'\'')
    } else {
        bytes.get(idx + 2) == Some(&b'\'')
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn prod_file(rel: &str, lang: Lang) -> ScannedFile {
        ScannedFile {
            abs_path: PathBuf::from(rel),
            rel_path: rel.to_string(),
            lang,
            scope: FileScope::Production,
            is_manifest: false,
            cached_text: std::sync::Arc::new(std::sync::OnceLock::new()),
        }
    }

    #[test]
    fn flags_long_rust_function_and_ignores_cfg_test_and_raw_strings() {
        let src = "\
pub fn oversized() {
    let a = 1;
    let b = 2;
    let c = 3;
    let d = 4;
    let e = a + b + c + d;
    let _ = e;
}

pub fn templated() -> &'static str {
    r#\"
line 1
line 2
line 3
line 4
line 5
line 6
\"#
}

#[cfg(test)]
mod tests {
    #[test]
    fn huge_test() {
        let a = 1;
        let b = 2;
        let c = 3;
        let d = 4;
        let e = 5;
        let _ = a + b + c + d + e;
    }
}
";
        let lines: Vec<&str> = src.lines().collect();
        let file = prod_file("src/lib.rs", Lang::Rust);
        let mut findings = Vec::new();
        scan_long_functions(&file, &lines, 5, &mut findings);

        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert_eq!(findings[0].rule_id, "CORE_FUNCTION_TOO_LONG");
        assert!(findings[0].what.contains("oversized"));
    }

    #[test]
    fn flags_wide_directory_above_configured_limit() {
        let files = vec![
            prod_file("src/a.rs", Lang::Rust),
            prod_file("src/b.rs", Lang::Rust),
            prod_file("src/c.rs", Lang::Rust),
            prod_file("src/sub/only.rs", Lang::Rust),
        ];
        let mut findings = Vec::new();
        scan_wide_directories(&files, 2, None, &mut findings);

        assert_eq!(findings.len(), 1, "got: {findings:?}");
        assert_eq!(findings[0].rule_id, "CORE_WIDE_DIRECTORY");
        assert!(findings[0].what.contains("src"));
        assert!(findings[0].what.contains("3 production source files"));
    }
}

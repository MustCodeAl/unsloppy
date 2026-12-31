//! Stateful Rust lexer/stripper replacing comments and string/char bodies with empty placeholders
//! while tracking `#[cfg(test)]`, `async fn`, and `impl Drop` blocks.

/// Per-line stripped representation of a Rust source file.
#[derive(Debug, Clone)]
pub struct StrippedLine {
    /// Line with comments removed and string/char contents emptied (`""`/`''`).
    pub code: String,
    /// True if this line is inside a `#[cfg(test)]` / `#[test]` test item or module.
    pub in_test: bool,
    /// True if this line is inside an `async fn` block.
    pub in_async_fn: bool,
    /// True if this line is inside an `impl Drop for ...` block.
    pub in_drop_impl: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LexState {
    Normal,
    BlockComment(usize),
    StringLit,
    RawString(usize),
}

fn estimate_line_count(source: &str) -> usize {
    source
        .bytes()
        .filter(|&b| b == b'\n')
        .count()
        .saturating_add(1)
}

#[derive(Default)]
struct BraceRegionTracker {
    depth_threshold: Option<isize>,
    pending_sig: bool,
}

impl BraceRegionTracker {
    fn mark_pending(&mut self) {
        self.pending_sig = true;
    }

    fn advance(&mut self, trimmed: &str, brace_depth: isize, line_delta: isize) -> bool {
        let active = self.depth_threshold.is_some() || self.pending_sig;
        if self.pending_sig {
            if trimmed.contains('{') {
                if brace_depth + line_delta > brace_depth {
                    self.depth_threshold = Some(brace_depth);
                }
                self.pending_sig = false;
            } else if trimmed.ends_with(';') {
                self.pending_sig = false;
            }
        }
        active
    }

    fn close_at_depth(&mut self, brace_depth: isize) {
        if let Some(thresh) = self.depth_threshold
            && brace_depth <= thresh
        {
            self.depth_threshold = None;
        }
    }
}

/// Strips comments and string/char literals line-by-line while tracking test, async, and Drop regions.
#[must_use]
pub fn strip_rust_file(source: &str) -> Vec<StrippedLine> {
    let mut state = LexState::Normal;
    let mut result = Vec::with_capacity(estimate_line_count(source));

    let track_test = source.contains("test");
    let track_async = source.contains("async");
    let track_drop = source.contains("Drop");

    let mut pending_test = false;
    let mut test_attr_brackets = 0isize;
    let mut test_depth: Option<isize> = None;

    let mut brace_depth = 0isize;
    let mut async_tracker = BraceRegionTracker::default();
    let mut drop_tracker = BraceRegionTracker::default();

    for raw in source.lines() {
        let (code, next_state) = strip_single_line(raw, state);
        state = next_state;

        if !track_test && !track_async && !track_drop {
            result.push(StrippedLine {
                code,
                in_test: false,
                in_async_fn: false,
                in_drop_impl: false,
            });
            continue;
        }

        let trimmed = code.trim();
        let line_opens = count_byte(&code, b'{');
        let line_closes = count_byte(&code, b'}');
        let line_delta = line_opens - line_closes;

        let mut line_in_test = false;
        if track_test {
            if is_test_attribute(trimmed) && test_depth.is_none() {
                pending_test = true;
                test_attr_brackets = 0;
            }
            if pending_test {
                test_attr_brackets += count_byte(&code, b'[') - count_byte(&code, b']');
            }
            line_in_test = test_depth.is_some();
            if pending_test {
                line_in_test = true;
                if trimmed.contains('{') {
                    test_depth = Some(line_delta);
                    pending_test = false;
                    test_attr_brackets = 0;
                    if test_depth == Some(0) && trimmed.contains('}') {
                        test_depth = None;
                    }
                } else if test_attr_brackets <= 0
                    && (trimmed.ends_with(';')
                        || (brace_depth > 0 && (trimmed.ends_with(',') || trimmed.contains('}'))))
                {
                    pending_test = false;
                    test_attr_brackets = 0;
                    if brace_depth > 0 && trimmed.starts_with('}') {
                        line_in_test = false;
                    }
                }
            } else if let Some(depth) = test_depth {
                let next = depth + line_delta;
                test_depth = if next <= 0 { None } else { Some(next) };
            }
        }

        let line_in_async = if track_async {
            if has_word(trimmed, "async") && has_word(trimmed, "fn") {
                async_tracker.mark_pending();
            }
            async_tracker.advance(trimmed, brace_depth, line_delta)
        } else {
            false
        };
        let line_in_drop = if track_drop {
            if has_word(trimmed, "impl") && contains_drop_for(trimmed) {
                drop_tracker.mark_pending();
            }
            drop_tracker.advance(trimmed, brace_depth, line_delta)
        } else {
            false
        };

        brace_depth += line_delta;
        async_tracker.close_at_depth(brace_depth);
        drop_tracker.close_at_depth(brace_depth);

        result.push(StrippedLine {
            code,
            in_test: line_in_test,
            in_async_fn: line_in_async,
            in_drop_impl: line_in_drop,
        });
    }

    result
}

/// Strips comments and string/char literals when AST region detection supplies `in_test`
/// and `in_drop_impl`, skipping redundant lexical test/`Drop` tracking.
#[must_use]
pub(crate) fn strip_rust_file_for_ast(source: &str) -> Vec<StrippedLine> {
    let mut state = LexState::Normal;
    let mut result = Vec::with_capacity(estimate_line_count(source));

    if !source.contains("async") {
        for raw in source.lines() {
            let (code, next_state) = strip_single_line(raw, state);
            state = next_state;
            result.push(StrippedLine {
                code,
                in_test: false,
                in_async_fn: false,
                in_drop_impl: false,
            });
        }
        return result;
    }

    let mut brace_depth = 0isize;
    let mut async_tracker = BraceRegionTracker::default();

    for raw in source.lines() {
        let (code, next_state) = strip_single_line(raw, state);
        state = next_state;

        let trimmed = code.trim();
        let line_delta = count_byte(&code, b'{') - count_byte(&code, b'}');
        if has_word(trimmed, "async") && has_word(trimmed, "fn") {
            async_tracker.mark_pending();
        }
        let line_in_async = async_tracker.advance(trimmed, brace_depth, line_delta);
        brace_depth += line_delta;
        async_tracker.close_at_depth(brace_depth);

        result.push(StrippedLine {
            code,
            in_test: false,
            in_async_fn: line_in_async,
            in_drop_impl: false,
        });
    }

    result
}

/// Checks whether identifier `word` appears as a whole ASCII word token inside `haystack`.
#[must_use]
pub fn has_word(haystack: &str, word: &str) -> bool {
    let bytes = haystack.as_bytes();
    let wlen = word.len();
    let mut from = 0usize;
    while let Some(rel) = haystack[from..].find(word) {
        let start = from + rel;
        let end = start + wlen;
        let left_ok = start == 0 || !is_ident_byte(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_ident_byte(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        from = start + 1;
    }
    false
}

/// Checks whether `<method>(` occurs outside comments/strings (allowing whitespace before `(`).
#[must_use]
pub fn has_method_call(code: &str, method: &str) -> bool {
    if method.is_empty() {
        return false;
    }
    let bytes = code.as_bytes();
    let mut from = 0usize;
    while from < bytes.len() {
        let Some(rel) = code[from..].find(method) else {
            break;
        };
        let start = from + rel;
        if start > 0 && bytes[start - 1] == b'.' {
            let after = start + method.len();
            if code[after..].trim_start().starts_with('(') {
                return true;
            }
        }
        from = start + 1;
        while from < bytes.len() && !code.is_char_boundary(from) {
            from += 1;
        }
    }
    false
}

/// Checks whether `<macro_name>!(`, `<macro_name>![`, or `<macro_name>!{` occurs in `code`.
#[must_use]
pub fn has_macro_call(code: &str, macro_name: &str) -> bool {
    let bytes = code.as_bytes();
    let mut from = 0usize;
    while let Some(rel) = code[from..].find(macro_name) {
        let start = from + rel;
        let end = start + macro_name.len();
        let left_ok = start == 0 || !is_ident_byte(bytes[start - 1]);
        if left_ok {
            let rest = code[end..].trim_start();
            if let Some(after_bang) = rest.strip_prefix('!') {
                let delim = after_bang.trim_start().as_bytes().first().copied();
                if matches!(delim, Some(b'(' | b'[' | b'{')) {
                    return true;
                }
            }
        }
        from = start + 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn count_byte(text: &str, target: u8) -> isize {
    isize::try_from(text.bytes().filter(|&b| b == target).count()).unwrap_or(0)
}

fn is_test_attribute(trimmed: &str) -> bool {
    trimmed.starts_with("#[cfg(test)]")
        || trimmed.starts_with("#[cfg(all(test")
        || trimmed.starts_with("#[cfg(any(test")
        || trimmed.starts_with("#[test]")
        || trimmed.starts_with("#[tokio::test")
        || trimmed.starts_with("#[async_std::test")
}

fn contains_drop_for(trimmed: &str) -> bool {
    has_word(trimmed, "Drop") && has_word(trimmed, "for")
}

fn strip_single_line(raw: &str, mut state: LexState) -> (String, LexState) {
    let bytes = raw.as_bytes();
    if state == LexState::Normal && !bytes.iter().any(|&b| matches!(b, b'/' | b'"' | b'\'')) {
        return (raw.to_owned(), LexState::Normal);
    }
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;

    while i < len {
        match state {
            LexState::BlockComment(mut depth) => {
                if bytes.get(i..i + 2) == Some(b"/*") {
                    depth += 1;
                    i += 2;
                    state = LexState::BlockComment(depth);
                } else if bytes.get(i..i + 2) == Some(b"*/") {
                    depth -= 1;
                    i += 2;
                    state = if depth == 0 {
                        LexState::Normal
                    } else {
                        LexState::BlockComment(depth)
                    };
                } else {
                    i += 1;
                }
            }
            LexState::StringLit => {
                if bytes[i] == b'\\' {
                    i += if i + 1 < len { 2 } else { 1 };
                } else if bytes[i] == b'"' {
                    out.push('"');
                    i += 1;
                    state = LexState::Normal;
                } else {
                    i += 1;
                }
            }
            LexState::RawString(hashes) => {
                if bytes[i] == b'"' && hashes_match(bytes, i + 1, hashes) {
                    out.push('"');
                    for _ in 0..hashes {
                        out.push('#');
                    }
                    i += 1 + hashes;
                    state = LexState::Normal;
                } else {
                    i += 1;
                }
            }
            LexState::Normal => {
                match bytes[i] {
                    b'/' => {
                        if bytes.get(i + 1) == Some(&b'/') {
                            break;
                        }
                        if bytes.get(i + 1) == Some(&b'*') {
                            state = LexState::BlockComment(1);
                            i += 2;
                            continue;
                        }
                    }
                    b'r' | b'b' | b'c' => {
                        if let Some((prefix_len, hashes, _)) = match_raw_string_start(bytes, i) {
                            out.push_str(&raw[i..i + prefix_len]);
                            i += prefix_len;
                            state = LexState::RawString(hashes);
                            continue;
                        }
                    }
                    b'"' => {
                        out.push('"');
                        i += 1;
                        state = LexState::StringLit;
                        continue;
                    }
                    b'\'' => {
                        if let Some(end) = match_char_literal(bytes, i) {
                            out.push_str("''");
                            i = end;
                            continue;
                        }
                    }
                    _ => {}
                }
                let start = i;
                i += 1;
                while i < len && !matches!(bytes[i], b'/' | b'"' | b'\'' | b'r' | b'b' | b'c') {
                    i += 1;
                }
                out.push_str(&raw[start..i]);
            }
        }
    }

    (out, state)
}

fn hashes_match(bytes: &[u8], start: usize, needed: usize) -> bool {
    bytes
        .get(start..start + needed)
        .is_some_and(|slice| slice.iter().all(|&b| b == b'#'))
}

fn match_raw_string_start(bytes: &[u8], i: usize) -> Option<(usize, usize, bool)> {
    let prefix_chars = if bytes.get(i..i + 2) == Some(b"br") || bytes.get(i..i + 2) == Some(b"cr") {
        let prev_ident = i > 0 && is_ident_byte(bytes[i - 1]);
        if prev_ident {
            return None;
        }
        2usize
    } else if bytes[i] == b'r' {
        let prev_ident = i > 0 && is_ident_byte(bytes[i - 1]);
        if prev_ident {
            return None;
        }
        1usize
    } else {
        return None;
    };

    let mut hashes = 0usize;
    let mut pos = i + prefix_chars;
    while pos < bytes.len() && bytes[pos] == b'#' {
        hashes += 1;
        pos += 1;
    }
    if bytes.get(pos) == Some(&b'"') {
        Some((pos + 1 - i, hashes, prefix_chars == 2))
    } else {
        None
    }
}

fn match_char_literal(bytes: &[u8], i: usize) -> Option<usize> {
    let next = bytes.get(i + 1).copied()?;
    if next == b'\\' {
        let mut pos = i + 3;
        while pos < bytes.len() && pos < i + 10 {
            if bytes[pos] == b'\'' {
                return Some(pos + 1);
            }
            pos += 1;
        }
        None
    } else {
        let s = std::str::from_utf8(bytes.get(i + 1..)?).ok()?;
        let ch = s.chars().next()?;
        let after = i + 1 + ch.len_utf8();
        if bytes.get(after) == Some(&b'\'') {
            Some(after + 1)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_raw_strings_nested_comments_and_preserves_lifetimes() {
        let src = r####"
fn keep<'a>(s: &'a str) {
    /* outer /* inner */ still comment */
    let fake = r#"x.unwrap() panic!()"#;
    let ch = '"';
    let real = s.len();
}
#[cfg(test)]
mod tests {
    fn t() { None::<i32>.unwrap(); }
}
"####;
        let stripped = strip_rust_file(src);
        let joined: String = stripped
            .iter()
            .filter(|l| !l.in_test)
            .map(|l| l.code.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(joined.contains("fn keep<'a>"));
        assert!(!joined.contains("unwrap"));
        assert!(!joined.contains("panic"));
        assert!(stripped.iter().any(|l| l.in_test));
    }

    #[test]
    fn nested_test_attribute_inside_cfg_test_preserves_mod_test_scope() {
        let src = r#"
#[cfg(test)]
mod tests {
    #[test]
    fn a() {}
    fn helper() { None::<i32>.unwrap(); }
}
"#;
        let lines = strip_rust_file(src);
        let helper_line = lines
            .iter()
            .find(|l| l.code.contains("fn helper"))
            .expect("helper line present");
        assert!(
            helper_line.in_test,
            "helper inside #[cfg(test)] mod tests after #[test] fn a() must keep in_test == true"
        );
    }

    #[test]
    fn cfg_test_struct_field_does_not_leak_into_following_prod_fn() {
        let src = r#"
pub struct Config {
    pub name: String,
    #[cfg(test)]
    pub test_hook: u32,
}

pub fn prod_after_struct(v: Option<i32>) -> i32 {
    v.unwrap()
}
"#;
        let lines = strip_rust_file(src);
        let prod_unwrap = lines
            .iter()
            .find(|l| l.code.contains("v.unwrap()"))
            .expect("prod unwrap line present");
        assert!(
            !prod_unwrap.in_test,
            "#[cfg(test)] struct field must not mark subsequent production function as in_test"
        );
    }

    #[test]
    fn has_method_call_matches_dot_prefixed_calls_without_allocating() {
        assert!(has_method_call("conn.transaction()", "transaction"));
        assert!(has_method_call("conn.transaction  ()", "transaction"));
        assert!(has_method_call("foo.bar().transaction()", "transaction"));
        assert!(!has_method_call("transaction()", "transaction"));
        assert!(!has_method_call("conn.transaction_id()", "transaction"));
        assert!(!has_method_call("let café = 1;", "transaction"));
        assert!(has_method_call(
            "let café = conn.transaction();",
            "transaction"
        ));
        assert!(!has_method_call("x.()", ""));
    }

    #[test]
    fn strip_fast_path_and_span_copy_preserve_utf8_and_ast_strip_parity() {
        let src = "let café = x + y;\nlet r = foo / bar; // trailing\nasync fn f<'a>(s: &'a str) { let _ = \"hi\"; }\n";
        let full = strip_rust_file(src);
        let for_ast = strip_rust_file_for_ast(src);
        assert_eq!(full.len(), for_ast.len());
        assert_eq!(full[0].code, "let café = x + y;");
        assert_eq!(full[1].code, "let r = foo / bar; ");
        assert_eq!(full[2].code, "async fn f<'a>(s: &'a str) { let _ = \"\"; }");
        for (a, b) in full.iter().zip(for_ast.iter()) {
            assert_eq!(a.code, b.code);
            assert_eq!(a.in_async_fn, b.in_async_fn);
        }
    }
}

//! Line-level language-agnostic D0 predicates and inline waiver parsers.

use std::sync::OnceLock;

use aho_corasick::AhoCorasick;
use unsloppy_policy::reason::validate_reason;
use unsloppy_policy::waiver::{InlineWaiver, InlineWaiverScope};
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

use crate::walker::ScannedFile;

const SECRET_PREFIXES: &[&str] = &[
    "AKIA",
    "ghp_",
    "github_pat_",
    "sk-proj-",
    "sk-ant-",
    "xoxb-",
    "xoxp-",
];

const CRYPTIC_MESSAGES: &[&str] = &[
    "",
    "error",
    "failed",
    "fail",
    "invalid",
    "bad",
    "unknown",
    "unknown error",
    "something went wrong",
    "unexpected error",
    "internal error",
];

/// Parses `// unsloppy:allow <RULE_ID> reason="..."` from a real line comment.
#[must_use]
pub fn parse_inline_waiver_comment(trimmed: &str) -> Option<(String, String)> {
    let (rule, reason, _) = parse_inline_waiver_with_scope(trimmed)?;
    Some((rule, reason))
}

/// Parses `// unsloppy:allow` or `// unsloppy:allow-file` with scope.
#[must_use]
pub(super) fn parse_inline_waiver_with_scope(
    trimmed: &str,
) -> Option<(String, String, InlineWaiverScope)> {
    if trimmed.starts_with("///") || trimmed.starts_with("//!") {
        return None;
    }
    let comment_body = trimmed
        .strip_prefix("//")
        .or_else(|| trimmed.strip_prefix('#'))?
        .trim_start();
    let (scope, rest) = if let Some(rest) = comment_body.strip_prefix("unsloppy:allow-file ") {
        (InlineWaiverScope::File, rest.trim())
    } else {
        let rest = comment_body.strip_prefix("unsloppy:allow ")?;
        (InlineWaiverScope::Line, rest.trim())
    };
    let mut parts = rest.splitn(2, char::is_whitespace);
    let rule = parts.next()?.trim();
    if rule.is_empty() {
        return None;
    }
    let after_rule = parts.next().unwrap_or("");
    let reason = extract_reason_attr(after_rule).unwrap_or_default();
    Some((rule.to_string(), reason, scope))
}

/// Parses a double-quoted string literal starting at the opening `"` in `text`.
#[must_use]
pub fn extract_quoted_string(text: &str) -> Option<String> {
    let after_quote = text.strip_prefix('"')?;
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

/// Extracts `reason = "..."` from attribute or comment text.
#[must_use]
pub fn extract_reason_attr(text: &str) -> Option<String> {
    let idx = text.find("reason")?;
    let after_kw = text[idx + "reason".len()..].trim_start();
    let after_eq = after_kw.strip_prefix('=')?.trim_start();
    extract_quoted_string(after_eq)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TrivialWaiverPolicy {
    Ignore,
    EmitFinding,
}

pub(super) fn eval_inline_waiver(
    trimmed: &str,
    rel_path: &str,
    lang: Lang,
    line_no: usize,
    policy: TrivialWaiverPolicy,
) -> Option<Result<InlineWaiver, Finding>> {
    let (rule, reason, scope) = parse_inline_waiver_with_scope(trimmed)?;
    match validate_reason(&reason) {
        Ok(()) => Some(Ok(InlineWaiver {
            rule,
            file: rel_path.to_string(),
            line: line_no,
            scope,
            reason,
        })),
        Err(why) => {
            if policy == TrivialWaiverPolicy::EmitFinding {
                Some(Err(Finding {
                    rule_id: "CORE_TRIVIAL_WAIVER".to_string(),
                    lang,
                    layer: Layer::StaticD0,
                    severity: Severity::Error,
                    file: rel_path.to_string(),
                    line: line_no,
                    what: format!("Inline waiver for '{rule}' has an insufficient reason: {why}"),
                    why: "Waivers without real explanations disable guardrails silently."
                        .to_string(),
                    fix: format!(
                        "Update the comment to `// unsloppy:allow {rule} reason=\"<concrete technical reason >=12 chars>\"`."
                    ),
                    snippet: trimmed.to_string(),
                }))
            } else {
                None
            }
        }
    }
}

fn secret_prefilter() -> Option<&'static AhoCorasick> {
    static AC: OnceLock<Option<AhoCorasick>> = OnceLock::new();
    AC.get_or_init(|| {
        let mut patterns: Vec<&str> = SECRET_PREFIXES.to_vec();
        patterns.push("-----BEGIN ");
        AhoCorasick::new(patterns).ok()
    })
    .as_ref()
}

pub(super) fn may_contain_secret(content: &str) -> bool {
    secret_prefilter().is_none_or(|ac| ac.is_match(content))
}

fn local_path_prefilter() -> Option<&'static AhoCorasick> {
    static AC: OnceLock<Option<AhoCorasick>> = OnceLock::new();
    AC.get_or_init(|| {
        AhoCorasick::builder()
            .ascii_case_insensitive(true)
            .build(["/users/", "/home/", "c:\\users\\", "c:/users/"])
            .ok()
    })
    .as_ref()
}

pub(super) fn may_contain_local_path(content: &str) -> bool {
    local_path_prefilter().is_none_or(|ac| ac.is_match(content))
}

fn direct_write_prefilter() -> Option<&'static AhoCorasick> {
    static AC: OnceLock<Option<AhoCorasick>> = OnceLock::new();
    AC.get_or_init(|| AhoCorasick::new(["fs::write(", "os.WriteFile(", "writeFileSync("]).ok())
        .as_ref()
}

pub(super) fn may_contain_direct_write(content: &str) -> bool {
    direct_write_prefilter().is_none_or(|ac| ac.is_match(content))
}

fn error_call_prefilter() -> Option<&'static AhoCorasick> {
    static AC: OnceLock<Option<AhoCorasick>> = OnceLock::new();
    AC.get_or_init(|| {
        AhoCorasick::new([
            "bail!(",
            "anyhow!(",
            "Err(\"",
            "errors.New(\"",
            "fmt.Errorf(\"",
            "new Error(\"",
        ])
        .ok()
    })
    .as_ref()
}

pub(super) fn may_contain_error_call(content: &str) -> bool {
    error_call_prefilter().is_none_or(|ac| ac.is_match(content))
}

pub(super) fn has_hardcoded_secret(line: &str) -> bool {
    if !line.contains('"') && !line.contains('\'') {
        return false;
    }
    if let Some(ac) = secret_prefilter()
        && !ac.is_match(line)
    {
        return false;
    }
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    let mut lit = String::new();
    for ch in line.chars() {
        if let Some(q) = in_quote {
            if escaped {
                lit.push(ch);
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                if literal_is_secret(&lit) {
                    return true;
                }
                lit.clear();
                in_quote = None;
            } else {
                lit.push(ch);
            }
        } else if ch == '"' || ch == '\'' {
            in_quote = Some(ch);
        }
    }
    false
}

fn literal_is_secret(lit: &str) -> bool {
    if lit.contains("-----BEGIN ") && lit.contains("PRIVATE KEY-----") {
        return true;
    }
    for prefix in SECRET_PREFIXES {
        let mut search_from = 0usize;
        while let Some(rel) = lit[search_from..].find(prefix) {
            let start = search_from + rel + prefix.len();
            let token_len = lit[start..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .count();
            if token_len >= 12 {
                return true;
            }
            search_from = start;
        }
    }
    false
}

pub(super) fn has_non_atomic_secret_write(line: &str) -> bool {
    if !line.contains('(') {
        return false;
    }
    let direct_write = line.contains("fs::write(")
        || line.contains("std::fs::write(")
        || line.contains("os.WriteFile(")
        || line.contains("writeFileSync(");
    if !direct_write {
        return false;
    }
    let lower = line.to_ascii_lowercase();
    [
        "secret",
        "token",
        "credential",
        "private_key",
        ".env",
        "waivers.json",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

pub(super) fn has_cryptic_error_literal(line: &str) -> bool {
    const CALLS: &[&str] = &[
        "bail!(",
        "anyhow!(",
        "Err(\"",
        "errors.New(\"",
        "fmt.Errorf(\"",
        "new Error(\"",
    ];
    if !line.contains('"') {
        return false;
    }
    if let Some(ac) = error_call_prefilter()
        && !ac.is_match(line)
    {
        return false;
    }
    for prefix in CALLS {
        if let Some(pos) = line.find(prefix) {
            let after = &line[pos + prefix.len()..];
            let lit_body = if prefix.ends_with('"') {
                after.split('"').next()
            } else if let Some(quoted) = after.trim_start().strip_prefix('"') {
                quoted.split('"').next()
            } else {
                None
            };
            if let Some(msg) = lit_body {
                let norm = msg.trim().trim_end_matches(['.', '!']).to_ascii_lowercase();
                if CRYPTIC_MESSAGES.contains(&norm.as_str()) {
                    return true;
                }
            }
        }
    }
    false
}

const GENERIC_HOME_USERS: &[&str] = &[
    "you",
    "user",
    "username",
    "yourname",
    "alice",
    "bob",
    "charlie",
    "dev",
    "developer",
    "runner",
    "ubuntu",
    "vscode",
    "codespace",
    "admin",
    "root",
    "guest",
    "example",
    "me",
    "myuser",
    "foo",
    "bar",
    "test",
    "tester",
    "ci",
    "build",
    "default",
    "public",
    "seluser",
    "sbrs",
    "appuser",
    "nonroot",
    "node",
    "checker",
];

/// Returns the first machine-specific hardcoded user home path (`/Users/<user>/`, `/home/<user>/`,
/// `C:\Users\<user>\`, or `C:/Users/<user>/`) on `line`, ignoring generic documentation placeholders.
pub(super) fn find_hardcoded_local_path(line: &str) -> Option<String> {
    if let Some(ac) = local_path_prefilter()
        && !ac.is_match(line)
    {
        return None;
    }
    let lower = line.to_ascii_lowercase();
    for (needle, sep) in [
        ("/users/", '/'),
        ("/home/", '/'),
        ("c:\\users\\", '\\'),
        ("c:/users/", '/'),
    ] {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(needle) {
            let abs = search_from + rel;
            let user_start = abs + needle.len();
            let rest = &line[user_start..];
            let Some(end_idx) = rest.find(sep) else {
                search_from = user_start;
                continue;
            };
            let username = &rest[..end_idx];
            if is_personal_home_segment(username) {
                let prefix = &line[abs..user_start];
                return Some(format!("{prefix}{username}{sep}"));
            }
            search_from = user_start + end_idx;
        }
    }
    None
}

fn is_personal_home_segment(segment: &str) -> bool {
    if segment.len() < 2 || segment.len() > 40 {
        return false;
    }
    if !segment
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return false;
    }
    if segment.chars().all(|c| c == '.') {
        return false;
    }
    let lower = segment.to_ascii_lowercase();
    !GENERIC_HOME_USERS.contains(&lower.as_str())
}

#[derive(Clone, Copy)]
pub(super) struct CoreFindingSpec<'a> {
    pub(super) rule_id: &'a str,
    pub(super) severity: Severity,
    pub(super) why: &'a str,
    pub(super) fix: &'a str,
}

pub(super) fn core_finding(
    spec: CoreFindingSpec<'_>,
    file: &ScannedFile,
    line: usize,
    what: String,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: spec.rule_id.to_string(),
        lang: file.lang,
        layer: Layer::StaticD0,
        severity: spec.severity,
        file: file.rel_path.clone(),
        line,
        what,
        why: spec.why.to_string(),
        fix: spec.fix.to_string(),
        snippet: snippet.to_string(),
    }
}

/// Returns `true` for machine-generated files (completion specs or explicit generator headers)
/// that should not trigger `CORE_LARGE_FILE` manual-splitting warnings.
pub(super) fn is_generated_artifact(rel_path: &str, lines: &[&str]) -> bool {
    if rel_path.starts_with("completions/")
        || rel_path.contains("/completions/")
        || rel_path.ends_with(".generated.ts")
        || rel_path.ends_with(".generated.rs")
        || rel_path.ends_with(".pb.go")
        || rel_path.ends_with(".pb.rs")
    {
        return true;
    }
    lines.iter().take(6).any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("auto-generated")
            || lower.contains("autogenerated")
            || lower.contains("@generated")
            || lower.contains("do not edit")
            || lower.contains("code generated by")
    })
}

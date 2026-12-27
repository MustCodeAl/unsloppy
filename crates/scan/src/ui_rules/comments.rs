//! Deterministic code-comment hygiene checks (`CORE_COMMENT_SLOP`):
//! flags decorative AI separator banners, redundant end-of-block markers, and empty placeholder comments
//! while preserving doc comments (`///`, `//!`), `// SAFETY:` proofs, and real intent notes.

use unsloppy_schema::types::Finding;

use crate::walker::ScannedFile;

use super::shared::ui_finding;

const EMPTY_COMMENT_LABELS: &[&str] = &[
    "main logic",
    "core logic",
    "business logic",
    "helper function",
    "helper functions",
    "todo: improve this",
    "todo: add more validation",
    "future improvements",
    "additional optimization can be added here",
    "note: this is important",
    "note: this is important.",
];

/// Scans comments in production source files for decorative banners, end markers, and empty labels.
pub(crate) fn scan_comment_slop(file: &ScannedFile, content: &str, findings: &mut Vec<Finding>) {
    let mut emitted = 0usize;
    for (idx, raw_line) in content.lines().enumerate() {
        if emitted >= 12 {
            break;
        }
        let line_no = idx + 1;
        let trimmed = raw_line.trim();

        // Skip rustdoc comments (`///`, `//!`) and JSDoc (`/**`).
        if trimmed.starts_with("///") || trimmed.starts_with("//!") || trimmed.starts_with("/**") {
            continue;
        }

        // Check closing-brace end markers (`} // end if`, `} // end for`, `} // end fn`).
        if let Some(after_brace) = trimmed.strip_prefix('}') {
            let tail = after_brace.trim();
            if let Some(comment) = tail.strip_prefix("//").map(str::trim)
                && is_end_marker(comment)
            {
                emitted += 1;
                findings.push(ui_finding(
                    "CORE_COMMENT_SLOP",
                    file,
                    line_no,
                    "Redundant closing-brace end marker comment (`} // end ...`).".to_string(),
                    "Closing braces already delimit blocks; mechanical `// end ...` markers add noise.",
                    "Remove the redundant end marker (or split overly long functions into smaller helpers).",
                    trimmed,
                ));
                continue;
            }
        }

        let comment_body = if let Some(rest) = trimmed.strip_prefix("//") {
            rest.trim()
        } else if let Some(rest) = trimmed
            .strip_prefix("/*")
            .and_then(|s| s.strip_suffix("*/"))
        {
            rest.trim()
        } else {
            continue;
        };

        if comment_body.is_empty() {
            continue;
        }

        if is_decorative_banner(comment_body) {
            emitted += 1;
            findings.push(ui_finding(
                "CORE_COMMENT_SLOP",
                file,
                line_no,
                "Decorative repeated-character comment banner (`// ========` / `// --------`)."
                    .to_string(),
                "ASCII banner headers add visual noise without carrying engineering constraints or invariants.",
                "Remove the decorative banner or replace it with a single concise sentence explaining why.",
                trimmed,
            ));
            continue;
        }

        let lower = comment_body.to_ascii_lowercase();
        if EMPTY_COMMENT_LABELS.contains(&lower.as_str()) {
            emitted += 1;
            findings.push(ui_finding(
                "CORE_COMMENT_SLOP",
                file,
                line_no,
                format!("Empty or vague placeholder comment (`// {comment_body}`)."),
                "Generic category labels and vague TODOs double reading load without naming an actionable invariant or task.",
                "Remove the filler comment or replace it with a concrete constraint or specific task.",
                trimmed,
            ));
        }
    }
}

fn is_decorative_banner(body: &str) -> bool {
    let repeated = |ch: char| body.chars().filter(|&c| c == ch).count() >= 8;
    let banner_chars =
        repeated('=') || repeated('-') || repeated('*') || repeated('#') || repeated('─');
    if !banner_chars {
        return false;
    }
    // Avoid flagging URLs or markdown tables with dashes.
    if body.contains("http://") || body.contains("https://") || body.contains('|') {
        return false;
    }
    // Must consist predominantly of separator runs or short banner title wrapped in separators.
    let non_sep_words = body
        .split_whitespace()
        .filter(|w| {
            !w.chars()
                .all(|c| matches!(c, '=' | '-' | '*' | '#' | '─' | '═'))
        })
        .count();
    non_sep_words <= 4
}

fn is_end_marker(comment: &str) -> bool {
    let lower = comment.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "end if"
            | "end else"
            | "end for"
            | "end while"
            | "end loop"
            | "end match"
            | "end switch"
            | "end fn"
            | "end function"
            | "end class"
            | "end impl"
            | "end mod"
            | "endif"
    ) || lower.starts_with("end of ")
}

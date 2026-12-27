//! Shared leaf helpers for native UI, accessibility, copywriting, and comment checks.

use unsloppy_schema::types::{Finding, Layer, Severity};

use crate::walker::ScannedFile;

const AI_COPY_PHRASES: &[&str] = &[
    "unlock the power",
    "elevate your",
    "revolutionizing",
    "game-changer",
    "next-generation",
    "in today's fast-paced",
    "marking a pivotal moment",
    "seamless experience",
    "i hope this helps",
    "let me know if you have any questions",
    "without further ado",
    "great question!",
];

const DECORATIVE_AI_EMOJIS: &[char] = &['🚀', '✨', '🔥', '💡', '⚡', '🎯', '🤖'];

/// Constructs a warning-level static D0 UI/copy/comment finding with a bounded snippet.
pub(crate) fn ui_finding(
    rule_id: &str,
    file: &ScannedFile,
    line: usize,
    what: String,
    why: &str,
    fix: &str,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: file.lang,
        layer: Layer::StaticD0,
        severity: Severity::Warning,
        file: file.rel_path.clone(),
        line: line.max(1),
        what,
        why: why.to_string(),
        fix: fix.to_string(),
        snippet: snippet.trim().chars().take(140).collect(),
    }
}

/// Returns the first matched AI cliché or chatbot artifact phrase in `text`, if any.
pub(super) fn find_ai_copy_phrase(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    AI_COPY_PHRASES
        .iter()
        .copied()
        .find(|phrase| lower.contains(phrase))
}

/// Returns the first matched decorative AI-default emoji in `text`, if any.
pub(super) fn find_decorative_emoji(text: &str) -> Option<char> {
    text.chars().find(|ch| DECORATIVE_AI_EMOJIS.contains(ch))
}

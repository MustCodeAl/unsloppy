//! Shared quick-fix types and proposal constructors for [`super::fixes`] and [`super::fixes_rules`].

use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};

/// Confidence tier of a proposed live code action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FixConfidence {
    /// Deterministic mechanical rewrite directly derived from AST or exact token match.
    High,
    /// Sound template rewrite that may require adjusting a message or target type name.
    Medium,
    /// Structural refactoring guidance where automatic text replacement would be unsafe.
    Advisory,
}

/// Concrete structured edit proposal emitted by `unsloppy_live_suggest_fix`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LiveFixProposal {
    /// Diagnostic rule ID addressed by this proposal.
    pub rule_id: String,
    /// Short code-action title displayed to agents and editors.
    pub title: String,
    /// Inclusive 1-based start line in the buffer.
    pub start_line: usize,
    /// Inclusive 1-based end line in the buffer.
    pub end_line: usize,
    /// Exact original line(s) matched in the buffer.
    pub old_text: String,
    /// Proposed replacement line(s) (empty string means delete line).
    pub new_text: String,
    /// Concise explanation of why this edit resolves the rule cleanly.
    pub rationale: String,
    /// Confidence tier (`high`, `medium`, or `advisory`).
    pub confidence: FixConfidence,
}

pub(crate) fn proposal_line(
    rule_id: &str,
    title: &str,
    line: usize,
    old_text: &str,
    new_text: String,
    rationale: &str,
    confidence: FixConfidence,
) -> LiveFixProposal {
    LiveFixProposal {
        rule_id: rule_id.to_string(),
        title: title.to_string(),
        start_line: line,
        end_line: line,
        old_text: old_text.to_string(),
        new_text,
        rationale: rationale.to_string(),
        confidence,
    }
}

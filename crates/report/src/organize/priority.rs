//! Actionable priority tier (`P0`..=`P3`) classification for audit findings.

use unsloppy_schema::types::{Finding, Layer, Severity};

/// Classifies a finding into an agent-actionable priority tier (`P0`..=`P3`).
///
/// Returns `(tier, rank, reason)` where lower `rank` means higher urgency.
#[must_use]
pub fn finding_priority(f: &Finding) -> (&'static str, u8, &'static str) {
    let id: &str = &f.rule_id;
    let is_security_or_unsound = id.starts_with("SEC_")
        || id.contains("UNSAFE")
        || id.contains("INJECTION")
        || id.contains("SECRET")
        || id.contains("EXPIRED_WAIVER")
        || f.layer == Layer::RuntimeD2;
    if is_security_or_unsound {
        return ("P0", 0, "security, safety, or expired-waiver blocker");
    }
    if f.severity == Severity::Error {
        return ("P1", 1, "blocks check/gate and risks runtime failure");
    }
    if is_structural_architecture_rule(id)
        || id.contains("TIME_IN_TEST")
        || id.contains("REPEATED_WORK")
        || id.contains("REPEATED_LOGIC")
        || id.contains("CLONE")
        || id.contains("DEAD")
        || id.contains("DUP")
        || (id.starts_with("DESLOP_PLEASE_") && !id.contains("FIXED_ALLOWED"))
        || (id.starts_with("DESLOPFY_") && !id.contains("STALE_BASELINE"))
        || (id.starts_with("TOKENSAVE_")
            && !id.contains("STALE_INDEX")
            && !id.contains("EMPTY_INDEX"))
        || id.starts_with("CLIPPY_")
    {
        return ("P2", 2, "architectural or maintainability warning");
    }
    ("P3", 3, "hygiene or cleanup warning")
}

/// Returns `true` when `rule_id` identifies an architectural or structural complexity rule.
#[must_use]
pub(crate) fn is_structural_architecture_rule(rule_id: &str) -> bool {
    rule_id.contains("TOO_LONG")
        || rule_id.contains("LONG_FILE")
        || rule_id.contains("WIDE_DIRECTORY")
        || rule_id.contains("FIELD_LEAK")
        || rule_id.contains("TANGLE")
        || rule_id.contains("CYCLE")
        || rule_id.contains("SHALLOW")
        || rule_id.contains("LAYER")
}

#[must_use]
pub(crate) fn is_debug_log_rule_id(rule_id: &str) -> bool {
    rule_id.contains("DBG") || rule_id.contains("CONSOLE")
}

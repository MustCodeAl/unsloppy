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
    if id.contains("TOO_LONG")
        || id.contains("LONG_FILE")
        || id.contains("CYCLE")
        || id.contains("TANGLE")
        || id.contains("FIELD_LEAK")
        || id.contains("WIDE_DIRECTORY")
        || id.contains("SHALLOW")
        || id.contains("TIME_IN_TEST")
        || id.contains("LAYER")
        || id.contains("CLONE")
        || id.contains("DEAD")
        || id.contains("DUP")
    {
        return ("P2", 2, "architectural or maintainability warning");
    }
    ("P3", 3, "hygiene or cleanup warning")
}

//! UTC timestamp formatting and `YYYY-MM-DD` expiry validation backed by `jiff`.

use jiff::Timestamp;
use jiff::civil::Date;

use crate::types::Waiver;

/// Result of checking a `YYYY-MM-DD` expiration date against today's UTC date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpiryCheck {
    /// Expiration date is today or in the future.
    Active,
    /// Expiration date is strictly in the past.
    Expired,
    /// Either date string is not a valid `YYYY-MM-DD` calendar date.
    InvalidDate,
}

#[cfg(test)]
pub(crate) fn format_unix_secs_utc(secs: u64) -> String {
    let signed = i64::try_from(secs).unwrap_or(0);
    Timestamp::from_second(signed)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .strftime("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

#[cfg(test)]
pub(crate) fn unix_secs_to_ymd(secs: u64) -> String {
    let signed = i64::try_from(secs).unwrap_or(0);
    Timestamp::from_second(signed)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .strftime("%Y-%m-%d")
        .to_string()
}

/// Current UTC timestamp as ISO-8601 `YYYY-MM-DDTHH:MM:SSZ`.
#[must_use]
pub fn now_utc_iso8601() -> String {
    Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// Current UTC calendar date as `YYYY-MM-DD`.
#[must_use]
pub fn today_ymd() -> String {
    Timestamp::now().strftime("%Y-%m-%d").to_string()
}

/// Returns `true` when `raw` is a valid strict `YYYY-MM-DD` calendar date.
#[must_use]
pub fn is_valid_ymd_date(raw: &str) -> bool {
    parse_strict_ymd(raw).is_some()
}

/// Checks whether `expires_on` is a valid `YYYY-MM-DD` date and whether `today_ymd > expires_on`.
#[must_use]
pub fn check_expiry(expires_on: &str, today_ymd: &str) -> ExpiryCheck {
    let (Some(exp), Some(today)) = (parse_strict_ymd(expires_on), parse_strict_ymd(today_ymd))
    else {
        return ExpiryCheck::InvalidDate;
    };
    if today > exp {
        ExpiryCheck::Expired
    } else {
        ExpiryCheck::Active
    }
}

/// Returns `true` when `waiver.expires_on` is set and strictly earlier than `today_ymd`.
#[must_use]
pub fn is_waiver_expired(waiver: &Waiver, today_ymd: &str) -> bool {
    waiver
        .expires_on
        .as_deref()
        .is_some_and(|exp| check_expiry(exp, today_ymd) == ExpiryCheck::Expired)
}

fn parse_strict_ymd(raw: &str) -> Option<Date> {
    let bytes = raw.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[0..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    raw.parse::<Date>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_formatting_and_expiry_checks() {
        assert_eq!(format_unix_secs_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_secs_utc(1_735_689_600), "2025-01-01T00:00:00Z");
        assert_eq!(unix_secs_to_ymd(1_735_689_600), "2025-01-01");
        assert_eq!(
            check_expiry("2026-01-01", "2026-01-01"),
            ExpiryCheck::Active
        );
        assert_eq!(
            check_expiry("2026-01-01", "2026-01-02"),
            ExpiryCheck::Expired
        );
        assert_eq!(
            check_expiry("2026-02-30", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("+026-01-01", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("2026-+1-01", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("2026-01-+1", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(check_expiry("2026-01-01", "bad"), ExpiryCheck::InvalidDate);
        assert_eq!(
            check_expiry("2026/01/01", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("2026-01/01", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("2026-00-01", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("2026-13-01", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("2026-01-00", "2026-01-02"),
            ExpiryCheck::InvalidDate
        );
        assert_eq!(
            check_expiry("2024-02-29", "2024-02-28"),
            ExpiryCheck::Active
        );
    }
}

//! Parses `cargo build --timings` HTML reports and correlates slow crates with `Cargo.lock` duplicates.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::Value;
use unsloppy_sys::run_command_bounded;

use crate::deps::analyze_cargo_lock;

/// Slow build unit extracted from `cargo-timing*.html`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimingUnit {
    /// Crate/package name.
    pub name: String,
    /// Build target mode (lib, bin, build-script, test).
    pub target: String,
    /// Total duration rounded to milliseconds.
    pub duration_ms: u64,
    /// True if this crate has multiple versions in `Cargo.lock`.
    pub is_duplicate_in_lock: bool,
}

/// Ranked report of the slowest compiled units.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TimingsReport {
    /// HTML timing file path parsed.
    pub source_file: String,
    /// Top slowest units sorted descending by `duration_ms`.
    pub slowest_units: Vec<TimingUnit>,
}

impl TimingsReport {
    /// Serializes this timing report into a typed JSON object.
    #[must_use]
    pub fn into_json_value(self) -> Value {
        unsloppy_sys::serialize_json_or_null(&self)
    }

    /// Formats a human-readable summary of the slowest build units.
    #[must_use]
    pub fn render_human(&self) -> String {
        let mut out = format!("=== Slowest Build Units ({}) ===\n", self.source_file);
        for u in &self.slowest_units {
            let dup_note = if u.is_duplicate_in_lock {
                " [DUPLICATE IN Cargo.lock]"
            } else {
                ""
            };
            let _ = writeln!(
                out,
                "  {:>6} ms  {:<28} ({}){dup_note}",
                u.duration_ms, u.name, u.target
            );
        }
        out
    }
}

/// Finds the latest `cargo-timing*.html` (honoring `CARGO_TARGET_DIR`) and parses slow units.
///
/// # Errors
/// Returns a self-explanatory message explaining how to generate timing HTML if none exists yet.
pub fn analyze_build_timings(
    root: &Path,
    explicit_file: Option<&Path>,
) -> Result<TimingsReport, String> {
    let html_path = match explicit_file {
        Some(p) => p.to_path_buf(),
        None => find_latest_timing_html(root).ok_or_else(|| {
            "No `cargo-timing*.html` report found under CARGO_TARGET_DIR/cargo-timings or target/cargo-timings. Run `cargo build --timings` first, then re-run `deslop timings`."
                .to_string()
        })?,
    };

    let raw = fs::read_to_string(&html_path).map_err(|err| {
        format!(
            "Could not read timing report '{}': {err}.",
            html_path.display()
        )
    })?;

    let duplicate_names: BTreeSet<String> =
        analyze_cargo_lock(root).map_or_default(|rep| rep.duplicate_crates.into_keys().collect());

    let mut units = parse_unit_data_from_html(&raw, &duplicate_names)?;
    units.sort_by_key(|a| std::cmp::Reverse(a.duration_ms));
    units.truncate(15);

    Ok(TimingsReport {
        source_file: html_path.display().to_string(),
        slowest_units: units,
    })
}

/// Parses Cargo's embedded `const UNIT_DATA = [...];` JSON array from timing HTML.
///
/// # Errors
/// Returns an error if `UNIT_DATA` is absent or invalid JSON.
pub fn parse_unit_data_from_html(
    html: &str,
    duplicate_names: &BTreeSet<String>,
) -> Result<Vec<TimingUnit>, String> {
    let marker = "const UNIT_DATA =";
    let start = html.find(marker).ok_or_else(|| {
        "Timing HTML does not contain `const UNIT_DATA = [...]`. Generate the report with a modern `cargo build --timings`."
            .to_string()
    })?;
    let after = html[start + marker.len()..].trim_start();
    let json_slice = extract_bracketed_json_array(after).ok_or_else(|| {
        "Could not locate closing `]` for `UNIT_DATA` in timing HTML.".to_string()
    })?;

    let parsed: Value = serde_json::from_str(json_slice)
        .map_err(|err| format!("Timing HTML `UNIT_DATA` JSON is malformed: {err}"))?;
    let arr = parsed
        .as_array()
        .ok_or_else(|| "`UNIT_DATA` in timing HTML is not a JSON array.".to_string())?;

    let mut out = Vec::new();
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let target = obj
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or("lib")
            .to_string();
        let secs = obj
            .get("duration")
            .and_then(Value::as_f64)
            .filter(|f| *f >= 0.0)
            .unwrap_or(0.0);
        let clamped_secs = secs.clamp(0.0, 86_400.0);
        let duration_ms = std::time::Duration::try_from_secs_f64(clamped_secs).map_or(0, |dur| {
            u64::try_from((dur.as_nanos() + 500_000) / 1_000_000).unwrap_or(86_400_000)
        });

        out.push(TimingUnit {
            is_duplicate_in_lock: duplicate_names.contains(&name),
            name,
            target,
            duration_ms,
        });
    }
    Ok(out)
}

fn extract_bracketed_json_array(text: &str) -> Option<&str> {
    if !text.starts_with('[') {
        return None;
    }
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (idx, ch) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_str {
            if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&text[..=idx]);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_latest_timing_html(root: &Path) -> Option<PathBuf> {
    let mut fast_dirs = Vec::with_capacity(2);
    if let Ok(env_dir) = std::env::var("CARGO_TARGET_DIR")
        && !env_dir.trim().is_empty()
    {
        fast_dirs.push(PathBuf::from(env_dir).join("cargo-timings"));
    }
    fast_dirs.push(root.join("target/cargo-timings"));

    if let Some(found) = newest_timing_html_in_dirs(&fast_dirs) {
        return Some(found);
    }

    let meta_target = cargo_target_directory(root)?;
    newest_timing_html_in_dirs(&[meta_target.join("cargo-timings")])
}

fn newest_timing_html_in_dirs(dirs: &[PathBuf]) -> Option<PathBuf> {
    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if !is_cargo_timing_html(&p) {
                continue;
            }
            let modified = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            if newest.as_ref().is_none_or(|(prev, _)| modified > *prev) {
                newest = Some((modified, p));
            }
        }
    }
    newest.map(|(_, path)| path)
}

/// Returns `true` when `path` is a `cargo-timing*.html` report file.
#[must_use]
pub fn is_cargo_timing_html(path: &Path) -> bool {
    path.file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.starts_with("cargo-timing") && n.ends_with(".html"))
}

fn cargo_target_directory(root: &Path) -> Option<PathBuf> {
    let out = run_command_bounded(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1"],
        root,
        4_000,
    )
    .ok()?;
    if out.exit_code != Some(0) || out.timed_out {
        return None;
    }
    let val: Value = serde_json::from_str(&out.stdout).ok()?;
    let target_dir = val
        .as_object()?
        .get("target_directory")
        .and_then(Value::as_str)?;
    Some(PathBuf::from(target_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unit_data_array_and_marks_duplicates() {
        let html = r#"<script>const UNIT_DATA = [{"name":"syn","target":"lib","duration":2.45},{"name":"core","target":"lib","duration":0.3}];</script>"#;
        let dups = BTreeSet::from(["syn".to_string()]);
        let units =
            parse_unit_data_from_html(html, &dups).expect("parse UNIT_DATA from timing HTML");
        assert_eq!(units.len(), 2);
        assert_eq!(units[0].name, "syn");
        assert_eq!(units[0].duration_ms, 2450);
        assert!(units[0].is_duplicate_in_lock);
        assert!(!units[1].is_duplicate_in_lock);
    }

    #[test]
    fn unit_duration_rounds_nearest_ms_and_clamps_extremes() {
        let html = r#"<script>const UNIT_DATA = [
            {"name":"neg","target":"lib","duration":-5.0},
            {"name":"half","target":"lib","duration":0.0005},
            {"name":"round","target":"lib","duration":1.2346},
            {"name":"huge","target":"lib","duration":999999.0}
        ];</script>"#;
        let units = parse_unit_data_from_html(html, &BTreeSet::new())
            .expect("parse boundary durations from timing HTML");
        assert_eq!(units.len(), 4);
        assert_eq!(units[0].duration_ms, 0);
        assert_eq!(units[1].duration_ms, 1);
        assert_eq!(units[2].duration_ms, 1235);
        assert_eq!(units[3].duration_ms, 86_400_000);
    }
}

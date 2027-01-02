//! Process-cached CLI capability probing (`--help` / `--version`) for external companion binaries.
//!
//! Lets companion adapters detect advertised flags (e.g. `--json`, `--ignore`, `--changed-since`)
//! and lint names dynamically so older and future releases degrade cleanly without hardcoded lists.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use unsloppy_sys::{binary_exists_on_path, probe_tool, run_command_bounded};

const CAPABILITY_PROBE_TIMEOUT_MS: u64 = 3_000;

/// Cached CLI capability summary parsed from a companion binary's `--help` and `--version` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CliCapabilities {
    version: Option<String>,
    help_text: String,
    help_available: bool,
}

impl CliCapabilities {
    /// Returns an unknown capability set that fails open for flag checks (used when help is unavailable).
    #[must_use]
    pub(crate) fn unknown() -> Self {
        Self {
            version: None,
            help_text: String::new(),
            help_available: false,
        }
    }

    /// Builds a capability summary directly from captured `--help` text (pure helper for tests and parsing).
    #[must_use]
    pub(crate) fn from_help_text(version: Option<String>, help_text: &str) -> Self {
        let lower = help_text.to_ascii_lowercase();
        let help_available = !lower.trim().is_empty();
        Self {
            version,
            help_text: lower,
            help_available,
        }
    }

    /// Returns the probed `--version` line, if one was requested and available.
    #[must_use]
    pub(crate) fn version(&self) -> Option<&str> {
        self.version.as_deref()
    }

    /// Returns `true` when help output was successfully captured from the binary.
    #[must_use]
    pub(crate) fn help_available(&self) -> bool {
        self.help_available
    }

    /// Returns `Some(true)` if `flag` is advertised in `--help`, `Some(false)` if `--help` was read
    /// and omitted it, or `None` if `--help` was unavailable.
    #[must_use]
    pub(crate) fn advertised_flag(&self, flag: &str) -> Option<bool> {
        if !self.help_available {
            return None;
        }
        Some(contains_ascii_token(&self.help_text, flag))
    }

    /// Returns `true` if `flag` is advertised in `--help`, or fails open (`true`) when help was unavailable.
    #[must_use]
    pub(crate) fn supports_flag(&self, flag: &str) -> bool {
        self.advertised_flag(flag).unwrap_or(true)
    }

    /// Returns `true` when `--help` was read and contains `token` as a word-bounded ASCII identifier.
    #[must_use]
    pub(crate) fn mentions_token(&self, token: &str) -> bool {
        self.help_available && contains_ascii_token(&self.help_text, token)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CapCacheKey {
    program: String,
    help_args: Vec<String>,
    version_arg: Option<String>,
    path_env: Option<OsString>,
}

static CAP_CACHE: OnceLock<Mutex<HashMap<CapCacheKey, CliCapabilities>>> = OnceLock::new();

fn cap_cache() -> &'static Mutex<HashMap<CapCacheKey, CliCapabilities>> {
    CAP_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Probes `program` with `help_args` (and optional `version_arg`), caching results in-process per `PATH`.
#[must_use]
pub(crate) fn probe_cli_capabilities(
    program: &str,
    help_args: &[&str],
    version_arg: Option<&str>,
    root: &Path,
) -> CliCapabilities {
    if !binary_exists_on_path(program) {
        return CliCapabilities::unknown();
    }
    let key = CapCacheKey {
        program: program.to_string(),
        help_args: help_args.iter().map(|arg| (*arg).to_string()).collect(),
        version_arg: version_arg.map(ToString::to_string),
        path_env: std::env::var_os("PATH"),
    };
    if let Ok(guard) = cap_cache().lock()
        && let Some(hit) = guard.get(&key)
    {
        return hit.clone();
    }

    let version = version_arg.and_then(|arg| probe_tool(program, arg, root));
    let caps = match run_command_bounded(program, help_args, root, CAPABILITY_PROBE_TIMEOUT_MS) {
        Ok(out) if !out.timed_out && out.exit_code == Some(0) => {
            let combined = if out.stderr.trim().is_empty() {
                out.stdout
            } else if out.stdout.trim().is_empty() {
                out.stderr
            } else {
                format!("{}\n{}", out.stdout, out.stderr)
            };
            CliCapabilities::from_help_text(version, &combined)
        }
        _ => CliCapabilities {
            version,
            help_text: String::new(),
            help_available: false,
        },
    };

    if let Ok(mut guard) = cap_cache().lock() {
        guard.insert(key, caps.clone());
    }
    caps
}

fn contains_ascii_token(haystack_lower: &str, raw_needle: &str) -> bool {
    let needle = raw_needle.trim().to_ascii_lowercase();
    if needle.is_empty() || !needle.is_ascii() {
        return false;
    }
    let bytes = haystack_lower.as_bytes();
    let mut offset = 0usize;
    while let Some(rel_idx) = haystack_lower
        .get(offset..)
        .and_then(|slice| slice.find(&needle))
    {
        let start = offset + rel_idx;
        let end = start + needle.len();
        let prev_ok = start == 0 || !is_token_byte(bytes[start - 1]);
        let next_ok = end == bytes.len() || !is_token_byte(bytes[end]);
        if prev_ok && next_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn is_token_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_exact_flags_without_prefix_collisions() {
        let help = "usage: tool [--json | --sarif] [--json-lines] [--no-color] [--target=<triple>] [--features <f>]";
        let caps = CliCapabilities::from_help_text(Some("tool 0.4.0".to_string()), help);
        assert!(caps.help_available());
        assert_eq!(caps.version(), Some("tool 0.4.0"));
        assert_eq!(caps.advertised_flag("--json"), Some(true));
        assert_eq!(caps.advertised_flag("--sarif"), Some(true));
        assert_eq!(caps.advertised_flag("--target"), Some(true));
        assert_eq!(caps.advertised_flag("--features"), Some(true));
        assert_eq!(caps.advertised_flag("--color"), Some(false));
        assert_eq!(caps.advertised_flag("--ignore"), Some(false));

        let no_plain_json = CliCapabilities::from_help_text(None, "usage: tool [--json-lines]");
        assert_eq!(no_plain_json.advertised_flag("--json"), Some(false));
        assert_eq!(no_plain_json.advertised_flag("--json-lines"), Some(true));
    }

    #[test]
    fn detects_word_bounded_lint_tokens_across_versions() {
        let v03 = CliCapabilities::from_help_text(
            Some("deslop-please 0.3.0".to_string()),
            "Runs the lints (module-cycle, tangle, time-in-test) [--ignore <lint>]",
        );
        assert!(v03.mentions_token("module-cycle"));
        assert!(v03.mentions_token("time-in-test"));
        assert!(!v03.mentions_token("repeated-work"));
        assert!(!v03.mentions_token("cycle"));

        let v05 = CliCapabilities::from_help_text(
            Some("deslop-please 0.5.0".to_string()),
            "Runs the lints (module-cycle, repeated-work, future-check) [--ignore <lint>]",
        );
        assert!(v05.mentions_token("repeated-work"));
        assert!(v05.mentions_token("future-check"));
        assert!(!v05.mentions_token("work"));
    }

    #[test]
    fn unknown_capabilities_fail_open_for_flags() {
        let unknown = CliCapabilities::unknown();
        assert!(!unknown.help_available());
        assert_eq!(unknown.advertised_flag("--json"), None);
        assert!(unknown.supports_flag("--json"));
        assert!(!unknown.mentions_token("module-cycle"));
    }
}

//! Idempotent `hk.pkl` generator and merger for `hk.jdx.dev` git hook integration.

use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use unsloppy_sys::atomic_write;

use crate::hooks_types::{HookAction, HookMode};

#[derive(Debug)]
struct HkIoError {
    action: &'static str,
    path: PathBuf,
    source: io::Error,
}

impl fmt::Display for HkIoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Failed {} hk hook config '{}': {}.",
            self.action,
            self.path.display(),
            self.source
        )
    }
}

impl Error for HkIoError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.source)
    }
}

impl From<HkIoError> for String {
    fn from(err: HkIoError) -> Self {
        err.to_string()
    }
}

/// Repository-relative path of the `hk` Pkl configuration file.
pub const HK_CONFIG_PATH: &str = "hk.pkl";

const HK_AMENDS_HEADER: &str =
    r#"amends "package://github.com/jdx/hk/releases/download/v2.20.0/hk@2.20.0#/Config.pkl""#;

const PRE_COMMIT_STEP_BLOCK: &str = r#"      ["unsloppy-check"] {
        glob = List(
          "**/*.rs",
          "**/*.go",
          "**/*.ts",
          "**/*.tsx",
          "**/*.js",
          "**/*.jsx",
          "**/*.html",
          "**/*.css",
          "**/Cargo.toml",
          "**/go.mod",
          "**/package.json"
        )
        batch = true
        check = "unsloppy check --changed --strict"
      }"#;

const PRE_PUSH_STEP_BLOCK: &str = r#"      ["unsloppy-gate"] {
        exclusive = true
        check = "unsloppy gate --phase post-build --strict"
      }"#;

/// Renders a fresh, valid `hk.pkl` wiring `unsloppy check` (`pre-commit`) and `unsloppy gate` (`pre-push`).
#[must_use]
pub fn render_default_hk_pkl() -> String {
    format!(
        "{HK_AMENDS_HEADER}\n\nhooks {{\n  [\"pre-commit\"] {{\n    steps {{\n{PRE_COMMIT_STEP_BLOCK}\n    }}\n  }}\n  [\"pre-push\"] {{\n    steps {{\n{PRE_PUSH_STEP_BLOCK}\n    }}\n  }}\n}}\n"
    )
}

/// Merges missing `unsloppy-check` (`pre-commit`) and `unsloppy-gate` (`pre-push`) steps into an
/// existing `hk.pkl` file while preserving existing `amends`, comments, and user steps idempotently.
#[must_use]
pub fn merge_hk_pkl(existing: &str) -> String {
    if existing.trim().is_empty() {
        return render_default_hk_pkl();
    }
    let has_pre_commit_step =
        existing.contains("[\"unsloppy-check\"]") || existing.contains("unsloppy check");
    let has_pre_push_step =
        existing.contains("[\"unsloppy-gate\"]") || existing.contains("unsloppy gate");
    if has_pre_commit_step && has_pre_push_step {
        return existing.to_string();
    }

    let mut out = existing.to_string();
    if !has_pre_commit_step {
        out = inject_hook_step(&out, "pre-commit", PRE_COMMIT_STEP_BLOCK);
    }
    if !has_pre_push_step {
        out = inject_hook_step(&out, "pre-push", PRE_PUSH_STEP_BLOCK);
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn inject_hook_step(source: &str, hook_name: &str, step_block: &str) -> String {
    let hook_key = format!("[\"{hook_name}\"]");
    if let Some(hook_pos) = source.find(&hook_key)
        && let Some(hook_open) = find_char_after(source, hook_pos, '{')
        && let Some(hook_close) = find_matching_brace(source, hook_open)
    {
        let hook_body = &source[hook_open + 1..hook_close];
        if let Some(steps_rel) = hook_body.find("steps")
            && let Some(steps_open) = find_char_after(source, hook_open + 1 + steps_rel, '{')
            && let Some(steps_close) = find_matching_brace(source, steps_open)
        {
            return insert_before(source, steps_close, &format!("{step_block}\n    "));
        }
        let steps_block = format!("    steps {{\n{step_block}\n    }}\n  ");
        return insert_before(source, hook_close, &steps_block);
    }

    let full_hook = format!("  [\"{hook_name}\"] {{\n    steps {{\n{step_block}\n    }}\n  }}\n");
    if let Some(hooks_pos) = source.find("hooks")
        && let Some(hooks_open) = find_char_after(source, hooks_pos, '{')
        && let Some(hooks_close) = find_matching_brace(source, hooks_open)
    {
        return insert_before(source, hooks_close, &full_hook);
    }

    let sep = if source.ends_with('\n') { "\n" } else { "\n\n" };
    format!("{source}{sep}hooks {{\n{full_hook}}}\n")
}

fn find_char_after(source: &str, start: usize, needle: char) -> Option<usize> {
    source
        .get(start..)?
        .find(needle)
        .map(|offset| start + offset)
}

fn find_matching_brace(source: &str, open_idx: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (rel_idx, ch) in source.get(open_idx..)?.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(open_idx + rel_idx);
                }
            }
            _ => {}
        }
    }
    None
}

fn insert_before(source: &str, idx: usize, snippet: &str) -> String {
    let prefix = &source[..idx];
    let suffix = &source[idx..];
    let lead = if prefix.ends_with('\n') { "" } else { "\n" };
    format!("{prefix}{lead}{snippet}{suffix}")
}

/// Installs, merges, previews, or drift-checks `hk.pkl` under `root`.
///
/// # Errors
/// Returns a clear error if reading an existing `hk.pkl` or writing atomically fails.
pub(crate) fn install_hk_hooks(root: &Path, mode: HookMode) -> Result<HookAction, String> {
    install_hk_hooks_inner(root, mode).map_err(String::from)
}

fn install_hk_hooks_inner(root: &Path, mode: HookMode) -> Result<HookAction, HkIoError> {
    let full = root.join(HK_CONFIG_PATH);
    let existed = full.is_file();
    let existing_raw = if existed {
        match fs::read_to_string(&full) {
            Ok(raw) => Some(raw),
            Err(source) => {
                return Err(HkIoError {
                    action: "reading existing",
                    path: full,
                    source,
                });
            }
        }
    } else {
        None
    };

    let desired = match existing_raw.as_deref() {
        Some(raw) => merge_hk_pkl(raw),
        None => render_default_hk_pkl(),
    };

    let detail = "pre-commit (batch + glob) -> unsloppy check --changed --strict; pre-push -> unsloppy gate --phase post-build --strict";

    if existing_raw.as_deref() == Some(desired.as_str()) {
        return Ok(HookAction {
            provider: "hk".to_string(),
            path: HK_CONFIG_PATH.to_string(),
            status: "unchanged".to_string(),
            detail: detail.to_string(),
        });
    }

    match mode {
        HookMode::DryRun => Ok(HookAction {
            provider: "hk".to_string(),
            path: HK_CONFIG_PATH.to_string(),
            status: "planned".to_string(),
            detail: detail.to_string(),
        }),
        HookMode::Check => Ok(HookAction {
            provider: "hk".to_string(),
            path: HK_CONFIG_PATH.to_string(),
            status: "drift".to_string(),
            detail: format!("hk.pkl missing or out of sync ({detail})"),
        }),
        HookMode::Apply => {
            if let Err(source) = atomic_write(&full, desired.as_bytes()) {
                return Err(HkIoError {
                    action: "writing",
                    path: full,
                    source,
                });
            }
            Ok(HookAction {
                provider: "hk".to_string(),
                path: HK_CONFIG_PATH.to_string(),
                status: if existed { "updated" } else { "created" }.to_string(),
                detail: detail.to_string(),
            })
        }
    }
}

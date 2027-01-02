//! Shared hook installation types for [`crate::hooks`] and [`crate::hooks_hk`].

use serde::Serialize;
use serde_json::Value;

/// Target client(s) for verification hook installation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookProvider {
    /// Claude Code (`.claude/settings.json`).
    Claude,
    /// OpenAI Codex (`.codex/hooks.json`).
    Codex,
    /// Cursor IDE (`.cursor/hooks.json`).
    Cursor,
    /// Google Antigravity (`.agents/hooks.json`).
    Antigravity,
    /// Git pre-commit hook (`.git/hooks/pre-commit`) and/or `hk.pkl` per [`HooksBackend`].
    Git,
    /// First-class `hk` (`hk.jdx.dev`) Pkl hook configuration (`hk.pkl`).
    Hk,
    /// Install hooks for every supported client (`claude`, `codex`, `cursor`, `antigravity`, plus selected git backend).
    All,
}

impl HookProvider {
    /// Parses a CLI or MCP provider identifier (`claude`, `codex`, `cursor`, `antigravity`, `git`, `hk`, `all`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" => Some(Self::Claude),
            "codex" => Some(Self::Codex),
            "cursor" => Some(Self::Cursor),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "git" => Some(Self::Git),
            "hk" => Some(Self::Hk),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    /// Returns the canonical lowercase slug for this provider.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Antigravity => "antigravity",
            Self::Git => "git",
            Self::Hk => "hk",
            Self::All => "all",
        }
    }
}

/// Repository git hook backend selected for `unsloppy hooks install --backend <git|hk|both>`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HooksBackend {
    /// Standard `.git/hooks/pre-commit` shell script.
    #[default]
    Git,
    /// First-class `hk.pkl` (`hk.jdx.dev`) configuration.
    Hk,
    /// Install both `.git/hooks/pre-commit` and `hk.pkl`.
    Both,
}

impl HooksBackend {
    /// Parses a backend slug (`git`, `hk`, or `both`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "git" => Some(Self::Git),
            "hk" => Some(Self::Hk),
            "both" => Some(Self::Both),
            _ => None,
        }
    }

    /// Returns the canonical lowercase slug for this backend.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Hk => "hk",
            Self::Both => "both",
        }
    }
}

/// Whether `install_hooks` previews planned changes, verifies sync read-only, or writes atomically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookMode {
    /// Preview hook changes without touching disk.
    DryRun,
    /// Verify hook files are already up to date without touching disk (marks drift in report).
    Check,
    /// Atomically write/merge hook configurations.
    Apply,
}

/// Action taken (or planned) for a single client hook file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HookAction {
    /// Target client identifier.
    pub provider: String,
    /// Repository-relative path to the hook configuration file.
    pub path: String,
    /// Outcome status: `created`, `updated`, `unchanged`, `planned`, `drift`, or `skipped`.
    pub status: String,
    /// Human-readable description of the hook wiring.
    pub detail: String,
}

/// Structured report returned by `install_hooks` and `install_hooks_with_backend`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HookInstallReport {
    /// True when no files were written to disk (`DryRun` or `Check`).
    pub dry_run: bool,
    /// True when all targeted hook files are already installed and up to date.
    pub in_sync: bool,
    /// Active git hooks backend (`git`, `hk`, or `both`).
    pub backend: String,
    /// Per-provider hook actions.
    pub actions: Vec<HookAction>,
}

impl HookInstallReport {
    /// Serializes this report into a JSON value for CLI and MCP responses.
    #[must_use]
    pub fn to_json_value(&self) -> Value {
        unsloppy_sys::serialize_json_or_null(self)
    }

    /// Renders a concise human-readable summary of installed, verified, or planned hooks.
    #[must_use]
    pub fn render_human(&self) -> String {
        let mut out = if self.dry_run {
            "=== unsloppy hooks (dry-run / check preview) ===\n".to_string()
        } else {
            "=== unsloppy hooks installed ===\n".to_string()
        };
        for action in &self.actions {
            out.push_str(&format!(
                "  [{:<9}] {:<12} {} - {}\n",
                action.status, action.provider, action.path, action.detail
            ));
        }
        out
    }
}

//! Typed `rmcp::schemars::JsonSchema` input and output schemas for the 5 live diagnostic MCP tools.

use rmcp::schemars::{self, JsonSchema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Virtual document lifecycle action for `unsloppy_live_check_buffer`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BufferOverlayAction {
    /// Register an unsaved buffer as an active overlay and evaluate it.
    Open,
    /// Update (or open) an unsaved buffer overlay in memory without touching disk (default).
    #[default]
    Change,
    /// Evaluate buffer and mark its state synchronized with disk (removes dirty overlay flag).
    Save,
    /// Remove the virtual overlay so subsequent queries read the on-disk file again.
    Close,
}

impl BufferOverlayAction {
    /// Parses an action string (`open`, `change`, `save`, `close`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "open" => Some(Self::Open),
            "change" | "update" => Some(Self::Change),
            "save" => Some(Self::Save),
            "close" => Some(Self::Close),
            _ => None,
        }
    }
}

/// Control action for `unsloppy_live_watch`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LiveWatchAction {
    /// Start (or restart) the background debounced workspace watcher.
    Start,
    /// Stop the active background watcher cleanly.
    Stop,
    /// Trigger an immediate incremental workspace refresh and return status.
    Refresh,
    /// Inspect current watcher state, warm cache stats, and dirty overlays (default).
    #[default]
    Status,
}

impl LiveWatchAction {
    /// Parses a watcher action (`start`, `stop`, `refresh`, `status`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "start" => Some(Self::Start),
            "stop" => Some(Self::Stop),
            "refresh" => Some(Self::Refresh),
            "status" => Some(Self::Status),
            _ => None,
        }
    }
}

/// Parameters for `unsloppy_live_check_buffer`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct LiveCheckBufferParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Repository-relative path of the draft buffer (e.g. `src/lib.rs`).
    pub path: String,
    /// Full in-memory UTF-8 text of the unsaved draft buffer (evaluated without writing to disk).
    pub content: String,
    /// Optional 1-based cursor line to highlight diagnostics directly under the cursor.
    pub cursor_line: Option<usize>,
    /// Attach AST-backed structured quick-fix proposals (default: false).
    #[serde(default)]
    pub include_fixes: bool,
    /// Overlay lifecycle action: `open`, `change` (default), `save`, or `close`.
    pub action: Option<String>,
}

/// Parameters for `unsloppy_live_diagnostics`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct LiveDiagnosticsParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Optional repository-relative path filter (exact match or substring).
    pub path: Option<String>,
    /// Optional inclusive 1-based starting line filter.
    pub line_start: Option<usize>,
    /// Optional inclusive 1-based ending line filter.
    pub line_end: Option<usize>,
    /// Optional severity filter (`error` or `warning`).
    pub severity: Option<String>,
    /// Optional exact rule ID filter (case-insensitive).
    pub rule_id: Option<String>,
    /// Return only diagnostics for dirty overlays and uncommitted git-changed files (default: false).
    #[serde(default)]
    pub changed_only: bool,
    /// Maximum diagnostics returned (default: 100).
    pub max_diagnostics: Option<usize>,
}

/// Parameters for `unsloppy_live_suggest_fix`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct LiveSuggestFixParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Repository-relative path of the file to inspect (e.g. `src/lib.rs`).
    pub path: String,
    /// Optional 1-based line number to narrow fix proposals.
    pub line: Option<usize>,
    /// Optional unsaved buffer content to inspect in memory without reading disk.
    pub content: Option<String>,
    /// Optional exact rule ID filter (case-insensitive).
    pub rule_id: Option<String>,
}

/// Parameters for `unsloppy_live_hover_rule`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct LiveHoverRuleParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Repository-relative path of the file at the cursor.
    pub path: String,
    /// 1-based cursor line number.
    pub line: usize,
    /// Optional unsaved draft buffer content to inspect in memory without reading disk.
    pub content: Option<String>,
}

/// Parameters for `unsloppy_live_watch`.
#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
pub struct LiveWatchParams {
    /// Repository directory path (default: '.').
    pub cwd: Option<String>,
    /// Watcher control action: `start`, `stop`, `refresh`, or `status` (default: `status`).
    pub action: Option<String>,
    /// Debounced poll interval in milliseconds when starting the watcher (default: 500, clamped 100..=30000).
    pub poll_interval_ms: Option<u64>,
}

/// Output schema for `unsloppy_live_check_buffer`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveCheckBufferOutputSchema {
    pub path: String,
    pub overlay_active: bool,
    pub cache_hit: bool,
    pub elapsed_ms: u64,
    pub errors: usize,
    pub warnings: usize,
    pub diagnostics: Vec<Value>,
    pub cursor_diagnostics: Vec<Value>,
    pub delta: Map<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixes: Option<Vec<Value>>,
}

/// Output schema for `unsloppy_live_diagnostics`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveDiagnosticsOutputSchema {
    pub total_diagnostics: usize,
    pub shown_diagnostics: usize,
    pub errors: usize,
    pub warnings: usize,
    pub cache_hits: u64,
    pub reparsed_files: u64,
    pub dirty_overlays: Vec<String>,
    pub elapsed_ms: u64,
    pub diagnostics: Vec<Value>,
}

/// Output schema for `unsloppy_live_suggest_fix`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveSuggestFixOutputSchema {
    pub path: String,
    pub total_proposals: usize,
    pub proposals: Vec<Value>,
}

/// Output schema for `unsloppy_live_hover_rule`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveHoverRuleOutputSchema {
    pub path: String,
    pub line: usize,
    pub active_diagnostics: Vec<Value>,
    pub policy: Map<String, Value>,
    pub guidance: Vec<String>,
}

/// Output schema for `unsloppy_live_watch`.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LiveWatchOutputSchema {
    pub watching: bool,
    pub root: String,
    pub poll_interval_ms: u64,
    pub watched_files: usize,
    pub warm_cache_entries: usize,
    pub dirty_overlays: Vec<String>,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub cache_hit_ratio: f64,
    pub total_errors: usize,
    pub total_warnings: usize,
    pub last_refresh_ms: u64,
    pub subscribed_resources: Vec<String>,
}

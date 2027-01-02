//! Stateful, incremental live diagnostic workspace for `unsloppy-mcp`.
//!
//! Provides LSP/rust-analyzer-style virtual document overlays, content-hash incremental
//! single-file AST + D0 caching, structured quick-fix proposals, cursor hover rules,
//! a debounced background workspace watcher, and live MCP resources (`unsloppy://live/*`).

pub mod analyzer;
pub mod fixes;
mod fixes_ast;
mod fixes_rules;
mod fixes_types;
pub mod params;
pub(crate) mod server_tools;
pub mod state;
mod state_refresh;
mod state_resources;
pub mod tools;
mod tools_hover;
pub mod watcher;

pub use state::{LIVE_DIAGNOSTICS_URI_PREFIX, LIVE_SUMMARY_URI, LiveWorkspace};
pub use watcher::LiveWatcherController;

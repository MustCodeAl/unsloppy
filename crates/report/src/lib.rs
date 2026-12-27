//! Honest verification receipts, regression diffing, and self-explanatory output formatters.

pub mod batch_hints;
pub mod batch_script;
pub mod builder;
mod codec;
pub mod concurrency;
pub mod diff;
pub mod organize;
pub mod render;
mod render_agent;
mod render_batch;
mod render_formats;
mod render_human;
mod render_human_helpers;
pub mod render_opts;
mod render_verbose;
mod sarif;

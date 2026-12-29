//! Symlink-safe atomic writes, path normalization, terminal sanitization, styling, and bounded subprocesses.

mod exec;
mod fs;
mod style;

pub use crate::exec::{
    CommandOutput, binary_exists_on_path, probe_system_tool, probe_tool, resolve_binary_on_path,
    run_command_bounded, run_command_bounded_env,
};
pub use crate::fs::{atomic_write, normalize_rel_path, sanitize_terminal_text};
pub use crate::style::{ColorChoice, OutputStream, Style, Tone, set_color_choice, write_stream};

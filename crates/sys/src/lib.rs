//! Symlink-safe atomic writes, path normalization, terminal sanitization, styling, and bounded subprocesses.

mod exec;
mod fs;
pub mod style;

pub use crate::exec::{
    CommandOutput, binary_exists_on_path, probe_system_tool, probe_tool, run_command_bounded,
    run_command_bounded_env,
};
pub use crate::fs::{atomic_write, normalize_rel_path, sanitize_terminal_text};
pub use crate::style::{
    ColorChoice, Style, Tone, active_color_choice, set_color_choice, write_stderr, write_stdout,
};

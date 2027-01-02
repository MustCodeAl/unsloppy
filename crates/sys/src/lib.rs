//! Symlink-safe atomic writes, path normalization, terminal sanitization, styling, and bounded subprocesses.

mod exec;
mod fs;
mod style;
mod style_caps;

pub use crate::exec::{
    CommandOutput, ToolProbe, binary_exists_on_path, probe_system_tool, probe_system_tool_status,
    probe_tool, probe_tool_status, resolve_binary_on_path, run_command_bounded,
    run_command_bounded_env,
};
pub use crate::fs::{
    atomic_write, is_ascii_ident_byte, normalize_rel_path, read_cargo_manifest,
    sanitize_terminal_text, serialize_json_or_null,
};
pub use crate::style::{ColorChoice, OutputStream, Style, Tone, set_color_choice, write_stream};
pub use crate::style_caps::{
    ColorLevel, StreamTty, TerminalCaps, ansi256_to_ansi16, downgrade_color, downgrade_style,
    rgb_to_ansi16, rgb_to_ansi256,
};

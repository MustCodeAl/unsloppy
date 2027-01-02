//! Broken-pipe-safe stdout/stderr writers routed through `anstream` and `jdx-err`.

use std::borrow::Cow;
use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicU8, Ordering};

use jdx_err::{ColorChoice, Diagnostic, Mode, RenderLimits, Renderer, UnicodeChoice};
use unsloppy_sys::{OutputStream, write_stream};

/// Whether rendered CLI diagnostics emit terminal ANSI styling or plain ASCII.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiagColorPolicy {
    Colored,
    Plain,
}

static DIAG_COLOR: AtomicU8 = AtomicU8::new(0);

pub(crate) fn set_diag_color_policy(policy: DiagColorPolicy) {
    let encoded = match policy {
        DiagColorPolicy::Plain => 0,
        DiagColorPolicy::Colored => 1,
    };
    DIAG_COLOR.store(encoded, Ordering::Relaxed);
}

fn current_diag_color_policy() -> DiagColorPolicy {
    if DIAG_COLOR.load(Ordering::Relaxed) == 1 {
        DiagColorPolicy::Colored
    } else {
        DiagColorPolicy::Plain
    }
}

/// Structured CLI diagnostic carrying a headline message and optional actionable help text.
#[derive(Debug)]
pub(crate) struct CliDiagnostic {
    message: String,
    help: Option<String>,
}

impl CliDiagnostic {
    pub(crate) fn with_help(message: impl Into<String>, help: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            help: Some(help.into()),
        }
    }
}

impl fmt::Display for CliDiagnostic {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl Error for CliDiagnostic {}

impl Diagnostic for CliDiagnostic {
    fn code(&self) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed("unsloppy::cli"))
    }

    fn help(&self) -> Option<Cow<'_, str>> {
        self.help.as_deref().map(Cow::Borrowed)
    }
}

fn render_diagnostic(diag: &CliDiagnostic, policy: DiagColorPolicy) -> String {
    let (color, unicode, escape_control_chars) = match policy {
        DiagColorPolicy::Colored => (ColorChoice::Always, UnicodeChoice::Always, false),
        DiagColorPolicy::Plain => (ColorChoice::Never, UnicodeChoice::Never, true),
    };
    let mut rendered = Renderer::new()
        .mode(Mode::Friendly)
        .color(color)
        .unicode(unicode)
        .hyperlinks(false)
        .limits(RenderLimits {
            escape_control_chars,
            ..RenderLimits::default()
        })
        .render_diagnostic(diag);
    if !rendered.ends_with('\n') {
        rendered.push('\n');
    }
    rendered
}

pub(crate) fn write_out(text: &str) {
    if let Err(err) = write_stream(OutputStream::Stdout, text)
        && write_stream(
            OutputStream::Stderr,
            &format!("unsloppy: stdout write failed: {err}\n"),
        )
        .is_err()
    {
        // Stderr is unavailable while reporting a stdout write failure.
    }
}

pub(crate) fn write_err(text: &str) {
    if write_stream(OutputStream::Stderr, text).is_err() {
        std::process::exit(1);
    }
}

/// Writes a formatted `jdx-err` diagnostic to stderr via `anstream`.
pub(crate) fn write_diag_err(err: &CliDiagnostic) {
    let rendered = render_diagnostic(err, current_diag_color_policy());
    write_err(&rendered);
}

/// Builds a `jdx-err` diagnostic with an actionable help line and writes it to stderr.
pub(crate) fn write_diag_suggestion(message: impl Into<String>, suggestion: impl Into<String>) {
    let diag = CliDiagnostic::with_help(message, suggestion);
    write_diag_err(&diag);
}

/// Writes pretty-printed JSON when `output` is `CliOutput::Json`, or plain `text` otherwise.
pub(crate) fn write_json_or_text(
    output: crate::args::CliOutput,
    json_payload: &serde_json::Value,
    text: &str,
) {
    if output == crate::args::CliOutput::Json {
        write_out(&format!("{json_payload:#}\n"));
    } else {
        write_out(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_diagnostic_contains_message_and_help_without_ansi() {
        let diag = CliDiagnostic::with_help(
            "Could not read receipt '.unsloppy/receipt.json'",
            "Run `unsloppy gate --receipt` first.",
        );
        let rendered = render_diagnostic(&diag, DiagColorPolicy::Plain);
        assert!(
            !rendered.contains('\u{1b}'),
            "expected zero ANSI escape codes, got: {rendered:?}"
        );
        assert!(rendered.contains("Could not read receipt"));
        assert!(rendered.contains("unsloppy gate --receipt"));
    }
}

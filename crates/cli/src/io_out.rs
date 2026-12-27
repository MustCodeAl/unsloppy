//! Broken-pipe-safe stdout/stderr writers routed through `anstream` and `color-eyre`.

use color_eyre::Section as _;
use color_eyre::eyre::{Report, eyre};
use unsloppy_sys::{OutputStream, write_stream};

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

/// Writes a formatted `color-eyre` error report to stderr via `anstream`.
pub(crate) fn write_eyre_err(err: &Report) {
    write_err(&format!("Error:{err:?}\n"));
}

/// Builds a `color-eyre` report with an actionable suggestion section and writes it to stderr.
pub(crate) fn write_eyre_suggestion(message: impl Into<String>, suggestion: impl Into<String>) {
    let report = eyre!("{}", message.into()).suggestion(suggestion.into());
    write_eyre_err(&report);
}

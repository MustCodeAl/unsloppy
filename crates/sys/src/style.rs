//! Terminal-native ANSI styling powered by `anstyle` and `anstream`.
//!
//! Uses only standard 16-color ANSI palette tones (never hardcoded RGB/hex values) so colors
//! naturally inherit the user's terminal theme (light or dark). All CLI stdout/stderr writes
//! and global color state delegate directly to `anstream` (`ColorChoice::global`,
//! `ColorChoice::write_global`, and `anstream::AutoStream`), which natively handles
//! `--color auto|always|never`, `NO_COLOR`, `CLICOLOR`, `CLICOLOR_FORCE`, `TERM=dumb`, and TTYs.

use std::fmt::Write as _;
use std::io::{self, Write as _};

use anstyle::{AnsiColor, Color as AnstyleColor, Style as AnstyleStyle};

/// User-selectable terminal color policy (`--color auto|always|never`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColorChoice {
    /// Emit ANSI colors only when writing to a color-capable TTY (respecting `NO_COLOR`/`CLICOLOR`).
    #[default]
    Auto,
    /// Always emit standard ANSI color codes.
    Always,
    /// Never emit ANSI escape codes (strip any ANSI sequences before writing).
    Never,
}

impl ColorChoice {
    /// Parses a CLI `--color` option (`auto`, `always`, `never`).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "always" => Some(Self::Always),
            "never" => Some(Self::Never),
            _ => None,
        }
    }

    /// Canonical lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Never => "never",
        }
    }

    /// Converts this policy into an `anstream::ColorChoice`.
    #[must_use]
    pub const fn to_anstream(self) -> anstream::ColorChoice {
        match self {
            Self::Auto => anstream::ColorChoice::Auto,
            Self::Always => anstream::ColorChoice::Always,
            Self::Never => anstream::ColorChoice::Never,
        }
    }

    /// Converts an `anstream::ColorChoice` into [`ColorChoice`].
    #[must_use]
    pub const fn from_anstream(choice: anstream::ColorChoice) -> Self {
        match choice {
            anstream::ColorChoice::Auto => Self::Auto,
            anstream::ColorChoice::Always | anstream::ColorChoice::AlwaysAnsi => Self::Always,
            anstream::ColorChoice::Never => Self::Never,
        }
    }
}

/// Sets the process-wide terminal color policy managed by `anstream`.
pub fn set_color_choice(choice: ColorChoice) {
    choice.to_anstream().write_global();
}

/// Returns the active process-wide terminal color policy managed by `anstream`.
#[must_use]
pub fn active_color_choice() -> ColorChoice {
    ColorChoice::from_anstream(anstream::ColorChoice::global())
}

/// Writes `text` to standard output through `anstream::stdout()`, automatically stripping ANSI
/// escape codes when piped, when `NO_COLOR` is set, or when `--color never` is active.
///
/// Broken-pipe (`EPIPE`) errors are treated as clean termination (`Ok(())`).
///
/// # Errors
/// Returns any non-`BrokenPipe` I/O error raised while writing to standard output.
pub fn write_stdout(text: &str) -> io::Result<()> {
    let mut stream = anstream::stdout().lock();
    match stream.write_all(text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(err),
    }
}

/// Writes `text` to standard error through `anstream::stderr()`, honoring the active global color choice.
///
/// Broken-pipe (`EPIPE`) errors are treated as clean termination (`Ok(())`).
///
/// # Errors
/// Returns any non-`BrokenPipe` I/O error raised while writing to standard error.
pub fn write_stderr(text: &str) -> io::Result<()> {
    let mut stream = anstream::stderr().lock();
    match stream.write_all(text.as_bytes()) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(err) => Err(err),
    }
}

/// Standard terminal-native ANSI emphasis/color tones and high-contrast badge pills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Bold,
    Dim,
    Red,
    RedBold,
    BrightRedBold,
    Green,
    GreenBold,
    BrightGreenBold,
    Yellow,
    YellowBold,
    BrightYellowBold,
    Blue,
    BlueBold,
    BrightBlueBold,
    Magenta,
    MagentaBold,
    BrightMagenta,
    BrightMagentaBold,
    Cyan,
    CyanBold,
    BrightCyan,
    BrightCyanBold,
    WhiteBold,
    ErrorPill,
    WarnPill,
    PassPill,
    InfoPill,
    AccentPill,
}

impl Tone {
    const fn anstyle(self) -> AnstyleStyle {
        match self {
            Self::Bold => AnstyleStyle::new().bold(),
            Self::Dim => AnstyleStyle::new().dimmed(),
            Self::Red => AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::Red))),
            Self::RedBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Red)))
                .bold(),
            Self::BrightRedBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightRed)))
                .bold(),
            Self::Green => AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::Green))),
            Self::GreenBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Green)))
                .bold(),
            Self::BrightGreenBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightGreen)))
                .bold(),
            Self::Yellow => {
                AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::Yellow)))
            }
            Self::YellowBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Yellow)))
                .bold(),
            Self::BrightYellowBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightYellow)))
                .bold(),
            Self::Blue => AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::Blue))),
            Self::BlueBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Blue)))
                .bold(),
            Self::BrightBlueBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightBlue)))
                .bold(),
            Self::Magenta => {
                AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::Magenta)))
            }
            Self::MagentaBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Magenta)))
                .bold(),
            Self::BrightMagenta => {
                AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightMagenta)))
            }
            Self::BrightMagentaBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightMagenta)))
                .bold(),
            Self::Cyan => AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::Cyan))),
            Self::CyanBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Cyan)))
                .bold(),
            Self::BrightCyan => {
                AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightCyan)))
            }
            Self::BrightCyanBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightCyan)))
                .bold(),
            Self::WhiteBold => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightWhite)))
                .bold(),
            Self::ErrorPill => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightWhite)))
                .bg_color(Some(AnstyleColor::Ansi(AnsiColor::Red)))
                .bold(),
            Self::WarnPill => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Black)))
                .bg_color(Some(AnstyleColor::Ansi(AnsiColor::Yellow)))
                .bold(),
            Self::PassPill => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Black)))
                .bg_color(Some(AnstyleColor::Ansi(AnsiColor::Green)))
                .bold(),
            Self::InfoPill => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::Black)))
                .bg_color(Some(AnstyleColor::Ansi(AnsiColor::Cyan)))
                .bold(),
            Self::AccentPill => AnstyleStyle::new()
                .fg_color(Some(AnstyleColor::Ansi(AnsiColor::BrightWhite)))
                .bg_color(Some(AnstyleColor::Ansi(AnsiColor::Magenta)))
                .bold(),
        }
    }
}

/// Lightweight ANSI styling helper bound to `anstream::AutoStream`'s color detection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    enabled: bool,
}

impl Style {
    /// Detects whether stdout should emit standard ANSI styling using `anstream::AutoStream::choice`.
    #[must_use]
    pub fn stdout() -> Self {
        let choice = anstream::AutoStream::choice(&io::stdout());
        Self {
            enabled: matches!(
                choice,
                anstream::ColorChoice::Always | anstream::ColorChoice::AlwaysAnsi
            ),
        }
    }

    /// Always disables ANSI styling (for non-interactive or machine-parsed output).
    #[must_use]
    pub const fn plain() -> Self {
        Self { enabled: false }
    }

    /// Always enables ANSI styling (useful for tests).
    #[must_use]
    pub const fn colored() -> Self {
        Self { enabled: true }
    }

    /// Returns `true` when ANSI color emission is enabled on this `Style`.
    #[must_use]
    pub const fn is_colored(self) -> bool {
        self.enabled
    }

    /// Wraps `text` with a standard 16-color `anstyle` tone when styling is enabled.
    #[must_use]
    pub fn paint(self, tone: Tone, text: &str) -> String {
        if self.enabled {
            let s = tone.anstyle();
            format!("{s}{text}{s:#}")
        } else {
            text.to_string()
        }
    }

    /// Renders a padded high-contrast badge pill (` ERROR `) when colored, or compact text (`ERROR`) when plain.
    #[must_use]
    pub fn pill(self, tone: Tone, label: &str) -> String {
        if self.enabled {
            let s = tone.anstyle();
            format!("{s} {label} {s:#}")
        } else {
            label.to_string()
        }
    }

    /// Highlights backtick-quoted inline code spans (`` `foo` ``) with `code_tone` while keeping prose in `prose_tone`.
    #[must_use]
    pub fn paint_prose_with_code(
        self,
        prose_tone: Option<Tone>,
        code_tone: Tone,
        text: &str,
    ) -> String {
        if !self.enabled || !text.contains('`') {
            return match prose_tone {
                Some(t) => self.paint(t, text),
                None => text.to_string(),
            };
        }
        let mut out = String::with_capacity(text.len() + 32);
        let mut in_code = false;
        let code_style = code_tone.anstyle();
        let prose_style = prose_tone.map(Tone::anstyle);
        for chunk in text.split('`') {
            if in_code {
                let _ = write!(out, "{code_style}`{chunk}`{code_style:#}");
            } else if !chunk.is_empty() {
                match prose_style {
                    Some(s) => {
                        let _ = write!(out, "{s}{chunk}{s:#}");
                    }
                    None => out.push_str(chunk),
                }
            }
            in_code = !in_code;
        }
        out
    }

    /// Renders a clean section heading with a colored accent rule when colored.
    #[must_use]
    pub fn section(self, title: &str) -> String {
        if self.enabled {
            format!(
                "{} {}\n{}\n",
                self.paint(Tone::BrightCyanBold, "◆"),
                self.paint(Tone::Bold, title),
                self.paint(
                    Tone::Blue,
                    &"━".repeat(title.len().saturating_add(2).max(28))
                )
            )
        } else {
            format!("=== {title} ===\n")
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::{ColorChoice, Style, Tone, active_color_choice, set_color_choice};

    #[test]
    fn plain_style_never_emits_escape_codes() {
        let s = Style::plain();
        assert_eq!(s.paint(Tone::Bold, "hello"), "hello");
        assert_eq!(s.paint(Tone::RedBold, "FAIL"), "FAIL");
        assert_eq!(s.paint(Tone::GreenBold, "PASS"), "PASS");
        assert_eq!(s.section("Gate"), "=== Gate ===\n");
    }

    #[test]
    fn colored_style_uses_anstyle_and_anstream_strips_under_never() {
        let s = Style::colored();
        let red = s.paint(Tone::RedBold, "FAIL");
        assert!(red.contains("\x1b["));
        assert!(red.contains("FAIL"));
        assert!(s.section("Gate").contains("\x1b[1mGate\x1b[0m"));

        let mut buf = Vec::new();
        {
            let mut stripped =
                anstream::AutoStream::new(&mut buf, ColorChoice::Never.to_anstream());
            stripped.write_all(red.as_bytes()).unwrap();
        }
        assert_eq!(String::from_utf8(buf).unwrap(), "FAIL");

        assert_eq!(ColorChoice::parse("auto"), Some(ColorChoice::Auto));
        assert_eq!(ColorChoice::parse("always"), Some(ColorChoice::Always));
        assert_eq!(ColorChoice::parse("never"), Some(ColorChoice::Never));
        assert_eq!(ColorChoice::parse("bogus"), None);

        set_color_choice(ColorChoice::Never);
        assert_eq!(active_color_choice(), ColorChoice::Never);
        set_color_choice(ColorChoice::Auto);
        assert_eq!(active_color_choice(), ColorChoice::Auto);
    }
}

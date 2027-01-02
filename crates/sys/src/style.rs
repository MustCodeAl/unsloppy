//! Terminal-native ANSI styling powered by `anstyle`, `anstream`, and [`TerminalCaps`].
//!
//! Built-in [`Tone`] variants use standard 16-color ANSI palette codes so CLI output adapts
//! natively to light and dark terminal themes, while explicit RGB and 256-color styles
//! degrade cleanly across `TrueColor -> Ansi256 -> Ansi16 -> Plain`.

use std::fmt::Write as _;
use std::io;

use anstyle::{AnsiColor, Color as AnstyleColor, RgbColor, Style as AnstyleStyle};

use crate::style_caps::{ColorLevel, StreamTty, TerminalCaps, downgrade_style};

/// User-selectable terminal color policy (`--color auto|always|never`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColorChoice {
    /// Emit ANSI colors only when writing to a color-capable TTY (respecting `NO_COLOR`/`CLICOLOR`).
    #[default]
    Auto,
    /// Always emit ANSI color codes.
    Always,
    /// Never emit ANSI escape codes (strip any ANSI sequences before writing).
    Never,
}

impl ColorChoice {
    const fn to_anstream(self) -> anstream::ColorChoice {
        match self {
            Self::Auto => anstream::ColorChoice::Auto,
            Self::Always => anstream::ColorChoice::Always,
            Self::Never => anstream::ColorChoice::Never,
        }
    }
}

/// Target terminal output stream for broken-pipe-safe `anstream` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputStream {
    /// Process standard output (`anstream::stdout()`).
    Stdout,
    /// Process standard error (`anstream::stderr()`).
    Stderr,
}

/// Sets the process-wide terminal color policy managed by `anstream`.
pub fn set_color_choice(choice: ColorChoice) {
    choice.to_anstream().write_global();
}

/// Writes `text` to the selected `anstream` stream, stripping ANSI escape codes when piped,
/// when `NO_COLOR` is set, or when `--color never` is active.
///
/// Broken-pipe (`EPIPE`) errors are treated as clean termination (`Ok(())`).
///
/// # Errors
/// Returns any non-`BrokenPipe` I/O error raised while writing to the stream.
pub fn write_stream(stream: OutputStream, text: &str) -> io::Result<()> {
    match stream {
        OutputStream::Stdout => write_ignoring_broken_pipe(anstream::stdout().lock(), text),
        OutputStream::Stderr => write_ignoring_broken_pipe(anstream::stderr().lock(), text),
    }
}

fn write_ignoring_broken_pipe(mut writer: impl io::Write, text: &str) -> io::Result<()> {
    match writer.write_all(text.as_bytes()) {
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

const fn fg(color: AnsiColor) -> AnstyleStyle {
    AnstyleStyle::new().fg_color(Some(AnstyleColor::Ansi(color)))
}

const fn fg_bold(color: AnsiColor) -> AnstyleStyle {
    fg(color).bold()
}

const fn pill_style(foreground: AnsiColor, background: AnsiColor) -> AnstyleStyle {
    fg(foreground)
        .bg_color(Some(AnstyleColor::Ansi(background)))
        .bold()
}

impl Tone {
    const fn anstyle(self) -> AnstyleStyle {
        match self {
            Self::Bold => AnstyleStyle::new().bold(),
            Self::Dim => AnstyleStyle::new().dimmed(),
            Self::Red => fg(AnsiColor::Red),
            Self::RedBold => fg_bold(AnsiColor::Red),
            Self::BrightRedBold => fg_bold(AnsiColor::BrightRed),
            Self::Green => fg(AnsiColor::Green),
            Self::GreenBold => fg_bold(AnsiColor::Green),
            Self::BrightGreenBold => fg_bold(AnsiColor::BrightGreen),
            Self::Yellow => fg(AnsiColor::Yellow),
            Self::YellowBold => fg_bold(AnsiColor::Yellow),
            Self::BrightYellowBold => fg_bold(AnsiColor::BrightYellow),
            Self::Blue => fg(AnsiColor::Blue),
            Self::BlueBold => fg_bold(AnsiColor::Blue),
            Self::BrightBlueBold => fg_bold(AnsiColor::BrightBlue),
            Self::Magenta => fg(AnsiColor::Magenta),
            Self::MagentaBold => fg_bold(AnsiColor::Magenta),
            Self::BrightMagenta => fg(AnsiColor::BrightMagenta),
            Self::BrightMagentaBold => fg_bold(AnsiColor::BrightMagenta),
            Self::Cyan => fg(AnsiColor::Cyan),
            Self::CyanBold => fg_bold(AnsiColor::Cyan),
            Self::BrightCyan => fg(AnsiColor::BrightCyan),
            Self::BrightCyanBold => fg_bold(AnsiColor::BrightCyan),
            Self::WhiteBold => fg_bold(AnsiColor::BrightWhite),
            Self::ErrorPill => pill_style(AnsiColor::BrightWhite, AnsiColor::Red),
            Self::WarnPill => pill_style(AnsiColor::Black, AnsiColor::Yellow),
            Self::PassPill => pill_style(AnsiColor::Black, AnsiColor::Green),
            Self::InfoPill => pill_style(AnsiColor::Black, AnsiColor::Cyan),
            Self::AccentPill => pill_style(AnsiColor::BrightWhite, AnsiColor::Magenta),
        }
    }
}

/// Adaptive ANSI styling helper bound to [`TerminalCaps`] and `anstream::AutoStream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Style {
    caps: TerminalCaps,
}

impl Style {
    /// Detects stdout capabilities combining `anstream::AutoStream::choice` and [`TerminalCaps`].
    #[must_use]
    pub fn stdout() -> Self {
        Self::from_choice(anstream::AutoStream::choice(&io::stdout()))
    }

    /// Detects stderr capabilities combining `anstream::AutoStream::choice` and [`TerminalCaps`].
    #[must_use]
    pub fn stderr() -> Self {
        Self::from_choice(anstream::AutoStream::choice(&io::stderr()))
    }

    fn from_choice(choice: anstream::ColorChoice) -> Self {
        let caps = match choice {
            anstream::ColorChoice::Never => TerminalCaps::PLAIN,
            anstream::ColorChoice::AlwaysAnsi => TerminalCaps::ANSI16,
            anstream::ColorChoice::Always | anstream::ColorChoice::Auto => {
                let detected = TerminalCaps::detect_with(StreamTty::Tty, |k| std::env::var_os(k));
                if detected.supports_color() {
                    detected
                } else {
                    TerminalCaps::ANSI16
                }
            }
        };
        Self { caps }
    }

    /// Constructs a [`Style`] from explicit [`TerminalCaps`].
    #[must_use]
    pub const fn from_caps(caps: TerminalCaps) -> Self {
        Self { caps }
    }

    /// Plain text styling (`ColorLevel::Plain`).
    #[must_use]
    pub const fn plain() -> Self {
        Self {
            caps: TerminalCaps::PLAIN,
        }
    }

    /// Standard 16-color ANSI styling (`ColorLevel::Ansi16`).
    #[must_use]
    pub const fn ansi16() -> Self {
        Self {
            caps: TerminalCaps::ANSI16,
        }
    }

    /// Extended 256-color styling (`ColorLevel::Ansi256`).
    #[must_use]
    pub const fn ansi256() -> Self {
        Self {
            caps: TerminalCaps::ANSI256,
        }
    }

    /// Full 24-bit TrueColor styling (`ColorLevel::TrueColor`).
    #[must_use]
    pub const fn truecolor() -> Self {
        Self {
            caps: TerminalCaps::TRUECOLOR,
        }
    }

    /// Returns the detected [`TerminalCaps`] for this style helper.
    #[must_use]
    pub const fn caps(self) -> TerminalCaps {
        self.caps
    }

    /// Returns the active [`ColorLevel`] for this style helper.
    #[must_use]
    pub const fn color_level(self) -> ColorLevel {
        self.caps.level()
    }

    /// Wraps `text` with a standard 16-color `anstyle` tone when styling is enabled.
    #[must_use]
    pub fn paint(self, tone: Tone, text: &str) -> String {
        self.paint_anstyle(tone.anstyle(), text)
    }

    /// Paints `text` with an explicit `anstyle::Style`, downgrading `TrueColor -> Ansi256 -> Ansi16 -> Plain`.
    #[must_use]
    pub fn paint_anstyle(self, style: AnstyleStyle, text: &str) -> String {
        match downgrade_style(style, self.caps.level()) {
            Some(s) => format!("{s}{text}{s:#}"),
            None => text.to_string(),
        }
    }

    /// Paints `text` with an explicit `anstyle::Color`, downgrading `TrueColor -> Ansi256 -> Ansi16 -> Plain`.
    #[must_use]
    pub fn paint_color(self, color: AnstyleColor, text: &str) -> String {
        self.paint_anstyle(AnstyleStyle::new().fg_color(Some(color)), text)
    }

    /// Paints `text` with a 24-bit RGB foreground color, automatically downgrading on lower-capability terminals.
    #[must_use]
    pub fn paint_rgb(self, r: u8, g: u8, b: u8, text: &str) -> String {
        self.paint_color(AnstyleColor::Rgb(RgbColor(r, g, b)), text)
    }

    /// Renders a padded high-contrast badge pill (` ERROR `) when colored, or compact text (`ERROR`) when plain.
    #[must_use]
    pub fn pill(self, tone: Tone, label: &str) -> String {
        if self.caps.supports_color() {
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
        if !self.caps.supports_color() || !text.contains('`') {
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
                write_code_span(&mut out, code_style, chunk);
            } else if !chunk.is_empty() {
                write_prose_span(&mut out, prose_style, chunk);
            }
            in_code = !in_code;
        }
        out
    }

    /// Renders a clean section heading with a colored accent rule when colored.
    #[must_use]
    pub fn section(self, title: &str) -> String {
        if self.caps.supports_color() {
            let rule = section_rule(title);
            format!(
                "{} {}\n{}\n",
                self.paint(Tone::BrightCyanBold, "◆"),
                self.paint(Tone::Bold, title),
                self.paint(Tone::Blue, &rule)
            )
        } else {
            format!("=== {title} ===\n")
        }
    }
}

fn write_code_span(out: &mut String, style: AnstyleStyle, chunk: &str) {
    let _ = write!(out, "{style}`{chunk}`{style:#}");
}

fn write_prose_span(out: &mut String, style: Option<AnstyleStyle>, chunk: &str) {
    match style {
        Some(s) => {
            let _ = write!(out, "{s}{chunk}{s:#}");
        }
        None => out.push_str(chunk),
    }
}

fn section_rule(title: &str) -> String {
    "━".repeat(title.len().saturating_add(2).max(28))
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::{ColorChoice, Style, Tone, set_color_choice};

    impl ColorChoice {
        const fn from_anstream(choice: anstream::ColorChoice) -> Self {
            match choice {
                anstream::ColorChoice::Auto => Self::Auto,
                anstream::ColorChoice::Always | anstream::ColorChoice::AlwaysAnsi => Self::Always,
                anstream::ColorChoice::Never => Self::Never,
            }
        }
    }

    fn active_color_choice() -> ColorChoice {
        ColorChoice::from_anstream(anstream::ColorChoice::global())
    }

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
        let s = Style::ansi16();
        let red = s.paint(Tone::RedBold, "FAIL");
        assert!(red.contains("\x1b["));
        assert!(red.contains("FAIL"));
        assert!(s.section("Gate").contains("\x1b[1mGate\x1b[0m"));

        let mut buf = Vec::new();
        {
            let mut stripped =
                anstream::AutoStream::new(&mut buf, ColorChoice::Never.to_anstream());
            stripped
                .write_all(red.as_bytes())
                .expect("write bytes to stream");
        }
        assert_eq!(
            String::from_utf8(buf).expect("write bytes to stream"),
            "FAIL"
        );

        set_color_choice(ColorChoice::Never);
        assert_eq!(active_color_choice(), ColorChoice::Never);
        set_color_choice(ColorChoice::Auto);
        assert_eq!(active_color_choice(), ColorChoice::Auto);
    }
}

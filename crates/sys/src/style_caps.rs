//! Terminal color capability detection and `TrueColor -> Ansi256 -> Ansi16 -> Plain` downgrade
//! following `termstandard/colors` conventions.

use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal};

use anstyle::{Ansi256Color, AnsiColor, Color as AnstyleColor, RgbColor, Style as AnstyleStyle};

/// Maximum color fidelity supported by a terminal stream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ColorLevel {
    /// No ANSI escape sequences (pipes, `NO_COLOR`, `CLICOLOR=0`, `TERM=dumb`).
    #[default]
    Plain,
    /// Standard 16-color ANSI palette (`30..37`, `90..97`, `40..47`, `100..107`).
    Ansi16,
    /// Extended 256-color xterm palette (`38;5;n`, `48;5;n`, `58;5;n`).
    Ansi256,
    /// Full 24-bit TrueColor RGB (`38;2;r;g;b`, `48;2;r;g;b`, `58;2;r;g;b`).
    TrueColor,
}

/// Whether the target output stream is attached to an interactive terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamTty {
    /// Redirected pipe, file, or non-interactive stream.
    Pipe,
    /// Interactive terminal device.
    Tty,
}

impl StreamTty {
    fn from_terminal(stream: &impl IsTerminal) -> Self {
        if stream.is_terminal() {
            Self::Tty
        } else {
            Self::Pipe
        }
    }
}

/// Detected terminal styling capabilities for an output stream.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TerminalCaps {
    level: ColorLevel,
    undercurl: bool,
    colored_undercurl: bool,
}

impl TerminalCaps {
    /// Plain text output with zero ANSI escapes.
    pub const PLAIN: Self = Self {
        level: ColorLevel::Plain,
        undercurl: false,
        colored_undercurl: false,
    };

    /// Standard 16-color ANSI terminal without curly-underline extensions.
    pub const ANSI16: Self = Self {
        level: ColorLevel::Ansi16,
        undercurl: false,
        colored_undercurl: false,
    };

    /// Extended 256-color terminal without 24-bit TrueColor or colored-undercurl extensions.
    pub const ANSI256: Self = Self {
        level: ColorLevel::Ansi256,
        undercurl: false,
        colored_undercurl: false,
    };

    /// Full 24-bit TrueColor terminal with curly-underline and colored-undercurl support.
    pub const TRUECOLOR: Self = Self {
        level: ColorLevel::TrueColor,
        undercurl: true,
        colored_undercurl: true,
    };

    /// Constructs terminal capabilities for a specific [`ColorLevel`].
    #[must_use]
    pub const fn new(level: ColorLevel) -> Self {
        match level {
            ColorLevel::Plain => Self::PLAIN,
            ColorLevel::Ansi16 => Self::ANSI16,
            ColorLevel::Ansi256 => Self::ANSI256,
            ColorLevel::TrueColor => Self::TRUECOLOR,
        }
    }

    /// Maximum supported [`ColorLevel`].
    #[must_use]
    pub const fn level(self) -> ColorLevel {
        self.level
    }

    /// Whether any ANSI color output is permitted.
    #[must_use]
    pub const fn supports_color(self) -> bool {
        !matches!(self.level, ColorLevel::Plain)
    }

    /// Whether 256-color SGR sequences (`38;5;n` / `48;5;n`) are supported.
    #[must_use]
    pub const fn supports_256(self) -> bool {
        matches!(self.level, ColorLevel::Ansi256 | ColorLevel::TrueColor)
    }

    /// Whether 24-bit TrueColor RGB (`38;2;r;g;b` / `48;2;r;g;b`) is supported.
    #[must_use]
    pub const fn supports_truecolor(self) -> bool {
        matches!(self.level, ColorLevel::TrueColor)
    }

    /// Whether SGR curly underline (`\x1b[4:3m`) is supported.
    #[must_use]
    pub const fn supports_undercurl(self) -> bool {
        self.undercurl
    }

    /// Whether SGR underline color (`\x1b[58;...m` / `\x1b[59m`) is supported.
    #[must_use]
    pub const fn supports_colored_undercurl(self) -> bool {
        self.colored_undercurl
    }

    /// Detects capabilities for `stream` using the current process environment.
    #[must_use]
    pub fn detect(stream: &impl IsTerminal) -> Self {
        Self::detect_with(StreamTty::from_terminal(stream), |key| {
            std::env::var_os(key)
        })
    }

    /// Detects capabilities for standard output.
    #[must_use]
    pub fn detect_stdout() -> Self {
        Self::detect(&io::stdout())
    }

    /// Detects capabilities for standard error.
    #[must_use]
    pub fn detect_stderr() -> Self {
        Self::detect(&io::stderr())
    }

    /// Detects terminal capabilities from `tty` and an injectable environment lookup `env`.
    #[must_use]
    pub fn detect_with<F>(tty: StreamTty, mut env: F) -> Self
    where
        F: FnMut(&str) -> Option<OsString>,
    {
        if is_non_empty(env("NO_COLOR").as_deref()) {
            return Self::PLAIN;
        }
        let forced = is_truthy_env(env("CLICOLOR_FORCE").as_deref())
            || is_truthy_env(env("FORCE_COLOR").as_deref());
        if !forced && env("CLICOLOR").as_deref() == Some(OsStr::new("0")) {
            return Self::PLAIN;
        }
        if tty == StreamTty::Pipe && !forced {
            return Self::PLAIN;
        }
        let term = env_string(&mut env, "TERM");
        if !forced && term.as_deref() == Some("dumb") {
            return Self::PLAIN;
        }
        if has_truecolor_env(&mut env, term.as_deref()) {
            return Self::TRUECOLOR;
        }
        if has_256_color_env(&mut env, term.as_deref()) {
            return Self::ANSI256;
        }
        Self::ANSI16
    }
}

fn is_non_empty(val: Option<&OsStr>) -> bool {
    val.is_some_and(|v| !v.is_empty())
}

fn is_truthy_env(val: Option<&OsStr>) -> bool {
    val.is_some_and(|v| !v.is_empty() && v != OsStr::new("0"))
}

fn env_string<F>(env: &mut F, key: &str) -> Option<String>
where
    F: FnMut(&str) -> Option<OsString>,
{
    env(key).map(|v| v.to_string_lossy().into_owned())
}

fn has_truecolor_env<F>(env: &mut F, term: Option<&str>) -> bool
where
    F: FnMut(&str) -> Option<OsString>,
{
    if let Some(colorterm) = env_string(env, "COLORTERM") {
        let lower = colorterm.to_ascii_lowercase();
        if lower == "truecolor" || lower == "24bit" {
            return true;
        }
    }
    if let Some(program) = env_string(env, "TERM_PROGRAM") {
        let lower = program.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "iterm.app"
                | "wezterm"
                | "alacritty"
                | "ghostty"
                | "kitty"
                | "konsole"
                | "zed"
                | "mintty"
                | "warpterminal"
                | "vscode"
                | "hyper"
                | "rio"
                | "tabby"
        ) {
            return true;
        }
    }
    for marker in [
        "ITERM_SESSION_ID",
        "ALACRITTY_WINDOW_ID",
        "ALACRITTY_SOCKET",
        "WEZTERM_EXECUTABLE",
        "WEZTERM_PANE",
        "KITTY_WINDOW_ID",
        "GHOSTTY_RESOURCES_DIR",
        "KONSOLE_VERSION",
        "WT_SESSION",
        "VTE_VERSION",
        "ZED_TERM",
    ] {
        if is_non_empty(env(marker).as_deref()) {
            return true;
        }
    }
    if let Some(term_val) = term {
        let lower = term_val.to_ascii_lowercase();
        if lower.contains("truecolor")
            || lower.contains("24bit")
            || lower.ends_with("-direct")
            || lower.contains("direct")
            || lower.contains("kitty")
            || lower.contains("alacritty")
            || lower.contains("wezterm")
            || lower.contains("ghostty")
        {
            return true;
        }
    }
    false
}

fn has_256_color_env<F>(env: &mut F, term: Option<&str>) -> bool
where
    F: FnMut(&str) -> Option<OsString>,
{
    if let Some(program) = env_string(env, "TERM_PROGRAM")
        && program.eq_ignore_ascii_case("apple_terminal")
    {
        return true;
    }
    term.is_some_and(|t| t.to_ascii_lowercase().contains("256color"))
}

const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

const ANSI16_TABLE: [(AnsiColor, [u8; 3]); 16] = [
    (AnsiColor::Black, [0, 0, 0]),
    (AnsiColor::Red, [128, 0, 0]),
    (AnsiColor::Green, [0, 128, 0]),
    (AnsiColor::Yellow, [128, 128, 0]),
    (AnsiColor::Blue, [0, 0, 128]),
    (AnsiColor::Magenta, [128, 0, 128]),
    (AnsiColor::Cyan, [0, 128, 128]),
    (AnsiColor::White, [192, 192, 192]),
    (AnsiColor::BrightBlack, [128, 128, 128]),
    (AnsiColor::BrightRed, [255, 0, 0]),
    (AnsiColor::BrightGreen, [0, 255, 0]),
    (AnsiColor::BrightYellow, [255, 255, 0]),
    (AnsiColor::BrightBlue, [0, 0, 255]),
    (AnsiColor::BrightMagenta, [255, 0, 255]),
    (AnsiColor::BrightCyan, [0, 255, 255]),
    (AnsiColor::BrightWhite, [255, 255, 255]),
];

fn rgb_dist_sq(a: [u8; 3], b: [u8; 3]) -> u32 {
    let dr = u32::from(a[0].abs_diff(b[0]));
    let dg = u32::from(a[1].abs_diff(b[1]));
    let db = u32::from(a[2].abs_diff(b[2]));
    dr * dr + dg * dg + db * db
}

fn nearest_cube_idx(channel: u8) -> u8 {
    let mut best_idx = 0u8;
    let mut best_diff = u8::MAX;
    for (idx, level) in CUBE_LEVELS.iter().enumerate() {
        let diff = channel.abs_diff(*level);
        if diff < best_diff {
            best_diff = diff;
            if let Ok(narrow) = u8::try_from(idx) {
                best_idx = narrow;
            }
        }
    }
    best_idx
}

/// Quantizes a 24-bit RGB color to the nearest xterm-256 palette index (`16..=255`).
#[must_use]
pub fn rgb_to_ansi256(r: u8, g: u8, b: u8) -> u8 {
    let target = [r, g, b];
    let ri = nearest_cube_idx(r);
    let gi = nearest_cube_idx(g);
    let bi = nearest_cube_idx(b);
    let cube_rgb = [
        CUBE_LEVELS[usize::from(ri)],
        CUBE_LEVELS[usize::from(gi)],
        CUBE_LEVELS[usize::from(bi)],
    ];
    let cube_idx = 16 + 36 * ri + 6 * gi + bi;
    let cube_dist = rgb_dist_sq(target, cube_rgb);

    let avg = (u16::from(r) + u16::from(g) + u16::from(b)) / 3;
    let gray_k = u8::try_from((avg.saturating_sub(8) / 10).min(23)).unwrap_or(23);
    let gray_level = 8 + 10 * gray_k;
    let gray_dist = rgb_dist_sq(target, [gray_level, gray_level, gray_level]);

    if gray_dist < cube_dist {
        232 + gray_k
    } else {
        cube_idx
    }
}

/// Quantizes a 24-bit RGB color to the nearest standard 16-color [`AnsiColor`].
#[must_use]
pub fn rgb_to_ansi16(r: u8, g: u8, b: u8) -> AnsiColor {
    let target = [r, g, b];
    let mut best_color = AnsiColor::White;
    let mut best_dist = u32::MAX;
    for (color, rgb) in ANSI16_TABLE {
        let dist = rgb_dist_sq(target, rgb);
        if dist < best_dist {
            best_dist = dist;
            best_color = color;
        }
    }
    best_color
}

/// Maps an xterm-256 palette index to the nearest standard 16-color [`AnsiColor`].
#[must_use]
pub fn ansi256_to_ansi16(index: u8) -> AnsiColor {
    if let Some((color, _)) = ANSI16_TABLE.get(usize::from(index)) {
        return *color;
    }
    if index >= 232 {
        let gray = 8 + (index - 232) * 10;
        return rgb_to_ansi16(gray, gray, gray);
    }
    let offset = index - 16;
    let r = CUBE_LEVELS[usize::from(offset / 36)];
    let g = CUBE_LEVELS[usize::from((offset % 36) / 6)];
    let b = CUBE_LEVELS[usize::from(offset % 6)];
    rgb_to_ansi16(r, g, b)
}

/// Downgrades an `anstyle` color to fit `level`, returning `None` for [`ColorLevel::Plain`].
#[must_use]
pub fn downgrade_color(color: AnstyleColor, level: ColorLevel) -> Option<AnstyleColor> {
    match level {
        ColorLevel::Plain => None,
        ColorLevel::TrueColor => Some(color),
        ColorLevel::Ansi256 => match color {
            AnstyleColor::Rgb(RgbColor(r, g, b)) => {
                Some(AnstyleColor::Ansi256(Ansi256Color(rgb_to_ansi256(r, g, b))))
            }
            other => Some(other),
        },
        ColorLevel::Ansi16 => match color {
            AnstyleColor::Rgb(RgbColor(r, g, b)) => {
                Some(AnstyleColor::Ansi(rgb_to_ansi16(r, g, b)))
            }
            AnstyleColor::Ansi256(Ansi256Color(idx)) => {
                Some(AnstyleColor::Ansi(ansi256_to_ansi16(idx)))
            }
            other => Some(other),
        },
    }
}

/// Downgrades all color channels in an `anstyle::Style` for `level` (`TrueColor -> Ansi256 -> Ansi16 -> Plain`).
#[must_use]
pub fn downgrade_style(style: AnstyleStyle, level: ColorLevel) -> Option<AnstyleStyle> {
    if level == ColorLevel::Plain {
        return None;
    }
    let fg_color = style.get_fg_color().and_then(|c| downgrade_color(c, level));
    let bg_color = style.get_bg_color().and_then(|c| downgrade_color(c, level));
    let underline_color = style
        .get_underline_color()
        .and_then(|c| downgrade_color(c, level));
    Some(
        AnstyleStyle::new()
            .effects(style.get_effects())
            .fg_color(fg_color)
            .bg_color(bg_color)
            .underline_color(underline_color),
    )
}

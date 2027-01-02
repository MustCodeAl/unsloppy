//! Tests for 24-bit TrueColor capability detection and `TrueColor -> Ansi256 -> Ansi16 -> Plain` downgrade.

use std::ffi::OsString;

use anstyle::{Ansi256Color, AnsiColor, Color as AnstyleColor, RgbColor, Style as AnstyleStyle};
use unsloppy_sys::{
    ColorLevel, StreamTty, Style, TerminalCaps, ansi256_to_ansi16, downgrade_color,
    downgrade_style, rgb_to_ansi16, rgb_to_ansi256,
};

fn detect(tty: StreamTty, vars: &[(&str, &str)]) -> TerminalCaps {
    TerminalCaps::detect_with(tty, |key| {
        vars.iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| OsString::from(v))
    })
}

#[test]
fn detects_truecolor_emulators_and_direct_terms() {
    for vars in [
        &[("COLORTERM", "truecolor")][..],
        &[("COLORTERM", "24bit")][..],
        &[("COLORTERM", "TrueColor")][..],
        &[("KONSOLE_VERSION", "240200")][..],
        &[("TERM_PROGRAM", "zed")][..],
        &[("TERM_PROGRAM", "Zed")][..],
        &[("ZED_TERM", "true")][..],
        &[("TERM", "xterm-direct")][..],
        &[("TERM", "tmux-direct")][..],
        &[("TERM", "alacritty-direct")][..],
        &[("TERM_PROGRAM", "iTerm.app")][..],
        &[("TERM_PROGRAM", "WezTerm")][..],
        &[("TERM_PROGRAM", "ghostty")][..],
        &[("KITTY_WINDOW_ID", "1")][..],
        &[("WT_SESSION", "abc-123")][..],
        &[("VTE_VERSION", "7600")][..],
    ] {
        let caps = detect(StreamTty::Tty, vars);
        assert_eq!(caps.level(), ColorLevel::TrueColor, "vars={vars:?}");
        assert!(caps.supports_truecolor(), "vars={vars:?}");
        assert!(caps.supports_256(), "vars={vars:?}");
        assert!(caps.supports_color(), "vars={vars:?}");
        assert!(caps.supports_undercurl(), "vars={vars:?}");
        assert!(caps.supports_colored_undercurl(), "vars={vars:?}");
    }
}

#[test]
fn detects_256_color_16_color_and_no_color_precedence() {
    let x256 = detect(StreamTty::Tty, &[("TERM", "xterm-256color")]);
    assert_eq!(x256.level(), ColorLevel::Ansi256);
    assert!(x256.supports_256());
    assert!(!x256.supports_truecolor());
    assert!(!x256.supports_colored_undercurl());

    let apple = detect(StreamTty::Tty, &[("TERM_PROGRAM", "Apple_Terminal")]);
    assert_eq!(apple.level(), ColorLevel::Ansi256);

    let basic = detect(StreamTty::Tty, &[("TERM", "xterm")]);
    assert_eq!(basic.level(), ColorLevel::Ansi16);
    assert!(basic.supports_color());
    assert!(!basic.supports_256());

    let no_color = detect(
        StreamTty::Tty,
        &[("COLORTERM", "truecolor"), ("NO_COLOR", "1")],
    );
    assert_eq!(no_color, TerminalCaps::PLAIN);

    let piped = detect(StreamTty::Pipe, &[("COLORTERM", "truecolor")]);
    assert_eq!(piped, TerminalCaps::PLAIN);

    let forced_pipe = detect(
        StreamTty::Pipe,
        &[("CLICOLOR_FORCE", "1"), ("COLORTERM", "24bit")],
    );
    assert_eq!(forced_pipe.level(), ColorLevel::TrueColor);

    let dumb = detect(StreamTty::Tty, &[("TERM", "dumb")]);
    assert_eq!(dumb, TerminalCaps::PLAIN);
}

#[test]
fn downgrades_truecolor_through_ansi256_ansi16_and_plain() {
    assert_eq!(rgb_to_ansi256(255, 0, 0), 196);
    assert_eq!(rgb_to_ansi256(0, 255, 0), 46);
    assert_eq!(rgb_to_ansi256(0, 0, 255), 21);
    assert_eq!(rgb_to_ansi16(255, 40, 40), AnsiColor::BrightRed);
    assert_eq!(rgb_to_ansi16(0, 220, 220), AnsiColor::BrightCyan);
    assert_eq!(ansi256_to_ansi16(196), AnsiColor::BrightRed);
    assert_eq!(ansi256_to_ansi16(2), AnsiColor::Green);

    let rgb = AnstyleColor::Rgb(RgbColor(176, 92, 214));
    assert_eq!(downgrade_color(rgb, ColorLevel::TrueColor), Some(rgb));
    assert!(matches!(
        downgrade_color(rgb, ColorLevel::Ansi256),
        Some(AnstyleColor::Ansi256(Ansi256Color(_)))
    ));
    assert!(matches!(
        downgrade_color(rgb, ColorLevel::Ansi16),
        Some(AnstyleColor::Ansi(_))
    ));
    assert_eq!(downgrade_color(rgb, ColorLevel::Plain), None);

    let styled = AnstyleStyle::new().fg_color(Some(rgb)).bold();
    let downgraded_16 = downgrade_style(styled, ColorLevel::Ansi16).expect("ansi16 style");
    assert!(matches!(
        downgraded_16.get_fg_color(),
        Some(AnstyleColor::Ansi(_))
    ));
    assert_eq!(downgrade_style(styled, ColorLevel::Plain), None);
}

#[test]
fn style_paint_rgb_emits_expected_sequences_per_level() {
    let tc = Style::truecolor().paint_rgb(176, 92, 214, "hi");
    assert!(tc.contains("\x1b[38;2;176;92;214m"), "{tc:?}");

    let c256 = Style::ansi256().paint_rgb(176, 92, 214, "hi");
    assert!(c256.contains("\x1b[38;5;"), "{c256:?}");
    assert!(!c256.contains("38;2;"), "{c256:?}");

    let c16 = Style::ansi16().paint_rgb(176, 92, 214, "hi");
    assert!(c16.contains("\x1b["), "{c16:?}");
    assert!(!c16.contains("38;2;") && !c16.contains("38;5;"), "{c16:?}");

    let plain = Style::plain().paint_rgb(176, 92, 214, "hi");
    assert_eq!(plain, "hi");
}

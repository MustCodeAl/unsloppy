//! JSX/TSX/Vue/Svelte/Astro UI accessibility, Tailwind visual defaults, copywriting,
//! and decorative emoji scanner.

use std::collections::BTreeSet;

use core_contract::types::Finding;

use crate::walker::ScannedFile;

use super::html::{find_ai_copy_phrase, find_decorative_emoji};
use super::ui_finding;

/// Scans JSX/TSX/Vue/Svelte/Astro component files for Tailwind/markup accessibility,
/// visual defaults, copy clichés, and decorative emojis.
pub(crate) fn scan_jsx_markup(
    file: &ScannedFile,
    content: &str,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let has_focus_visible =
        content.contains("focus-visible:") || content.contains(":focus-visible");
    let mut blur_count = 0usize;
    let mut first_blur: Option<(usize, &str)> = None;

    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();

        if !disabled.contains("UI_DIV_SPAN_ONCLICK")
            && (lower.contains("<div ") || lower.contains("<span "))
            && (trimmed.contains("onClick=") || trimmed.contains("@click="))
            && !lower.contains("role=\"button\"")
            && !lower.contains("onkeydown")
        {
            findings.push(ui_finding(
                "UI_DIV_SPAN_ONCLICK",
                file,
                line_no,
                "Clickable `<div>`/`<span>` lacks `<button>` semantics or keyboard role/handler."
                    .to_string(),
                "Non-semantic clickable elements break keyboard and screen-reader accessibility.",
                "Use `<button type=\"button\">` or add `role=\"button\"`, `tabIndex={0}`, and `onKeyDown`.",
                trimmed,
            ));
        }

        if !disabled.contains("UI_OUTLINE_NONE_NO_FOCUS")
            && !has_focus_visible
            && (trimmed.contains("outline-none") || lower.contains("outline: none"))
        {
            findings.push(ui_finding(
                "UI_OUTLINE_NONE_NO_FOCUS",
                file,
                line_no,
                "Strips focus outline (`outline-none`) with no `focus-visible:` replacement in file."
                    .to_string(),
                "Keyboard users lose focus visibility when outlines are removed without replacement.",
                "Pair with `focus-visible:ring-2` or keep the native focus outline.",
                trimmed,
            ));
        }

        if !disabled.contains("UI_DEFAULT_AI_GRADIENT")
            && (lower.contains("from-indigo-") || lower.contains("from-blue-"))
            && (lower.contains("to-purple-")
                || lower.contains("to-pink-")
                || lower.contains("to-violet-"))
        {
            findings.push(ui_finding(
                "UI_DEFAULT_AI_GRADIENT",
                file,
                line_no,
                "Uses generic Tailwind blue/indigo-to-purple/pink gradient classes.".to_string(),
                "Default indigo-purple gradients signal generic AI styling instead of deliberate brand direction.",
                "Use deliberate palette tokens defined in `DESIGN.md`.",
                trimmed,
            ));
        }

        if !disabled.contains("UI_FULL_VIEWPORT_100VH")
            && (trimmed.contains("h-screen") || trimmed.contains("min-h-screen"))
            && !trimmed.contains("dvh")
        {
            findings.push(ui_finding(
                "UI_FULL_VIEWPORT_100VH",
                file,
                line_no,
                "Uses Tailwind `h-screen`/`min-h-screen` (`100vh`) instead of `h-dvh`/`min-h-dvh`."
                    .to_string(),
                "Static `100vh` overflows mobile browser chrome; dynamic viewport units adapt cleanly.",
                "Switch to `h-dvh` / `min-h-dvh` or size naturally to content.",
                trimmed,
            ));
        }

        if trimmed.contains("backdrop-blur") {
            blur_count += 1;
            if first_blur.is_none() {
                first_blur = Some((line_no, trimmed));
            }
        }

        if !disabled.contains("UI_MISSING_IMG_ALT")
            && lower.contains("<img ")
            && !lower.contains("alt=")
            && !lower.contains("aria-hidden=\"true\"")
        {
            findings.push(ui_finding(
                "UI_MISSING_IMG_ALT",
                file,
                line_no,
                "`<img>` element is missing an `alt` attribute (WCAG 1.1.1).".to_string(),
                "Screen readers cannot convey image content when `alt` is omitted.",
                "Add descriptive `alt=\"...\"` text, or `alt=\"\"` for decorative images.",
                trimmed,
            ));
        }

        if !disabled.contains("UI_POSITIVE_TABINDEX") && has_positive_jsx_tabindex(trimmed) {
            findings.push(ui_finding(
                "UI_POSITIVE_TABINDEX",
                file,
                line_no,
                "Positive `tabIndex` overrides natural DOM keyboard focus order (WCAG 2.4.3)."
                    .to_string(),
                "Positive tabindex values scramble keyboard navigation whenever components reorder.",
                "Use `tabIndex={0}` or `tabIndex={-1}` and align visual order with DOM order.",
                trimmed,
            ));
        }

        if !disabled.contains("UI_TRANSITION_ALL")
            && (trimmed.contains("transition-all") || lower.contains("transition: all"))
        {
            findings.push(ui_finding(
                "UI_TRANSITION_ALL",
                file,
                line_no,
                "Uses `transition-all` / `transition: all`, animating unrelated layout properties."
                    .to_string(),
                "Transitioning all properties triggers extra paint/layout work and causes frame drops.",
                "Specify concrete properties (`transition-colors`, `transition-transform`, or `transition-opacity`).",
                trimmed,
            ));
        }

        if !disabled.contains("UI_COPY_AI_CLICHES")
            && let Some(phrase) = find_ai_copy_phrase(trimmed)
        {
            findings.push(ui_finding(
                "UI_COPY_AI_CLICHES",
                file,
                line_no,
                format!("Component copy contains AI cliché or chatbot phrase `{phrase}`."),
                "Generic buzzwords and chatbot artifacts erode clarity and trust.",
                "State what the feature does in plain, concrete terms.",
                trimmed,
            ));
        }

        if !disabled.contains("UI_DECORATIVE_EMOJI")
            && trimmed.contains('<')
            && let Some(emoji) = find_decorative_emoji(trimmed)
        {
            findings.push(ui_finding(
                "UI_DECORATIVE_EMOJI",
                file,
                line_no,
                format!("Decorative AI-default emoji `{emoji}` embedded in component markup."),
                "Decorative emojis clutter UI text and read as generated template output.",
                "Remove decorative emojis or use purposeful vector icons with accessible labels.",
                trimmed,
            ));
        }
    }

    if !disabled.contains("UI_EXCESSIVE_GLASSMORPHISM")
        && blur_count >= 3
        && let Some((line_no, snippet)) = first_blur
    {
        findings.push(ui_finding(
            "UI_EXCESSIVE_GLASSMORPHISM",
            file,
            line_no,
            format!("Component applies `backdrop-blur` {blur_count} times (dose cap: 2)."),
            "Frosted blur on every surface flattens hierarchy and increases paint cost.",
            "Keep blur on at most 1-2 focal surfaces and keep surrounding panels solid.",
            snippet,
        ));
    }
}

fn has_positive_jsx_tabindex(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    for needle in ["tabindex={", "tabindex=\"", "tabindex='"] {
        let Some(pos) = lower.find(needle) else {
            continue;
        };
        let rest = &lower[pos + needle.len()..];
        let digits: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '-')
            .collect();
        if digits.parse::<i32>().is_ok_and(|v| v > 0) {
            return true;
        }
    }
    false
}

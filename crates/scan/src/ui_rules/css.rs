//! Library-backed CSS Syntax Level 3 (`cssparser`) and W3C CSS Color 4 (`csscolorparser`)
//! scanner for WCAG 2.x contrast, focus rings, reduced motion, glassmorphism, AI gradients,
//! and mobile `100vh` pitfalls.

use std::collections::{BTreeMap, BTreeSet};

use csscolorparser::Color;
use cssparser::{Parser, Token};
use unsloppy_schema::types::Finding;

use crate::walker::ScannedFile;

use super::shared::ui_finding;

const WCAG_AA_NORMAL_TEXT: f64 = 4.5;
const GLASSMORPHISM_DOSE_CAP: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CssPassMode {
    CollectMeta,
    EmitFindings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RootVarCapture {
    Capture,
    Ignore,
}

#[derive(Debug, Default)]
struct CssScanState {
    root_vars: BTreeMap<String, Color>,
    has_focus_visible: bool,
    has_reduced_motion: bool,
    outline_none_hits: Vec<(usize, String)>,
    animation_hits: Vec<(usize, String)>,
    backdrop_blur_hits: Vec<(usize, String)>,
}

/// Scans a CSS stylesheet (standalone `.css`/`.scss` or embedded `<style>` block)
/// using `cssparser` and `csscolorparser`.
pub(crate) fn scan_css_stylesheet(
    file: &ScannedFile,
    css: &str,
    line_offset: usize,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let mut state = CssScanState::default();
    collect_stylesheet_pass(
        css,
        line_offset,
        &mut state,
        CssPassMode::CollectMeta,
        None,
        disabled,
        findings,
    );
    collect_stylesheet_pass(
        css,
        line_offset,
        &mut state,
        CssPassMode::EmitFindings,
        Some(file),
        disabled,
        findings,
    );

    if !disabled.contains("UI_OUTLINE_NONE_NO_FOCUS") && !state.has_focus_visible {
        for (line, snippet) in state.outline_none_hits {
            findings.push(ui_finding(
                "UI_OUTLINE_NONE_NO_FOCUS",
                file,
                line,
                "Removes focus outline (`outline: none` / `0`) without any `:focus-visible` rule in this stylesheet."
                    .to_string(),
                "Keyboard users cannot see which control has focus when outlines are removed without a replacement.",
                "Keep the native outline or pair with a high-contrast `:focus-visible` indicator (>= 3:1).",
                &snippet,
            ));
        }
    }

    if !disabled.contains("UI_MISSING_REDUCED_MOTION")
        && !state.has_reduced_motion
        && let Some((line, snippet)) = state.animation_hits.first()
    {
        findings.push(ui_finding(
            "UI_MISSING_REDUCED_MOTION",
            file,
            *line,
            "Stylesheet defines animations/keyframes without a `@media (prefers-reduced-motion)` guard."
                .to_string(),
            "Non-essential motion that ignores `prefers-reduced-motion` can trigger vestibular discomfort.",
            "Add `@media (prefers-reduced-motion: reduce)` (or wrap animations in `no-preference`).",
            snippet,
        ));
    }

    if !disabled.contains("UI_EXCESSIVE_GLASSMORPHISM")
        && state.backdrop_blur_hits.len() >= GLASSMORPHISM_DOSE_CAP
        && let Some((line, snippet)) = state.backdrop_blur_hits.first()
    {
        findings.push(ui_finding(
            "UI_EXCESSIVE_GLASSMORPHISM",
            file,
            *line,
            format!(
                "Stylesheet applies `backdrop-filter: blur(...)` across {} surfaces (dose cap: 2).",
                state.backdrop_blur_hits.len()
            ),
            "Blurring every surface flattens foreground/background hierarchy and adds GPU compositing overhead.",
            "Limit frosted glass to 1-2 focal surfaces and use solid, high-contrast surfaces for the rest.",
            snippet,
        ));
    }
}

/// Scans an inline HTML `style="..."` declaration list with `cssparser` and `csscolorparser`.
pub(crate) fn scan_inline_style(
    file: &ScannedFile,
    style_attr: &str,
    line: usize,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let empty_vars = BTreeMap::new();
    let mut state = CssScanState::default();
    let mut parser = Parser::new(style_attr);
    parse_declaration_block(
        &mut parser,
        line.saturating_sub(1),
        RootVarCapture::Ignore,
        &empty_vars,
        &mut state,
        Some(file),
        disabled,
        findings,
    );
}

fn collect_stylesheet_pass(
    css: &str,
    line_offset: usize,
    state: &mut CssScanState,
    pass_mode: CssPassMode,
    file: Option<&ScannedFile>,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let mut parser = Parser::new(css);
    let root_vars_snapshot = state.root_vars.clone();
    walk_css_rules(
        &mut parser,
        line_offset,
        pass_mode,
        &root_vars_snapshot,
        state,
        file,
        disabled,
        findings,
    );
}

#[expect(
    clippy::too_many_arguments,
    reason = "Recursive CSS rule walker threads parser, offset, metadata snapshot, and findings"
)]
fn walk_css_rules(
    parser: &mut Parser<'_>,
    line_offset: usize,
    pass_mode: CssPassMode,
    root_vars: &BTreeMap<String, Color>,
    state: &mut CssScanState,
    file: Option<&ScannedFile>,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let mut prelude_start = parser.position();
    let mut pending_at_rule: Option<String> = None;

    while let Ok(token) = parser.next() {
        match token.clone() {
            Token::AtKeyword(kw) => {
                prelude_start = parser.position();
                let lower = kw.to_ascii_lowercase();
                if pass_mode == CssPassMode::EmitFindings && lower == "keyframes" {
                    let line = source_line(parser, line_offset);
                    state.animation_hits.push((line, format!("@{lower}")));
                }
                pending_at_rule = Some(lower);
            }
            Token::Semicolon => {
                pending_at_rule = None;
                prelude_start = parser.position();
            }
            Token::CurlyBracketBlock => {
                let prelude = parser.slice_from(prelude_start).trim().to_string();
                let prelude_lower = prelude.to_ascii_lowercase();
                let is_root_selector =
                    prelude_lower.contains(":root") || prelude_lower.trim() == "html";

                if pass_mode == CssPassMode::CollectMeta {
                    if prelude_lower.contains(":focus-visible") {
                        state.has_focus_visible = true;
                    }
                    if pending_at_rule.as_deref() == Some("media")
                        && prelude_lower.contains("prefers-reduced-motion")
                    {
                        state.has_reduced_motion = true;
                    }
                }

                let is_nested_container = matches!(
                    pending_at_rule.as_deref(),
                    Some("media" | "supports" | "layer" | "container" | "scope")
                );
                let is_keyframes = pending_at_rule.as_deref() == Some("keyframes");
                let capture = if is_root_selector && pass_mode == CssPassMode::CollectMeta {
                    RootVarCapture::Capture
                } else {
                    RootVarCapture::Ignore
                };

                let _ = parser.parse_nested_block(|nested| {
                    if is_nested_container {
                        walk_css_rules(
                            nested,
                            line_offset,
                            pass_mode,
                            root_vars,
                            state,
                            file,
                            disabled,
                            findings,
                        );
                    } else if !is_keyframes {
                        parse_declaration_block(
                            nested,
                            line_offset,
                            capture,
                            root_vars,
                            state,
                            if pass_mode == CssPassMode::CollectMeta {
                                None
                            } else {
                                file
                            },
                            disabled,
                            findings,
                        );
                    }
                    Ok::<(), cssparser::ParseError<()>>(())
                });

                pending_at_rule = None;
                prelude_start = parser.position();
            }
            _ => {}
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "Declaration block parser evaluates paired properties inside a single CSS block"
)]
fn parse_declaration_block(
    parser: &mut Parser<'_>,
    line_offset: usize,
    capture_root_vars: RootVarCapture,
    root_vars: &BTreeMap<String, Color>,
    state: &mut CssScanState,
    file: Option<&ScannedFile>,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let mut fg_color: Option<(Color, usize, String)> = None;
    let mut bg_color: Option<(Color, usize, String)> = None;
    let mut vh_hits: Vec<(usize, String)> = Vec::new();
    let mut has_dvh = false;

    while !parser.is_exhausted() {
        let decl_line = source_line(parser, line_offset);
        let prop_name = match parser.next() {
            Ok(Token::Ident(ident)) => ident.to_string(),
            Ok(Token::Semicolon) => continue,
            Ok(_) => {
                skip_to_semicolon(parser);
                continue;
            }
            Err(_) => break,
        };

        if !matches!(parser.next(), Ok(Token::Colon)) {
            skip_to_semicolon(parser);
            continue;
        }

        let val_start = parser.position();
        let mut val_end = val_start;
        while let Ok(tok) = parser.next() {
            match tok {
                Token::Semicolon => break,
                Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock => {
                    let _ = parser.parse_nested_block(|nested| {
                        while nested.next().is_ok() {}
                        Ok::<(), cssparser::ParseError<()>>(())
                    });
                    val_end = parser.position();
                }
                _ => {
                    val_end = parser.position();
                }
            }
        }
        let raw_val = parser.slice(val_start..val_end).trim();
        let clean_val = strip_important(raw_val);
        let prop_lower = prop_name.to_ascii_lowercase();
        let val_lower = clean_val.to_ascii_lowercase();

        if capture_root_vars == RootVarCapture::Capture && prop_name.starts_with("--") {
            if let Some(color) = resolve_css_color(clean_val, root_vars) {
                state.root_vars.insert(prop_name, color);
            }
            continue;
        }

        let Some(scanned_file) = file else {
            continue;
        };

        if prop_lower == "color" {
            if let Some(c) = resolve_css_color(clean_val, root_vars) {
                fg_color = Some((c, decl_line, clean_val.to_string()));
            }
        } else if prop_lower == "background-color" || prop_lower == "background" {
            if let Some(c) = extract_solid_bg_color(clean_val, root_vars) {
                bg_color = Some((c, decl_line, clean_val.to_string()));
            }
            if !disabled.contains("UI_DEFAULT_AI_GRADIENT")
                && is_default_ai_gradient(clean_val, root_vars)
            {
                findings.push(ui_finding(
                    "UI_DEFAULT_AI_GRADIENT",
                    scanned_file,
                    decl_line,
                    "Uses a generic blue/indigo-to-purple/pink/cyan gradient treatment."
                        .to_string(),
                    "Blue-purple and cyan-purple gradients are the most common AI default palette tell.",
                    "Derive backgrounds from your `DESIGN.md` palette tokens instead of default gradients.",
                    &format!("{prop_name}: {clean_val}"),
                ));
            }
        } else if prop_lower == "background-image" {
            if !disabled.contains("UI_DEFAULT_AI_GRADIENT")
                && is_default_ai_gradient(clean_val, root_vars)
            {
                findings.push(ui_finding(
                    "UI_DEFAULT_AI_GRADIENT",
                    scanned_file,
                    decl_line,
                    "Uses a generic blue/indigo-to-purple/pink/cyan gradient treatment."
                        .to_string(),
                    "Blue-purple and cyan-purple gradients are the most common AI default palette tell.",
                    "Derive backgrounds from your `DESIGN.md` palette tokens instead of default gradients.",
                    &format!("{prop_name}: {clean_val}"),
                ));
            }
        } else if prop_lower == "outline"
            && (val_lower == "none" || val_lower == "0" || val_lower == "0px")
        {
            state
                .outline_none_hits
                .push((decl_line, format!("{prop_name}: {clean_val}")));
        } else if matches!(prop_lower.as_str(), "animation" | "animation-name")
            && val_lower != "none"
        {
            state
                .animation_hits
                .push((decl_line, format!("{prop_name}: {clean_val}")));
        } else if matches!(
            prop_lower.as_str(),
            "backdrop-filter" | "-webkit-backdrop-filter"
        ) && val_lower.contains("blur(")
        {
            state
                .backdrop_blur_hits
                .push((decl_line, format!("{prop_name}: {clean_val}")));
        } else if matches!(prop_lower.as_str(), "height" | "min-height") {
            if val_lower.contains("100dvh") {
                has_dvh = true;
            } else if val_lower == "100vh" {
                vh_hits.push((decl_line, format!("{prop_name}: {clean_val}")));
            }
        } else if !disabled.contains("UI_TRANSITION_ALL")
            && ((prop_lower == "transition-property" && has_all_transition_token(&val_lower))
                || (prop_lower == "transition" && has_all_transition_token(&val_lower)))
        {
            findings.push(ui_finding(
                "UI_TRANSITION_ALL",
                scanned_file,
                decl_line,
                format!("Animates `all` properties via `{prop_name}: {clean_val}`."),
                "Transitioning `all` triggers layout/paint work on unrelated properties and causes janky frames.",
                "List only composited properties explicitly (e.g. `transition: transform 150ms ease, opacity 150ms ease`).",
                &format!("{prop_name}: {clean_val}"),
            ));
        }
    }

    let Some(scanned_file) = file else {
        return;
    };

    if !disabled.contains("UI_WCAG_LOW_CONTRAST")
        && let (Some((fg, fg_line, fg_raw)), Some((bg, _, bg_raw))) = (fg_color, bg_color)
        && fg.a >= 0.9
        && bg.a >= 0.9
    {
        let ratio = wcag_contrast_ratio(&fg, &bg);
        if ratio < WCAG_AA_NORMAL_TEXT {
            findings.push(ui_finding(
                "UI_WCAG_LOW_CONTRAST",
                scanned_file,
                fg_line,
                format!(
                    "Color pair `{fg_raw}` on `{bg_raw}` has WCAG contrast {ratio:.2}:1 (minimum 4.50:1 for normal text)."
                ),
                "Contrast below 4.5:1 fails WCAG 2.x AA legibility for low-vision users and bright screens.",
                "Adjust foreground or background luminance until the contrast ratio is at least 4.5:1.",
                &format!("color: {fg_raw}; background: {bg_raw}"),
            ));
        }
    }

    if !disabled.contains("UI_FULL_VIEWPORT_100VH") && !has_dvh {
        for (line, snippet) in vh_hits {
            findings.push(ui_finding(
                "UI_FULL_VIEWPORT_100VH",
                scanned_file,
                line,
                "Uses `100vh` without a `100dvh` fallback, which overflows mobile browser toolbars."
                    .to_string(),
                "Mobile viewport chrome makes `100vh` taller than the visible screen and pushes controls off-screen.",
                "Use `100dvh` (or `min-height: 100dvh`) or size the container to its content (`auto`).",
                &snippet,
            ));
        }
    }
}

fn skip_to_semicolon(parser: &mut Parser<'_>) {
    while let Ok(tok) = parser.next() {
        if matches!(tok, Token::Semicolon) {
            break;
        }
    }
}

fn source_line(parser: &Parser<'_>, line_offset: usize) -> usize {
    let zero_based = usize::try_from(parser.current_source_location().line).unwrap_or(0);
    line_offset + zero_based + 1
}

fn strip_important(val: &str) -> &str {
    val.split("!important").next().unwrap_or(val).trim()
}

/// Resolves a CSS Color 4 literal or `var(--token)` against `:root` custom properties.
pub(crate) fn resolve_css_color(raw: &str, root_vars: &BTreeMap<String, Color>) -> Option<Color> {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed
        .strip_prefix("var(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let mut parts = inner.splitn(2, ',');
        let var_name = parts.next()?.trim();
        if let Some(found) = root_vars.get(var_name) {
            return Some(*found);
        }
        return parts
            .next()
            .and_then(|fb| csscolorparser::parse(fb.trim()).ok());
    }
    csscolorparser::parse(trimmed).ok()
}

fn extract_solid_bg_color(raw: &str, root_vars: &BTreeMap<String, Color>) -> Option<Color> {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("gradient(")
        || lower.contains("url(")
        || lower == "none"
        || lower == "transparent"
    {
        return None;
    }
    resolve_css_color(raw, root_vars).or_else(|| {
        raw.split_whitespace()
            .find_map(|part| resolve_css_color(part, root_vars))
    })
}

/// Computes the exact WCAG 2.x contrast ratio `(L1 + 0.05) / (L2 + 0.05)` using
/// `csscolorparser::Color::to_linear_rgba`.
#[must_use]
pub(crate) fn wcag_contrast_ratio(fg: &Color, bg: &Color) -> f64 {
    let l1 = relative_luminance(fg);
    let l2 = relative_luminance(bg);
    let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (hi + 0.05) / (lo + 0.05)
}

fn relative_luminance(color: &Color) -> f64 {
    let [r, g, b, _] = color.to_linear_rgba();
    0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)
}

/// Detects blue/indigo-to-purple/pink/cyan gradients using parsed CSS color stops.
fn is_default_ai_gradient(raw: &str, root_vars: &BTreeMap<String, Color>) -> bool {
    let lower = raw.to_ascii_lowercase();
    if !(lower.contains("linear-gradient(") || lower.contains("radial-gradient(")) {
        return false;
    }
    let Some(start) = raw.find('(') else {
        return false;
    };
    let inner = raw[start + 1..].trim_end_matches(')');
    let mut has_blue_indigo = false;
    let mut has_purple_pink_cyan = false;

    for segment in inner.split(',') {
        let token = segment.split_whitespace().next().unwrap_or("");
        let Some(color) = resolve_css_color(token, root_vars) else {
            continue;
        };
        let Some((hue, sat)) = rgb_hue_and_saturation(&color) else {
            continue;
        };
        if sat < 0.35 {
            continue;
        }
        if (210.0..=262.0).contains(&hue) {
            has_blue_indigo = true;
        } else if (263.0..=335.0).contains(&hue) || (175.0..=205.0).contains(&hue) {
            has_purple_pink_cyan = true;
        }
    }
    has_blue_indigo && has_purple_pink_cyan
}

fn rgb_hue_and_saturation(color: &Color) -> Option<(f64, f64)> {
    let [r8, g8, b8, a8] = color.to_rgba8();
    if a8 < 128 {
        return None;
    }
    let r = f64::from(r8) / 255.0;
    let g = f64::from(g8) / 255.0;
    let b = f64::from(b8) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    if delta < 0.001 {
        return Some((0.0, 0.0));
    }
    let l = f64::midpoint(max, min);
    let sat = if l > 0.5 {
        delta / (2.0 - max - min)
    } else {
        delta / (max + min)
    };
    let mut hue = if (max - r).abs() < f64::EPSILON {
        60.0 * (((g - b) / delta) % 6.0)
    } else if (max - g).abs() < f64::EPSILON {
        60.0 * (((b - r) / delta) + 2.0)
    } else {
        60.0 * (((r - g) / delta) + 4.0)
    };
    if hue < 0.0 {
        hue += 360.0;
    }
    Some((hue, sat))
}

fn has_all_transition_token(val_lower: &str) -> bool {
    val_lower
        .split(',')
        .any(|segment| segment.split_whitespace().next() == Some("all"))
}

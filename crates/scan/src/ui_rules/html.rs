//! Library-backed HTML5 DOM (`scraper` / `html5ever`) and JSX/TSX markup scanner for
//! accessibility, semantic controls, copywriting clichés, decorative emojis, and embedded CSS.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use scraper::{Html, Selector};
use unsloppy_schema::types::Finding;

use crate::walker::ScannedFile;

use super::css::{scan_css_stylesheet, scan_inline_style};
use super::shared::{find_ai_copy_phrase, find_decorative_emoji, ui_finding};

fn cached_selector<'a>(slot: &'a OnceLock<Option<Selector>>, css: &str) -> Option<&'a Selector> {
    slot.get_or_init(|| Selector::parse(css).ok()).as_ref()
}

/// Scans an HTML5 document via `scraper::Html::parse_document`.
pub(crate) fn scan_html_document(
    file: &ScannedFile,
    content: &str,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    let doc = Html::parse_document(content);
    let lower_full = content.to_ascii_lowercase();
    check_html_lang(file, content, &doc, &lower_full, disabled, findings);
    check_clickable_non_semantic(file, content, &doc, disabled, findings);
    check_unlabeled_icon_buttons(file, content, &doc, disabled, findings);
    check_missing_img_alt(file, content, &doc, disabled, findings);
    check_unlabeled_form_controls(file, content, &doc, disabled, findings);
    scan_html_headings_and_tabindex(file, content, &doc, disabled, findings);
    scan_html_styles_and_copy(file, content, &doc, disabled, findings);
}

fn has_non_empty_aria_or_title(el: &scraper::ElementRef<'_>) -> bool {
    el.attr("aria-label").is_some_and(|v| !v.trim().is_empty())
        || el
            .attr("aria-labelledby")
            .is_some_and(|v| !v.trim().is_empty())
        || el.attr("title").is_some_and(|v| !v.trim().is_empty())
}

fn check_html_lang(
    file: &ScannedFile,
    content: &str,
    doc: &Html,
    lower_full: &str,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if disabled.contains("UI_HTML_NO_LANG") || !lower_full.contains("<!doctype html") {
        return;
    }
    static SEL_HTML: OnceLock<Option<Selector>> = OnceLock::new();
    if let Some(sel) = cached_selector(&SEL_HTML, "html")
        && let Some(html_el) = doc.select(sel).next()
        && html_el.attr("lang").is_none_or(|v| v.trim().is_empty())
    {
        let line = find_line_containing(content, "<html").unwrap_or(1);
        findings.push(ui_finding(
            "UI_HTML_NO_LANG",
            file,
            line,
            "HTML document is missing a `lang` attribute on `<html>`.".to_string(),
            "Screen readers need `<html lang=\"...\">` to select the right voice and pronunciation rules (WCAG 3.1.1).",
            "Add a BCP 47 language code to the root tag, e.g. `<html lang=\"en\">`.",
            "<html>",
        ));
    }
}

fn check_clickable_non_semantic(
    file: &ScannedFile,
    content: &str,
    doc: &Html,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if disabled.contains("UI_DIV_SPAN_ONCLICK") {
        return;
    }
    static SEL_CLICKABLE: OnceLock<Option<Selector>> = OnceLock::new();
    let Some(sel) = cached_selector(&SEL_CLICKABLE, "div[onclick], span[onclick], a[href=\"#\"]")
    else {
        return;
    };
    for el in doc.select(sel) {
        let has_button_role = el
            .attr("role")
            .is_some_and(|r| r.eq_ignore_ascii_case("button"));
        let has_key = el.attr("onkeydown").is_some() || el.attr("onkeyup").is_some();
        if has_button_role && has_key {
            continue;
        }
        let tag = el.value().name();
        let needle = if tag == "a" { "href=\"#\"" } else { "onclick" };
        let line = find_line_containing(content, needle).unwrap_or(1);
        findings.push(ui_finding(
            "UI_DIV_SPAN_ONCLICK",
            file,
            line,
            format!("Non-semantic `<{tag}>` handles click interaction without button semantics and keyboard support."),
            "Divs, spans, and `href=\"#\"` links drop out of keyboard navigation and screen-reader control roles.",
            "Replace with `<button type=\"button\">` for actions, or add `role=\"button\"`, `tabindex=\"0\"`, and keyboard handlers.",
            &format!("<{tag} {needle}>"),
        ));
    }
}

fn check_unlabeled_icon_buttons(
    file: &ScannedFile,
    content: &str,
    doc: &Html,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if disabled.contains("UI_UNLABELED_ICON_BUTTON") {
        return;
    }
    static SEL_BUTTON: OnceLock<Option<Selector>> = OnceLock::new();
    static SEL_SVG: OnceLock<Option<Selector>> = OnceLock::new();
    let (Some(btn_sel), Some(svg_sel)) = (
        cached_selector(&SEL_BUTTON, "button"),
        cached_selector(&SEL_SVG, "svg"),
    ) else {
        return;
    };
    for btn in doc.select(btn_sel) {
        if btn.select(svg_sel).next().is_none() {
            continue;
        }
        let visible_text: String = btn.text().collect();
        if visible_text.trim().is_empty() && !has_non_empty_aria_or_title(&btn) {
            let line = find_line_containing(content, "<button").unwrap_or(1);
            findings.push(ui_finding(
                "UI_UNLABELED_ICON_BUTTON",
                file,
                line,
                "Icon-only `<button>` contains `<svg>` with no visible text, `aria-label`, `aria-labelledby`, or `title`."
                    .to_string(),
                "Screen readers announce unlabeled icon buttons only as \"button\" and voice control cannot invoke them.",
                "Add `aria-label=\"...\"` describing the button action and `aria-hidden=\"true\"` on the `<svg>`.",
                "<button><svg>...</svg></button>",
            ));
        }
    }
}

fn check_missing_img_alt(
    file: &ScannedFile,
    content: &str,
    doc: &Html,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if disabled.contains("UI_MISSING_IMG_ALT") {
        return;
    }
    static SEL_IMG: OnceLock<Option<Selector>> = OnceLock::new();
    let Some(sel) = cached_selector(&SEL_IMG, "img") else {
        return;
    };
    for img in doc.select(sel) {
        if img.attr("alt").is_none()
            && img
                .attr("aria-hidden")
                .is_none_or(|v| !v.eq_ignore_ascii_case("true"))
            && img
                .attr("role")
                .is_none_or(|v| !matches!(v.to_ascii_lowercase().as_str(), "presentation" | "none"))
        {
            let src = img.attr("src").unwrap_or("");
            let needle = if src.is_empty() { "<img" } else { src };
            let line = find_line_containing(content, needle).unwrap_or(1);
            findings.push(ui_finding(
                "UI_MISSING_IMG_ALT",
                file,
                line,
                "`<img>` element is missing an `alt` attribute (WCAG 1.1.1).".to_string(),
                "Screen readers read raw filenames or skip image meaning when `alt` is omitted.",
                "Add descriptive `alt=\"...\"` text, or `alt=\"\"` for purely decorative images.",
                if src.is_empty() { "<img>" } else { src },
            ));
        }
    }
}

fn check_unlabeled_form_controls(
    file: &ScannedFile,
    content: &str,
    doc: &Html,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if disabled.contains("UI_UNLABELED_FORM_CONTROL") {
        return;
    }
    static SEL_LABEL_FOR: OnceLock<Option<Selector>> = OnceLock::new();
    static SEL_CONTROLS: OnceLock<Option<Selector>> = OnceLock::new();
    let mut labeled_ids = BTreeSet::new();
    if let Some(lbl_sel) = cached_selector(&SEL_LABEL_FOR, "label[for]") {
        for lbl in doc.select(lbl_sel) {
            if let Some(target_id) = lbl.attr("for")
                && !target_id.trim().is_empty()
            {
                labeled_ids.insert(target_id.trim().to_string());
            }
        }
    }
    let Some(ctrl_sel) = cached_selector(&SEL_CONTROLS, "input, select, textarea") else {
        return;
    };
    for ctrl in doc.select(ctrl_sel) {
        let tag = ctrl.value().name();
        if tag == "input"
            && ctrl.attr("type").is_some_and(|t| {
                matches!(
                    t.to_ascii_lowercase().as_str(),
                    "hidden" | "submit" | "button" | "reset" | "image"
                )
            })
        {
            continue;
        }
        let has_explicit_label = ctrl
            .attr("id")
            .is_some_and(|id| labeled_ids.contains(id.trim()));
        let has_ancestor_label = ctrl.ancestors().any(|anc| {
            anc.value()
                .as_element()
                .is_some_and(|e| e.name().eq_ignore_ascii_case("label"))
        });
        if !has_explicit_label && !has_ancestor_label && !has_non_empty_aria_or_title(&ctrl) {
            let needle = ctrl
                .attr("name")
                .or_else(|| ctrl.attr("id"))
                .or_else(|| ctrl.attr("placeholder"))
                .unwrap_or(tag);
            let line = find_line_containing(content, needle).unwrap_or(1);
            findings.push(ui_finding(
                "UI_UNLABELED_FORM_CONTROL",
                file,
                line,
                format!("Form control `<{tag}>` has no associated `<label>`, `aria-label`, or `aria-labelledby`."),
                "Placeholder text disappears on input and is not a reliable accessible name (WCAG 1.3.1 / 3.3.2).",
                "Pair the control with `<label for=\"...\">`, wrap it in `<label>`, or add `aria-label`.",
                &format!("<{tag} ...>"),
            ));
        }
    }
}

fn scan_html_headings_and_tabindex(
    file: &ScannedFile,
    content: &str,
    doc: &Html,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if !disabled.contains("UI_SKIPPED_HEADING_LEVEL") {
        static SEL_HEADINGS: OnceLock<Option<Selector>> = OnceLock::new();
        if let Some(h_sel) = cached_selector(&SEL_HEADINGS, "h1, h2, h3, h4, h5, h6") {
            let mut prev_level: Option<u8> = None;
            for heading in doc.select(h_sel) {
                let tag = heading.value().name();
                let level = tag
                    .as_bytes()
                    .get(1)
                    .and_then(|b| b.checked_sub(b'0'))
                    .unwrap_or(0);
                if level == 0 {
                    continue;
                }
                if let Some(prev) = prev_level
                    && level > prev + 1
                {
                    let text: String = heading.text().collect();
                    let trimmed = text.trim();
                    let needle = if trimmed.is_empty() { tag } else { trimmed };
                    let line = find_line_containing(content, needle).unwrap_or(1);
                    findings.push(ui_finding(
                        "UI_SKIPPED_HEADING_LEVEL",
                        file,
                        line,
                        format!("Heading `<h{level}>` skips level(s) after `<h{prev}>` (WCAG 1.3.1)."),
                        "Skipping heading ranks breaks document outlines and screen-reader landmark navigation.",
                        "Use sequential heading ranks (`h1` -> `h2` -> `h3`) and control visual size with CSS.",
                        &format!("<h{level}>{trimmed}</h{level}>"),
                    ));
                }
                prev_level = Some(level);
            }
        }
    }

    if !disabled.contains("UI_POSITIVE_TABINDEX") {
        static SEL_TABINDEX: OnceLock<Option<Selector>> = OnceLock::new();
        if let Some(ti_sel) = cached_selector(&SEL_TABINDEX, "[tabindex]") {
            for el in doc.select(ti_sel) {
                if let Some(raw_ti) = el.attr("tabindex")
                    && let Ok(val) = raw_ti.trim().parse::<i32>()
                    && val > 0
                {
                    let needle = format!("tabindex=\"{raw_ti}\"");
                    let line = find_line_containing(content, &needle)
                        .or_else(|| find_line_containing(content, "tabindex"))
                        .unwrap_or(1);
                    findings.push(ui_finding(
                        "UI_POSITIVE_TABINDEX",
                        file,
                        line,
                        format!("Positive `tabindex=\"{val}\"` overrides natural DOM keyboard focus order (WCAG 2.4.3)."),
                        "Positive tabindex values trap or scramble Tab navigation whenever layout changes.",
                        "Use `tabindex=\"0\"` (DOM order) or `tabindex=\"-1\"` (programmatic focus only) and fix DOM order instead.",
                        &needle,
                    ));
                }
            }
        }
    }
}

fn scan_html_styles_and_copy(
    file: &ScannedFile,
    content: &str,
    doc: &Html,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    static SEL_STYLE: OnceLock<Option<Selector>> = OnceLock::new();
    static SEL_INLINE_STYLE: OnceLock<Option<Selector>> = OnceLock::new();
    static SEL_COPY: OnceLock<Option<Selector>> = OnceLock::new();

    // Analyze embedded `<style>` blocks using `cssparser` + `csscolorparser`.
    if let Some(style_sel) = cached_selector(&SEL_STYLE, "style") {
        let mut search_from = 0usize;
        for style_el in doc.select(style_sel) {
            let css_text: String = style_el.text().collect();
            if css_text.trim().is_empty() {
                continue;
            }
            let offset = find_block_line_offset(content, &css_text, &mut search_from);
            scan_css_stylesheet(file, &css_text, offset, disabled, findings);
        }
    }

    // Analyze inline `style="..."` attributes.
    if let Some(inline_sel) = cached_selector(&SEL_INLINE_STYLE, "[style]") {
        for el in doc.select(inline_sel) {
            if let Some(style_val) = el.attr("style")
                && !style_val.trim().is_empty()
            {
                let line = find_line_containing(content, style_val).unwrap_or(1);
                scan_inline_style(file, style_val, line, disabled, findings);
            }
        }
    }

    // Check visible text nodes for AI copy clichés and decorative emojis.
    if let Some(copy_sel) = cached_selector(
        &SEL_COPY,
        "h1, h2, h3, h4, h5, h6, button, p, label, a, li, title, span",
    ) {
        let mut seen_copy_lines = BTreeSet::new();
        let mut seen_emoji_lines = BTreeSet::new();
        for el in doc.select(copy_sel) {
            let text: String = el.text().collect();
            let trimmed = text.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !disabled.contains("UI_COPY_AI_CLICHES")
                && let Some(phrase) = find_ai_copy_phrase(trimmed)
            {
                let line = find_line_containing(content, phrase).unwrap_or(1);
                if seen_copy_lines.insert(line) {
                    findings.push(ui_finding(
                        "UI_COPY_AI_CLICHES",
                        file,
                        line,
                        format!("UI copy contains generated cliché or chatbot artifact `{phrase}`."),
                        "Empty marketing buzzwords and chatbot phrasing weaken credibility and obscure what the product does.",
                        "Rewrite the sentence in plain, concrete language describing actual behavior.",
                        trimmed,
                    ));
                }
            }
            if !disabled.contains("UI_DECORATIVE_EMOJI")
                && let Some(emoji) = find_decorative_emoji(trimmed)
            {
                let mut buf = [0u8; 4];
                let emoji_str = emoji.encode_utf8(&mut buf);
                let line = find_line_containing(content, emoji_str).unwrap_or(1);
                if seen_emoji_lines.insert(line) {
                    findings.push(ui_finding(
                        "UI_DECORATIVE_EMOJI",
                        file,
                        line,
                        format!("Decorative AI-default emoji `{emoji}` used in UI markup."),
                        "Scattered decorative emojis clutter interface hierarchy and read as generated template text.",
                        "Remove the emoji and let clear labels or deliberate vector icons carry meaning.",
                        trimmed,
                    ));
                }
            }
        }
    }
}

pub(super) fn find_line_containing(content: &str, needle: &str) -> Option<usize> {
    let needle_lower = needle.to_ascii_lowercase();
    content
        .lines()
        .enumerate()
        .find(|(_, line)| line.to_ascii_lowercase().contains(&needle_lower))
        .map(|(idx, _)| idx + 1)
}

fn find_block_line_offset(content: &str, snippet: &str, cursor: &mut usize) -> usize {
    let first_non_empty = snippet
        .lines()
        .find(|l| !l.trim().is_empty())
        .map_or("", str::trim);
    if first_non_empty.is_empty() {
        return 0;
    }
    let slice = content.get(*cursor..).unwrap_or("");
    if let Some(rel_idx) = slice.find(first_non_empty) {
        let abs_idx = *cursor + rel_idx;
        *cursor = abs_idx + first_non_empty.len();
        content
            .get(..abs_idx)
            .unwrap_or("")
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::walker::new_scanned_file;
    use unsloppy_schema::types::{FileScope, Lang};

    #[test]
    fn scan_html_document_reports_accessibility_defects_and_honors_disabled_rules() {
        let html = r#"<!doctype html>
<html>
  <body>
    <div onclick="go()">Go</div>
    <button><svg></svg></button>
    <img src="banner.png">
    <input name="email">
    <style>body { color: #777; }</style>
  </body>
</html>
"#;
        let file = new_scanned_file(
            "index.html".to_string(),
            "index.html".into(),
            Lang::TypeScript,
            FileScope::Production,
        );
        let mut findings = Vec::new();
        scan_html_document(&file, html, &BTreeSet::new(), &mut findings);
        let ids: BTreeSet<&str> = findings.iter().map(|f| f.rule_id.as_str()).collect();
        for expected in [
            "UI_HTML_NO_LANG",
            "UI_DIV_SPAN_ONCLICK",
            "UI_UNLABELED_ICON_BUTTON",
            "UI_MISSING_IMG_ALT",
            "UI_UNLABELED_FORM_CONTROL",
        ] {
            assert!(ids.contains(expected), "missing {expected} in {ids:?}");
        }

        let disabled: BTreeSet<&str> = ["UI_HTML_NO_LANG"].into_iter().collect();
        let mut filtered = Vec::new();
        scan_html_document(&file, html, &disabled, &mut filtered);
        assert!(filtered.iter().all(|f| f.rule_id != "UI_HTML_NO_LANG"));
    }

    #[test]
    fn find_block_line_offset_handles_out_of_bounds_cursor() {
        let mut cursor = 999;
        assert_eq!(find_block_line_offset("a\nb\n", "b", &mut cursor), 0);
    }
}

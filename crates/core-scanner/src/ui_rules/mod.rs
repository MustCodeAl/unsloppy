//! Native D0 UI, accessibility, WCAG 2.x contrast, responsive layout, copywriting,
//! and code-comment hygiene checks backed by `cssparser`, `csscolorparser`, and `scraper`.

mod comments;
mod css;
mod html;
mod jsx;

use std::collections::BTreeSet;

use core_contract::types::{FileScope, Finding, Layer, Severity};

use crate::walker::ScannedFile;

pub(crate) use self::comments::scan_comment_slop;
pub(crate) use self::css::scan_css_stylesheet;
pub(crate) use self::html::scan_html_document;
pub(crate) use self::jsx::scan_jsx_markup;

/// Returns `true` if `rel` is a UI/stylesheet/markup file scanned by native UI rules.
#[must_use]
pub(crate) fn is_ui_asset_path(rel: &str) -> bool {
    let ext = file_extension(rel);
    matches!(
        ext,
        "html" | "htm" | "css" | "scss" | "sass" | "vue" | "svelte" | "astro"
    )
}

/// Runs native UI, accessibility, WCAG contrast, responsive layout, copy, and comment checks.
pub(crate) fn scan_ui_and_copy_file(
    file: &ScannedFile,
    content: &str,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) {
    if file.scope == FileScope::Test || file.scope == FileScope::Bench || file.is_manifest {
        return;
    }

    let ext = file_extension(&file.rel_path);
    match ext {
        "css" | "scss" | "sass" => {
            scan_css_stylesheet(file, content, 0, disabled, findings);
            if !disabled.contains("CORE_COMMENT_SLOP") {
                scan_comment_slop(file, content, findings);
            }
        }
        "html" | "htm" => {
            scan_html_document(file, content, disabled, findings);
        }
        "jsx" | "tsx" | "vue" | "svelte" | "astro" => {
            scan_jsx_markup(file, content, disabled, findings);
            if !disabled.contains("CORE_COMMENT_SLOP") {
                scan_comment_slop(file, content, findings);
            }
        }
        "rs" | "go" | "ts" | "js" | "mjs" | "cjs" if !disabled.contains("CORE_COMMENT_SLOP") => {
            scan_comment_slop(file, content, findings);
        }
        _ => {}
    }
}

pub(crate) fn file_extension(rel: &str) -> &str {
    let name = rel.rsplit_once('/').map_or(rel, |(_, n)| n);
    name.rsplit_once('.').map_or("", |(_, e)| e)
}

pub(crate) fn ui_finding(
    rule_id: &str,
    file: &ScannedFile,
    line: usize,
    what: String,
    why: &str,
    fix: &str,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: rule_id.to_string(),
        lang: file.lang,
        layer: Layer::StaticD0,
        severity: Severity::Warning,
        file: file.rel_path.clone(),
        line: line.max(1),
        what,
        why: why.to_string(),
        fix: fix.to_string(),
        snippet: snippet.trim().chars().take(140).collect(),
    }
}

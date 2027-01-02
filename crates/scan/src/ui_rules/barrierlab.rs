//! Pure-Rust browser-free WCAG 2.2 accessibility (`a11y-static`) and HTML5 conformance
//! (`html-conform`) analysis backed by `a11y-report`, with path-traversal-safe local CSS loading.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use a11y_report::{Outcome, Severity as ReportSeverity};
use a11y_static::{Environment, Locale, Page, Sheet, StylesheetRef};
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

use crate::walker::ScannedFile;

const MAX_LOCAL_CSS_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Default)]
pub(crate) struct BarrierLabCoverage {
    pub(crate) ran: bool,
    covered_legacy_rules: BTreeSet<&'static str>,
}

impl BarrierLabCoverage {
    fn record_rule(&mut self, raw_rule: &str) {
        let lower = raw_rule.to_ascii_lowercase();
        if lower.contains("alt") && lower.contains("img") || lower.starts_with("images/alt") {
            self.covered_legacy_rules.insert("UI_MISSING_IMG_ALT");
        }
        if lower.contains("lang") && (lower.contains("html") || lower.contains("document")) {
            self.covered_legacy_rules.insert("UI_HTML_NO_LANG");
        }
        if lower.contains("label")
            && (lower.contains("form") || lower.contains("input") || lower.contains("control"))
        {
            self.covered_legacy_rules
                .insert("UI_UNLABELED_FORM_CONTROL");
        }
        if lower.contains("button") && (lower.contains("name") || lower.contains("label")) {
            self.covered_legacy_rules.insert("UI_UNLABELED_ICON_BUTTON");
        }
        if lower.contains("heading") && (lower.contains("order") || lower.contains("skip")) {
            self.covered_legacy_rules.insert("UI_SKIPPED_HEADING_LEVEL");
        }
        if lower.contains("tabindex") {
            self.covered_legacy_rules.insert("UI_POSITIVE_TABINDEX");
        }
        if lower.contains("contrast") {
            self.covered_legacy_rules.insert("UI_WCAG_LOW_CONTRAST");
        }
    }

    pub(crate) fn suppresses_legacy_rule(&self, rule_id: &str) -> bool {
        self.ran && self.covered_legacy_rules.contains(rule_id)
    }
}

/// Scans an HTML5 document in-process using `a11y-static` (with local relative `<link>` CSS resolution)
/// and `html-conform`, converting `Fail` and `Review` findings into unified `Finding` records.
pub(crate) fn scan_html_with_barrierlab(
    file: &ScannedFile,
    content: &str,
    disabled: &BTreeSet<&str>,
    findings: &mut Vec<Finding>,
) -> BarrierLabCoverage {
    let mut coverage = BarrierLabCoverage {
        ran: true,
        ..BarrierLabCoverage::default()
    };
    let lines: Vec<&str> = content.lines().collect();

    let page = Page::parse(content);
    let sheets = load_local_stylesheets(file, &page);
    let a11y_rep = page.audit(&sheets, Environment::default(), Locale::En);
    if !disabled.contains("UI_A11Y_STATIC") {
        for raw in &a11y_rep.findings {
            let Some(converted) =
                convert_report_finding(file, content, &lines, raw, "UI_A11Y_", &mut coverage)
            else {
                continue;
            };
            if !disabled.contains(converted.rule_id.as_str()) {
                findings.push(converted);
            }
        }
    }

    if !disabled.contains("UI_HTML_CONFORM")
        && let Ok(checked) = html_conform::check(content)
    {
        let conform_rep = checked.to_report();
        for raw in &conform_rep.findings {
            let Some(converted) =
                convert_report_finding(file, content, &lines, raw, "UI_HTML_", &mut coverage)
            else {
                continue;
            };
            if !disabled.contains(converted.rule_id.as_str()) {
                findings.push(converted);
            }
        }
    }
    coverage
}

/// Rule specification synthesized from BarrierLab's `a11y-static` and `html-conform` catalogs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarrierLabRuleInfo {
    /// Canonical `UI_A11Y_*` or `UI_HTML_*` rule identifier.
    pub id: String,
    /// Associated language family (`Lang::Agnostic`).
    pub lang: Lang,
    /// Verification layer (`Layer::StaticD0`).
    pub layer: Layer,
    /// Default severity (`Error` or `Warning`).
    pub default_severity: Severity,
    /// One-line rule summary.
    pub summary: String,
    /// Why the violation matters.
    pub why: String,
    /// Concrete remediation fix.
    pub fix: String,
}

fn make_barrierlab_info(
    id: String,
    default_severity: Severity,
    summary: String,
    why: String,
    fix: String,
) -> BarrierLabRuleInfo {
    BarrierLabRuleInfo {
        id,
        lang: Lang::Agnostic,
        layer: Layer::StaticD0,
        default_severity,
        summary,
        why,
        fix,
    }
}

/// Resolves metadata for a normalized `UI_HTML_*` or `UI_A11Y_*` BarrierLab rule identifier.
#[must_use]
pub fn lookup_barrierlab_rule_info(rule_id: &str) -> Option<BarrierLabRuleInfo> {
    let upper = rule_id.trim().to_ascii_uppercase();
    if let Some(suffix) = upper.strip_prefix("UI_HTML_") {
        let Ok(rules) = html_conform::rules() else {
            return None;
        };
        if let Some(info) = rules.iter().find(|r| normalize_suffix(&r.id) == suffix) {
            let sev = if matches!(info.outcome, Outcome::Fail) {
                Severity::Error
            } else {
                Severity::Warning
            };
            let src = info
                .normative_source
                .as_deref()
                .unwrap_or("WHATWG HTML Standard");
            let help = info
                .help_url
                .as_deref()
                .unwrap_or("https://html.spec.whatwg.org/");
            return Some(make_barrierlab_info(
                upper,
                sev,
                info.description.clone(),
                format!(
                    "HTML5 conformance violation against {src} (BarrierLab `{}`).",
                    info.id
                ),
                format!("Resolve the HTML5 structure, schema, or CSP issue per {help}."),
            ));
        }
        let summary =
            format!("HTML5 conformance rule `{suffix}` reported by BarrierLab html-conform.");
        return Some(make_barrierlab_info(
            upper, Severity::Error,
            summary,
            "HTML5 parser, schema, or CSP violations break DOM interpretation and security boundaries.".to_string(),
            "Fix the flagged HTML element, attribute, or CSP directive reported on the target line.".to_string(),
        ));
    }
    upper.strip_prefix("UI_A11Y_").map(|suffix| {
        make_barrierlab_info(
            upper.clone(), Severity::Warning,
            format!("WCAG 2.2 accessibility rule `{suffix}` reported by BarrierLab a11y-static."),
            "Accessibility and computed CSS cascade defects exclude keyboard and screen-reader users.".to_string(),
            "Follow the diagnostic WCAG criterion and remediation URL reported on the finding.".to_string(),
        )
    })
}

fn convert_report_finding(
    file: &ScannedFile,
    content: &str,
    lines: &[&str],
    raw: &a11y_report::Finding,
    prefix: &str,
    coverage: &mut BarrierLabCoverage,
) -> Option<Finding> {
    let severity = match raw.outcome {
        Outcome::Fail => Severity::Error,
        Outcome::Review => Severity::Warning,
        Outcome::Pass | Outcome::Untested => return None,
    };
    coverage.record_rule(&raw.rule_id);
    let rule_id = format!("{prefix}{}", normalize_suffix(&raw.rule_id));
    let (line, col) = resolve_line_and_col(content, lines, raw);
    let wcag_tag = format_wcag_tag(raw);
    let selector_note = trimmed_selector(raw);

    let what = match (selector_note, col) {
        (Some(sel), Some(c)) => format!(
            "{}{} (selector `{sel}`, col {c})",
            raw.message.trim(),
            wcag_tag
        ),
        (Some(sel), None) => format!("{}{} (selector `{sel}`)", raw.message.trim(), wcag_tag),
        (None, Some(c)) => format!("{}{} (col {c})", raw.message.trim(), wcag_tag),
        (None, None) => format!("{}{}", raw.message.trim(), wcag_tag),
    };
    let why = build_why(raw);
    let fix = build_fix(raw);
    let snippet = build_snippet(raw, lines, line);

    Some(Finding {
        rule_id,
        lang: file.lang,
        layer: Layer::StaticD0,
        severity,
        file: file.rel_path.clone(),
        line: line.max(1),
        what,
        why,
        fix,
        snippet,
    })
}

fn format_wcag_tag(raw: &a11y_report::Finding) -> String {
    if raw.wcag.is_empty() {
        return String::new();
    }
    let level = raw
        .wcag_level
        .map(|lvl| format!(" {lvl:?}"))
        .unwrap_or_default();
    format!(" [WCAG {}{level}]", raw.wcag.join(", "))
}

fn build_why(raw: &a11y_report::Finding) -> String {
    let sev_note = match raw.severity {
        ReportSeverity::Critical => "critical severity",
        ReportSeverity::High => "high severity",
        ReportSeverity::Medium => "medium severity",
        ReportSeverity::Low => "low severity",
    };
    if let Some(name) = non_empty_trimmed(raw.rule_name.as_deref()) {
        format!("{name} ({sev_note}; rule `{}`).", raw.rule_id)
    } else if !raw.wcag.is_empty() {
        format!(
            "Violates WCAG {} ({sev_note}; rule `{}`).",
            raw.wcag.join(", "),
            raw.rule_id
        )
    } else {
        format!(
            "Detected by BarrierLab static HTML/WCAG audit ({sev_note}; rule `{}`).",
            raw.rule_id
        )
    }
}

fn build_fix(raw: &a11y_report::Finding) -> String {
    let base = non_empty_trimmed(raw.help.as_deref().or(raw.suggestion.as_deref()))
        .map(ToString::to_string);
    let url = non_empty_trimmed(raw.help_url.as_deref());
    match (base, url) {
        (Some(msg), Some(u)) if !msg.contains(u) => format!("{msg} (see {u})"),
        (Some(msg), _) => msg,
        (None, Some(u)) => format!("Remediate `{}` per HTML5/WCAG guidance ({u}).", raw.rule_id),
        (None, None) => format!(
            "Remediate `{}` in the flagged HTML element or linked stylesheet.",
            raw.rule_id
        ),
    }
}

fn non_empty_trimmed(opt: Option<&str>) -> Option<&str> {
    opt.map(str::trim).filter(|s| !s.is_empty())
}

fn trimmed_selector(raw: &a11y_report::Finding) -> Option<&str> {
    non_empty_trimmed(raw.location.selector.as_deref())
}

fn build_snippet(raw: &a11y_report::Finding, lines: &[&str], line: usize) -> String {
    if let Some(snip) = non_empty_trimmed(raw.snippet.as_deref()) {
        return snip.chars().take(140).collect();
    }
    if let Some(sel) = trimmed_selector(raw) {
        return sel.chars().take(140).collect();
    }
    lines
        .get(line.saturating_sub(1))
        .copied()
        .unwrap_or("")
        .trim()
        .chars()
        .take(140)
        .collect()
}

fn resolve_line_and_col(
    content: &str,
    lines: &[&str],
    raw: &a11y_report::Finding,
) -> (usize, Option<usize>) {
    if let Some(pos) = raw.location.position {
        let col = (pos.column > 0).then_some(pos.column as usize);
        return ((pos.line as usize).max(1), col);
    }
    if let Some(snip) = non_empty_trimmed(raw.snippet.as_deref())
        && let Some((idx, _)) = lines
            .iter()
            .enumerate()
            .find(|(_, line)| line.contains(snip))
    {
        return (idx + 1, None);
    }
    if let Some(sel) = trimmed_selector(raw)
        && let Some(line_no) = find_selector_line(content, sel)
    {
        return (line_no, None);
    }
    (1, None)
}

fn find_selector_line(content: &str, selector: &str) -> Option<usize> {
    let last_seg = selector.split('>').next_back()?.trim();
    let probe = if let Some(hash) = last_seg.find('#') {
        let id = last_seg[hash + 1..]
            .split(['.', ':', '[', ' '])
            .next()
            .unwrap_or("");
        if id.is_empty() {
            None
        } else {
            Some(format!("id=\"{id}\""))
        }
    } else {
        let tag = last_seg.split(['.', ':', '[', ' ']).next().unwrap_or("");
        if tag.is_empty() {
            None
        } else {
            Some(format!("<{tag}"))
        }
    }?;
    super::html::find_line_containing(content, &probe)
}

fn normalize_suffix(raw: &str) -> String {
    let upper: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    upper.trim_matches('_').to_string()
}

fn load_local_stylesheets(file: &ScannedFile, page: &Page) -> Vec<Sheet> {
    let mut out = Vec::new();
    let base_dir = file.abs_path.parent();
    let repo_root = derive_repo_root(&file.abs_path, &file.rel_path);

    for href_ref in page.stylesheet_refs() {
        let StylesheetRef::Link { href, media } = href_ref else {
            continue;
        };
        let trimmed = href.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("//")
            || lower.starts_with("data:")
        {
            out.push(Sheet::inert(href));
            continue;
        }
        let clean = trimmed.split(['#', '?']).next().unwrap_or("").trim();
        if clean.is_empty() {
            continue;
        }
        let Some(sheet) =
            read_safe_local_sheet(&href, clean, media, base_dir, repo_root.as_deref())
        else {
            continue;
        };
        out.push(sheet);
    }
    out
}

fn read_safe_local_sheet(
    raw_href: &str,
    clean_rel: &str,
    media: Option<String>,
    base_dir: Option<&Path>,
    repo_root: Option<&Path>,
) -> Option<Sheet> {
    let (Some(base), Some(root)) = (base_dir, repo_root) else {
        return Some(Sheet::inert(raw_href));
    };
    let candidate = if let Some(rooted) = clean_rel.strip_prefix('/') {
        root.join(rooted)
    } else {
        base.join(clean_rel)
    };
    if fs::symlink_metadata(&candidate).is_ok_and(|m| m.file_type().is_symlink()) {
        return Some(Sheet::failed(raw_href, "refused symlink stylesheet"));
    }
    let Ok(canon_root) = fs::canonicalize(root) else {
        return Some(Sheet::inert(raw_href));
    };
    let Ok(canon_cand) = fs::canonicalize(&candidate) else {
        return Some(Sheet::failed(raw_href, "local stylesheet file not found"));
    };
    if !canon_cand.starts_with(&canon_root) {
        return Some(Sheet::failed(
            raw_href,
            "stylesheet path escapes repository root",
        ));
    }
    if fs::metadata(&canon_cand).is_ok_and(|m| m.len() > MAX_LOCAL_CSS_BYTES) {
        return Some(Sheet::failed(
            raw_href,
            "local stylesheet exceeds 2 MiB cap",
        ));
    }
    match fs::read_to_string(&canon_cand) {
        Ok(css) => {
            let mut sheet = Sheet::new(raw_href, css);
            if let Some(m) = media {
                sheet = sheet.with_media(m);
            }
            Some(sheet)
        }
        Err(err) => Some(Sheet::failed(raw_href, err.to_string())),
    }
}

fn derive_repo_root(abs_path: &Path, rel_path: &str) -> Option<PathBuf> {
    let depth = rel_path
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .count();
    let mut cur = abs_path;
    for _ in 0..depth {
        cur = cur.parent()?;
    }
    Some(cur.to_path_buf())
}

#[cfg(test)]
#[path = "barrierlab_tests.rs"]
mod tests;

//! Curated lint guidance and lenient JSON/SARIF diagnostic parsing for `deslop-please`.

use std::path::Path;

use serde_json::{Map, Value};
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

use super::util::{
    companion_fix, companion_why, extract_items_array, extract_sarif_results, first_str,
    first_usize, infer_lang_from_path, join_notes, normalize_path, normalize_rule_id,
    parse_json_value, parse_severity,
};

/// Documented built-in `deslop-please` lints (`v0.3.0+` and `v0.4.0+`).
///
/// Unknown future lints pass through dynamically without needing an entry here.
#[cfg(test)]
pub(crate) const KNOWN_LINTS: &[(&str, &str)] = &[
    ("DESLOP_PLEASE_MODULE_CYCLE", "module-cycle"),
    ("DESLOP_PLEASE_TANGLE", "tangle"),
    ("DESLOP_PLEASE_FIELD_LEAK", "field-leak"),
    ("DESLOP_PLEASE_SHALLOW_MODULE", "shallow-module"),
    ("DESLOP_PLEASE_WIDE_DIRECTORY", "wide-directory"),
    ("DESLOP_PLEASE_LONG_FILE", "long-file"),
    ("DESLOP_PLEASE_TIME_IN_TEST", "time-in-test"),
    ("DESLOP_PLEASE_REPEATED_WORK", "repeated-work"),
    ("DESLOP_PLEASE_REPEATED_LOGIC", "repeated-logic"),
];

const GENERIC_WHY: &str =
    "Detected by deslop-please structural architecture analysis (deep modules, narrow interfaces).";
const GENERIC_FIX: &str = "Refactor the module boundary or record accepted debt via `deslop-please --update-allow .deslop-please.allow`.";

/// Returns `true` for synthetic `unsloppy`-emitted `DESLOP_PLEASE_*` rules that are not CLI `--ignore` lints.
#[must_use]
pub(crate) fn is_synthetic_meta_rule(normalized_rule_id: &str) -> bool {
    normalized_rule_id == "DESLOP_PLEASE_FIXED_ALLOWED"
}

/// Returns curated `(why, fix)` guidance for documented `deslop-please` lints, or `None` for future lints.
#[must_use]
pub(crate) fn known_lint_guidance(lint: &str) -> Option<(&'static str, &'static str)> {
    match lint.trim().to_ascii_lowercase().as_str() {
        "module-cycle" => Some((
            "Cyclic module imports couple layers together and make isolated changes fragile.",
            "Break the cycle by extracting shared types or helpers into a lower leaf module.",
        )),
        "tangle" => Some((
            "Densely coupled modules with bidirectional dependencies act as one hidden monolith.",
            "Untangle the cluster into a clean one-way DAG with a narrow facade or shared leaf contract module.",
        )),
        "field-leak" => Some((
            "Exposing internal struct fields across modules leaks representation details and breaks invariants.",
            "Make leaked fields private and expose behavior through narrow methods on the owning module.",
        )),
        "shallow-module" => Some((
            "A shallow module exposes too many tiny entry points relative to its hidden logic.",
            "Merge thin pass-through wrappers into callers or deepen the module behind a simpler cohesive API.",
        )),
        "wide-directory" => Some((
            "Too many sibling files in one flat directory dilute module boundaries.",
            "Group related files into focused submodules with narrow re-exports.",
        )),
        "long-file" => Some((
            "Oversized source files mix unrelated responsibilities and slow down code reviews.",
            "Split unrelated responsibilities into cohesive submodules.",
        )),
        "time-in-test" => Some((
            "Sleeping or reading wall-clock time in tests creates slow, flaky, timing-dependent failures.",
            "Wait on an explicit condition or channel, or inject a deterministic mock clock.",
        )),
        "repeated-work" => Some((
            "Repeating the same computation or helper call on identical input wastes work and obscures data flow.",
            "Compute the value once, store it in a local binding, and reuse the result.",
        )),
        "repeated-logic" => Some((
            "Multiple functions duplicate the same control flow and logic, risking divergent bug fixes.",
            "Extract the shared logic into one cohesive helper and delegate callers to it.",
        )),
        _ => None,
    }
}

/// Resolves `(why, fix)` for a `deslop-please` diagnostic, preferring companion-supplied metadata over fallbacks.
#[must_use]
pub(crate) fn resolve_deslop_please_guidance(
    raw_lint: &str,
    obj: &Map<String, Value>,
    notes_joined: &str,
) -> (String, String) {
    let known = known_lint_guidance(raw_lint);
    let why = companion_why(obj)
        .or_else(|| known.map(|(w, _)| w.to_string()))
        .unwrap_or_else(|| GENERIC_WHY.to_string());
    let fix = companion_fix(obj)
        .or_else(|| known.map(|(_, f)| f.to_string()))
        .unwrap_or_else(|| {
            if notes_joined.is_empty() {
                GENERIC_FIX.to_string()
            } else {
                format!(
                    "Address the flagged items ({notes_joined}) or update `.deslop-please.allow`."
                )
            }
        });
    (why, fix)
}

/// Parses `deslop-please --json` (or SARIF 2.1.0) stdout into normalized `DESLOP_PLEASE_*` findings.
#[must_use]
pub(crate) fn parse_deslop_please_json_for_lang(
    root: &Path,
    stdout: &str,
    lang_filter: Option<Lang>,
) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let mut findings: Vec<Finding> =
        if let Some(items) = extract_items_array(&val, &["diagnostics", "findings", "issues"]) {
            items
                .iter()
                .filter_map(|item| parse_diagnostic(root, item))
                .collect()
        } else {
            extract_sarif_results(root, &val)
                .into_iter()
                .map(|res| {
                    let rule_id = normalize_rule_id("DESLOP_PLEASE_", &res.rule_id);
                    let empty_obj = Map::new();
                    let (fallback_why, fallback_fix) =
                        resolve_deslop_please_guidance(&res.rule_id, &empty_obj, "");
                    Finding {
                        rule_id,
                        lang: infer_lang_from_path(&res.file),
                        layer: Layer::BuildD1,
                        severity: res.severity,
                        file: res.file,
                        line: res.line,
                        what: res.message,
                        why: res.why.unwrap_or(fallback_why),
                        fix: res.fix.unwrap_or(fallback_fix),
                        snippet: res.rule_id,
                    }
                })
                .collect()
        };

    if let Some(obj) = val.as_object()
        && let Some(fixed) = first_usize(obj, &["fixed_allowed"])
        && fixed > 0
    {
        let raw_allow = first_str(obj, &["allow_path"]).unwrap_or(".deslop-please.allow");
        let allow_file = normalize_path(root, raw_allow);
        let noun = if fixed == 1 { "entry" } else { "entries" };
        let verb = if fixed == 1 { "is" } else { "are" };
        let lang = lang_filter.unwrap_or_else(|| infer_workspace_lang(root));
        findings.push(Finding {
            rule_id: "DESLOP_PLEASE_FIXED_ALLOWED".to_string(),
            lang,
            layer: Layer::BuildD1,
            severity: Severity::Warning,
            file: allow_file.clone(),
            line: 1,
            what: format!("{fixed} allowed {noun} in {allow_file} {verb} now fixed."),
            why: "Stale allowlist entries in .deslop-please.allow let resolved structural debt silently regress."
                .to_string(),
            fix: format!(
                "Run `deslop-please --update-allow {allow_file}` to prune resolved entries and tighten the allowlist."
            ),
            snippet: format!("fixed_allowed={fixed}"),
        });
    }

    findings
}

fn infer_workspace_lang(root: &Path) -> Lang {
    if root.join("Cargo.toml").is_file() {
        Lang::Rust
    } else if root.join("go.mod").is_file() || root.join("go.work").is_file() {
        Lang::Go
    } else if root.join("package.json").is_file() || root.join("tsconfig.json").is_file() {
        Lang::TypeScript
    } else {
        Lang::Agnostic
    }
}

fn parse_diagnostic(root: &Path, item: &Value) -> Option<Finding> {
    let obj = item.as_object()?;
    let raw_lint = first_str(obj, &["lint", "rule", "code"]).unwrap_or("FINDING");
    let rule_id = normalize_rule_id("DESLOP_PLEASE_", raw_lint);
    let raw_file = first_str(obj, &["file", "path"]).unwrap_or(".");
    let file = normalize_path(root, raw_file);
    let line = first_usize(obj, &["line", "start_line"])
        .unwrap_or(1)
        .max(1);
    let severity = first_str(obj, &["severity", "level"]).map_or(Severity::Warning, parse_severity);
    let message = first_str(obj, &["message", "what", "description"])
        .unwrap_or("Structural architecture issue reported by deslop-please.")
        .to_string();
    let key = first_str(obj, &["key"]).map_or("", str::trim);
    let notes_joined = join_notes(obj, 3);
    let (why, fix) = resolve_deslop_please_guidance(raw_lint, obj, &notes_joined);

    let snippet = if !key.is_empty() && !message.contains(key) && !notes_joined.contains(key) {
        if notes_joined.is_empty() {
            format!("key={key}")
        } else {
            format!("key={key}; {notes_joined}")
        }
    } else {
        notes_joined
    };

    let lang = infer_lang_from_path(&file);

    Some(Finding {
        rule_id,
        lang,
        layer: Layer::BuildD1,
        severity,
        file,
        line,
        what: message,
        why,
        fix,
        snippet,
    })
}

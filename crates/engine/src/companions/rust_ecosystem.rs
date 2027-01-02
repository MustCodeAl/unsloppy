//! Structured finding collectors & parsers for Rust ecosystem security, dependency, build, and verification
//! tools: `cargo-audit`, `cargo-outdated`, `cargo-vet`, `cargo-hakari`, `cargo-geiger`, and `cargo-anneal`.

use std::fs;
use std::path::Path;

use serde_json::Value;
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::config::{env_flag, resolve_state_file};
use unsloppy_schema::types::{Finding, Lang, Layer, Severity};
use unsloppy_sys::probe_tool;

use crate::companion_util::{
    JsonCompanionSpec, companion_fix, companion_why, extract_items_array, extract_line_number,
    first_str, normalize_path, normalize_rule_id, parse_json_value, parse_severity,
    run_json_companion, run_nonzero_command,
};

const FAST_TOOL_TIMEOUT_MS: u64 = 20_000;

/// Collects findings from installed fast Rust ecosystem companions (`cargo-audit`, `cargo-vet`,
/// `cargo-hakari`, cached/enabled `cargo-geiger`, and cached/enabled `cargo-anneal`) across root
/// and nested Cargo roots.
#[must_use]
pub(crate) fn collect_rust_ecosystem_findings(root: &Path) -> Vec<Finding> {
    let discovered = WorkspaceRoots::discover_on_disk(root);
    let mut targets = discovered.rust_roots().to_vec();
    if targets.is_empty() && root.join("Cargo.toml").is_file() {
        targets.push(String::new());
    }
    if targets.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for sub in targets {
        let target_root = if sub.is_empty() {
            root.to_path_buf()
        } else {
            root.join(&sub)
        };
        let mut batch = Vec::new();
        batch.extend(collect_cargo_audit_findings(&target_root));
        batch.extend(collect_cargo_outdated_findings(&target_root));
        batch.extend(collect_cargo_vet_findings(&target_root));
        batch.extend(collect_cargo_hakari_findings(&target_root));
        batch.extend(collect_cargo_geiger_findings(&target_root));
        batch.extend(collect_cargo_anneal_findings(&target_root));
        if !sub.is_empty() {
            prefix_nested_rust_eco_paths(&sub, &mut batch);
        }
        out.extend(batch);
    }
    out
}

fn prefix_nested_rust_eco_paths(sub: &str, findings: &mut [Finding]) {
    let prefix = format!("{sub}/");
    for f in findings {
        if f.file != "." && !f.file.starts_with(&prefix) {
            f.file = format!("{prefix}{}", f.file);
        }
    }
}

fn collect_cargo_outdated_findings(root: &Path) -> Vec<Finding> {
    if !root.join("Cargo.lock").is_file() {
        return Vec::new();
    }
    if let Some((_, p)) = resolve_state_file(root, "cargo-outdated.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_cargo_outdated_json(&raw);
    }
    if !env_flag("DEEP_FINDINGS") || probe_tool("cargo-outdated", "--version", root).is_none() {
        return Vec::new();
    }
    let Some(stdout) = run_json_companion(
        root,
        &JsonCompanionSpec {
            probe_program: "cargo-outdated",
            help_args: &["outdated", "--help"],
            json_flag: "--format",
            run_program: "cargo",
            run_args: &[
                "outdated",
                "--workspace",
                "--root-deps-only",
                "--format",
                "json",
            ],
            timeout_ms: FAST_TOOL_TIMEOUT_MS,
        },
    ) else {
        return Vec::new();
    };
    parse_cargo_outdated_json(&stdout)
}

/// Parses `cargo outdated --format json` output (single or multi-JSON-document workspace output)
/// into `CARGO_OUTDATED_COMPAT` and `CARGO_OUTDATED_LATEST` findings.
#[must_use]
pub(crate) fn parse_cargo_outdated_json(stdout: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    let stream = serde_json::Deserializer::from_str(stdout).into_iter::<Value>();
    for item in stream.flatten() {
        let crate_name = item
            .get("crate_name")
            .and_then(Value::as_str)
            .unwrap_or("workspace");
        let Some(deps) = item.get("dependencies").and_then(Value::as_array) else {
            continue;
        };
        for dep in deps {
            let name = dep.get("name").and_then(Value::as_str).unwrap_or("unknown");
            let project = dep.get("project").and_then(Value::as_str).unwrap_or("?");
            let compat = dep.get("compat").and_then(Value::as_str).unwrap_or("---");
            let latest = dep.get("latest").and_then(Value::as_str).unwrap_or("---");
            let has_compat = !matches!(compat, "---" | "Removed" | "") && compat != project;
            let has_latest = !matches!(latest, "---" | "Removed" | "") && latest != project;
            if !has_compat && !has_latest {
                continue;
            }
            let (rule_id, what, fix) = if has_compat {
                (
                    "CARGO_OUTDATED_COMPAT".to_string(),
                    format!(
                        "Dependency `{name}` in `{crate_name}` is outdated (`{project}` -> compatible `{compat}`, latest `{latest}`)."
                    ),
                    format!(
                        "Run `cargo update -p {name}` to adopt compatible release `{compat}` (or justify retaining `{project}`)."
                    ),
                )
            } else {
                (
                    "CARGO_OUTDATED_LATEST".to_string(),
                    format!(
                        "Dependency `{name}` in `{crate_name}` has newer major/latest release `{latest}` (currently `{project}`)."
                    ),
                    format!(
                        "Upgrade `{name}` in `Cargo.toml` to `{latest}` or document why `{project}` is retained."
                    ),
                )
            };
            out.push(Finding {
                rule_id,
                lang: Lang::Rust,
                layer: Layer::BuildD1,
                severity: Severity::Warning,
                file: "Cargo.toml".to_string(),
                line: 1,
                what,
                why: "Outdated dependencies miss security patches, soundness fixes, and compiler compatibility updates (ANSSI Rust Guide)."
                    .to_string(),
                fix,
                snippet: format!("{name} = \"{project}\" (compat: {compat}, latest: {latest})"),
            });
        }
    }
    out
}

fn collect_cargo_audit_findings(root: &Path) -> Vec<Finding> {
    if !root.join("Cargo.lock").is_file() {
        return Vec::new();
    }
    if let Some((_, p)) = resolve_state_file(root, "cargo-audit.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_cargo_audit_json(&raw);
    }
    if !env_flag("DEEP_FINDINGS") || probe_tool("cargo-audit", "--version", root).is_none() {
        return Vec::new();
    }
    let Some(stdout) = run_json_companion(
        root,
        &JsonCompanionSpec {
            probe_program: "cargo-audit",
            help_args: &["audit", "--help"],
            json_flag: "--json",
            run_program: "cargo",
            run_args: &["audit", "--json"],
            timeout_ms: FAST_TOOL_TIMEOUT_MS,
        },
    ) else {
        return Vec::new();
    };
    parse_cargo_audit_json(&stdout)
}

/// Parses `cargo audit --json` output into `CARGO_AUDIT_*` findings.
#[must_use]
pub(crate) fn parse_cargo_audit_json(stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let mut out = Vec::new();

    if let Some(list) = val
        .get("vulnerabilities")
        .and_then(|v| v.get("list"))
        .and_then(Value::as_array)
    {
        out.extend(list.iter().map(parse_cargo_audit_vulnerability));
    }

    if let Some(warnings) = val.get("warnings").and_then(Value::as_object) {
        for (kind, entries) in warnings {
            let Some(arr) = entries.as_array() else {
                continue;
            };
            for item in arr {
                let (pkg, ver) = extract_audit_package(item);
                let adv_title = item
                    .get("advisory")
                    .and_then(|a| a.get("title"))
                    .and_then(Value::as_str)
                    .unwrap_or("cargo-audit dependency warning");
                out.push(Finding {
                    rule_id: normalize_rule_id("CARGO_AUDIT_", kind),
                    lang: Lang::Rust,
                    layer: Layer::BuildD1,
                    severity: Severity::Warning,
                    file: "Cargo.lock".to_string(),
                    line: 1,
                    what: format!("cargo-audit {kind} warning for `{pkg} {ver}`: {adv_title}"),
                    why: "Yanked, unmaintained, or unsound crates increase supply-chain risk."
                        .to_string(),
                    fix: format!("Update or replace `{pkg} {ver}` and re-run `cargo audit`."),
                    snippet: format!("{pkg} = \"{ver}\""),
                });
            }
        }
    }

    out
}

fn extract_audit_package(item: &Value) -> (&str, &str) {
    let pkg = item
        .get("package")
        .and_then(|p| p.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let ver = item
        .get("package")
        .and_then(|p| p.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("?");
    (pkg, ver)
}

fn parse_cargo_audit_vulnerability(item: &Value) -> Finding {
    let advisory = item.get("advisory").unwrap_or(item);
    let adv_obj = advisory.as_object();
    let adv_id = adv_obj
        .and_then(|o| first_str(o, &["id"]))
        .unwrap_or("VULNERABILITY");
    let title = adv_obj
        .and_then(|o| first_str(o, &["title"]))
        .unwrap_or("RustSec vulnerability advisory detected");
    let adv_url = adv_obj.and_then(|o| first_str(o, &["url"]));
    let (pkg, ver) = extract_audit_package(item);
    let patched = item
        .get("versions")
        .and_then(|v| v.get("patched"))
        .and_then(Value::as_array)
        .map_or_default(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        });
    let base_fix = if patched.is_empty() {
        format!("Upgrade or replace `{pkg}` ({ver}) and re-run `cargo audit`.")
    } else {
        format!("Upgrade `{pkg}` from {ver} to patched version ({patched}).")
    };
    let fix = match adv_url {
        Some(url) => format!("{base_fix} (see {url})"),
        None => base_fix,
    };
    let why = adv_obj.and_then(companion_why).unwrap_or_else(|| {
        "Known RustSec security vulnerability in resolved Cargo.lock dependency.".to_string()
    });
    Finding {
        rule_id: normalize_rule_id("CARGO_AUDIT_", adv_id),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Error,
        file: "Cargo.lock".to_string(),
        line: 1,
        what: format!("{adv_id} in `{pkg} {ver}`: {title}"),
        why,
        fix,
        snippet: format!("{pkg} = \"{ver}\""),
    }
}

fn collect_cargo_vet_findings(root: &Path) -> Vec<Finding> {
    if !root.join("supply-chain/config.toml").is_file() {
        return Vec::new();
    }
    if let Some((_, p)) = resolve_state_file(root, "cargo-vet.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_cargo_vet_json(&raw);
    }
    if !env_flag("DEEP_FINDINGS") || probe_tool("cargo-vet", "--version", root).is_none() {
        return Vec::new();
    }
    let Some(stdout) = run_json_companion(
        root,
        &JsonCompanionSpec {
            probe_program: "cargo-vet",
            help_args: &["vet", "--help"],
            json_flag: "--output-format",
            run_program: "cargo",
            run_args: &["vet", "--locked", "--output-format", "json"],
            timeout_ms: FAST_TOOL_TIMEOUT_MS,
        },
    ) else {
        return Vec::new();
    };
    parse_cargo_vet_json(&stdout)
}

/// Parses `cargo vet --output-format json` into `CARGO_VET_UNAUDITED_CRATE` findings.
#[must_use]
pub(crate) fn parse_cargo_vet_json(stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let Some(failures) = val.get("failures").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in failures {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let version = item.get("version").and_then(Value::as_str).unwrap_or("?");
        let missing = item
            .get("missing_criteria")
            .and_then(Value::as_array)
            .map_or_else(
                || "safe-to-deploy".to_string(),
                |a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", ")
                },
            );
        out.push(Finding {
            rule_id: "CARGO_VET_UNAUDITED_CRATE".to_string(),
            lang: Lang::Rust,
            layer: Layer::BuildD1,
            severity: Severity::Error,
            file: "supply-chain/audits.toml".to_string(),
            line: 1,
            what: format!(
                "Crate `{name} {version}` failed cargo-vet supply-chain audit (missing: {missing})."
            ),
            why: "Third-party crate version lacks a verified audit or trusted publisher exemption."
                .to_string(),
            fix: format!(
                "Run `cargo vet inspect {name} {version}` and certify or pin a vetted version."
            ),
            snippet: format!("{name} {version}"),
        });
    }
    out
}

fn collect_cargo_hakari_findings(root: &Path) -> Vec<Finding> {
    if !root.join(".config/hakari.toml").is_file() {
        return Vec::new();
    }
    if !env_flag("DEEP_FINDINGS") || probe_tool("cargo-hakari", "--version", root).is_none() {
        return Vec::new();
    }
    let Some(out) = run_nonzero_command("cargo", &["hakari", "verify"], root, FAST_TOOL_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    let detail = out
        .stderr
        .lines()
        .chain(out.stdout.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("workspace-hack crate is out of sync with Cargo.toml feature unification");
    vec![Finding {
        rule_id: "CARGO_HAKARI_VERIFY_DRIFT".to_string(),
        lang: Lang::Rust,
        layer: Layer::BuildD1,
        severity: Severity::Warning,
        file: ".config/hakari.toml".to_string(),
        line: 1,
        what: format!("cargo-hakari verify failed: {detail}"),
        why: "Ununified workspace features trigger redundant crate recompilations across workspace members.".to_string(),
        fix: "Run `cargo hakari generate && cargo hakari manage-deps` and commit the updated workspace-hack crate.".to_string(),
        snippet: detail.to_string(),
    }]
}

fn collect_cargo_geiger_findings(root: &Path) -> Vec<Finding> {
    if let Some((_, p)) = resolve_state_file(root, "cargo-geiger.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_cargo_geiger_json(&raw);
    }
    if !env_flag("DEEP_FINDINGS") {
        return Vec::new();
    }
    if probe_tool("cargo-geiger", "--version", root).is_none() {
        return Vec::new();
    }
    let Some(stdout) = run_json_companion(
        root,
        &JsonCompanionSpec {
            probe_program: "cargo-geiger",
            help_args: &["geiger", "--help"],
            json_flag: "--output-format",
            run_program: "cargo",
            run_args: &["geiger", "--output-format", "Json"],
            timeout_ms: FAST_TOOL_TIMEOUT_MS,
        },
    ) else {
        return Vec::new();
    };
    parse_cargo_geiger_json(&stdout)
}

/// Parses `cargo geiger --output-format Json` into `CARGO_GEIGER_UNSAFE_USED` findings.
#[must_use]
pub(crate) fn parse_cargo_geiger_json(stdout: &str) -> Vec<Finding> {
    let Some(val) = parse_json_value(stdout) else {
        return Vec::new();
    };
    let Some(packages) = val.get("packages").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for pkg in packages {
        let name = pkg
            .get("package")
            .and_then(|p| p.get("id"))
            .and_then(|id| id.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let used = pkg.get("unsafety").and_then(|u| u.get("used"));
        let unsafe_exprs = used
            .and_then(|u| u.get("exprs"))
            .and_then(|e| e.get("unsafe_"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let unsafe_fns = used
            .and_then(|u| u.get("functions"))
            .and_then(|e| e.get("unsafe_"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if unsafe_exprs > 0 || unsafe_fns > 0 {
            out.push(Finding {
                rule_id: "CARGO_GEIGER_UNSAFE_USED".to_string(),
                lang: Lang::Rust,
                layer: Layer::BuildD1,
                severity: Severity::Warning,
                file: "Cargo.lock".to_string(),
                line: 1,
                what: format!(
                    "Crate `{name}` uses {unsafe_fns} unsafe fn(s) and {unsafe_exprs} unsafe expr(s) (cargo-geiger)."
                ),
                why: "Unsafe Rust in dependencies expands the memory-safety audit surface."
                    .to_string(),
                fix: format!("Audit `{name}` or prefer a `#![forbid(unsafe_code)]` alternative."),
                snippet: format!("{name}: unsafe_fns={unsafe_fns}, unsafe_exprs={unsafe_exprs}"),
            });
        }
    }
    out
}

fn collect_cargo_anneal_findings(root: &Path) -> Vec<Finding> {
    if let Some((_, p)) = resolve_state_file(root, "cargo-anneal.json")
        && let Ok(raw) = fs::read_to_string(p)
    {
        return parse_cargo_anneal_output(root, &raw);
    }
    if !root.join("anneal.toml").is_file() || !env_flag("DEEP_FINDINGS") {
        return Vec::new();
    }
    if probe_tool("cargo-anneal", "--version", root).is_none() {
        return Vec::new();
    }
    let Some(out) = run_nonzero_command("cargo", &["anneal", "verify"], root, FAST_TOOL_TIMEOUT_MS)
    else {
        return Vec::new();
    };
    let combined = format!("{}\n{}", out.stdout, out.stderr);
    parse_cargo_anneal_output(root, &combined)
}

/// Parses `cargo anneal verify` JSON or text output into `CARGO_ANNEAL_*` findings.
#[must_use]
pub(crate) fn parse_cargo_anneal_output(root: &Path, raw: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    if let Some(val) = parse_json_value(raw)
        && let Some(items) = extract_items_array(
            &val,
            &["obligations", "failures", "findings", "diagnostics"],
        )
    {
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let status = first_str(obj, &["status"]).unwrap_or("failed");
            if status.eq_ignore_ascii_case("proven") || status.eq_ignore_ascii_case("passed") {
                continue;
            }
            let is_assumed = status.eq_ignore_ascii_case("assumed");
            let rule_id = first_str(obj, &["rule_id", "rule", "code", "kind"]).map_or_else(
                || {
                    if is_assumed {
                        "CARGO_ANNEAL_ASSUMED_OBLIGATION".to_string()
                    } else {
                        "CARGO_ANNEAL_PROOF_FAILED".to_string()
                    }
                },
                |raw_code| normalize_rule_id("CARGO_ANNEAL_", raw_code),
            );
            let severity = first_str(obj, &["severity", "level"]).map_or(
                if is_assumed {
                    Severity::Warning
                } else {
                    Severity::Error
                },
                parse_severity,
            );
            let file = first_str(obj, &["file", "path"])
                .map_or_else(|| "anneal.toml".to_string(), |p| normalize_path(root, p));
            let line = extract_line_number(obj);
            let msg = first_str(obj, &["message", "name", "what"])
                .unwrap_or("Anneal formal verification obligation failed");
            let why = companion_why(obj).unwrap_or_else(|| {
                "Unproven or failing Lean 4 proof obligation leaves unsafe/contract guarantees unverified."
                    .to_string()
            });
            let fix = companion_fix(obj).unwrap_or_else(|| {
                "Complete or repair the Anneal specification/proof and re-run `cargo anneal verify`."
                    .to_string()
            });
            out.push(Finding {
                rule_id,
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity,
                file,
                line,
                what: format!("cargo-anneal ({status}): {msg}"),
                why,
                fix,
                snippet: msg.to_string(),
            });
        }
        return out;
    }

    for line in raw.lines().map(str::trim) {
        if line.contains("FAILED") || line.contains("error:") || line.contains("incorrect") {
            out.push(Finding {
                rule_id: "CARGO_ANNEAL_PROOF_FAILED".to_string(),
                lang: Lang::Rust,
                layer: Layer::RuntimeD2,
                severity: Severity::Error,
                file: "anneal.toml".to_string(),
                line: 1,
                what: format!("cargo-anneal verify failed: {line}"),
                why: "Lean 4 verification obligation did not pass.".to_string(),
                fix: "Inspect the Anneal proof receipt and fix the failing contract or proof."
                    .to_string(),
                snippet: line.to_string(),
            });
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cargo_audit_vet_geiger_and_anneal_json() {
        let audit = r#"{
            "vulnerabilities": {"list": [{"advisory": {"id": "RUSTSEC-2026-0001", "title": "Buffer over-read"}, "package": {"name": "foo", "version": "0.1.0"}, "versions": {"patched": [">=0.1.2"]}}]},
            "warnings": {"yanked": [{"package": {"name": "bar", "version": "0.2.0"}}]}
        }"#;
        let af = parse_cargo_audit_json(audit);
        assert_eq!(af.len(), 2);
        assert_eq!(af[0].rule_id, "CARGO_AUDIT_RUSTSEC_2026_0001");
        assert_eq!(af[0].severity, Severity::Error);
        assert_eq!(af[1].rule_id, "CARGO_AUDIT_YANKED");

        let vet = r#"{"failures": [{"name": "baz", "version": "1.2.3", "missing_criteria": ["safe-to-deploy"]}]}"#;
        let vf = parse_cargo_vet_json(vet);
        assert_eq!(vf.len(), 1);
        assert_eq!(vf[0].rule_id, "CARGO_VET_UNAUDITED_CRATE");

        let geiger = r#"{"packages": [{"package": {"id": {"name": "raw-sys"}}, "unsafety": {"used": {"functions": {"unsafe_": 2}, "exprs": {"unsafe_": 5}}}}]}"#;
        let gf = parse_cargo_geiger_json(geiger);
        assert_eq!(gf.len(), 1);
        assert_eq!(gf[0].rule_id, "CARGO_GEIGER_UNSAFE_USED");

        let anneal = r#"{"obligations": [{"name": "slice_bounds", "status": "failed", "file": "src/buf.rs", "line": 42}]}"#;
        let anf = parse_cargo_anneal_output(Path::new("/repo"), anneal);
        assert_eq!(anf.len(), 1);
        assert_eq!(anf[0].rule_id, "CARGO_ANNEAL_PROOF_FAILED");
        assert_eq!(anf[0].line, 42);

        let outdated = r#"{"crate_name":"app","dependencies":[{"name":"serde","project":"1.0.200","compat":"1.0.230","latest":"1.0.230"},{"name":"syn","project":"2.0.90","compat":"---","latest":"3.0.10"}]}"#;
        let of = parse_cargo_outdated_json(outdated);
        assert_eq!(of.len(), 2);
        assert_eq!(of[0].rule_id, "CARGO_OUTDATED_COMPAT");
        assert_eq!(of[1].rule_id, "CARGO_OUTDATED_LATEST");
    }

    #[test]
    fn preserves_future_fields_and_companion_guidance_across_rust_ecosystem_parsers() {
        let audit = r#"warning: offline db
        {
            "schema_version": 9,
            "vulnerabilities": {
                "list": [{
                    "advisory": {
                        "id": "RUSTSEC-2029-0042",
                        "title": "Future advisory",
                        "explanation": "Companion advisory rationale.",
                        "url": "https://rustsec.org/advisories/RUSTSEC-2029-0042"
                    },
                    "package": {"name": "demo", "version": "1.0.0"},
                    "versions": {"patched": [">=1.0.1"]},
                    "extra_meta": true
                }]
            }
        }"#;
        let af = parse_cargo_audit_json(audit);
        assert_eq!(af.len(), 1);
        assert_eq!(af[0].rule_id, "CARGO_AUDIT_RUSTSEC_2029_0042");
        assert_eq!(af[0].why, "Companion advisory rationale.");
        assert!(
            af[0]
                .fix
                .contains("https://rustsec.org/advisories/RUSTSEC-2029-0042")
        );

        let anneal = r#"{
            "schema_version": 2,
            "obligations": [{
                "rule": "future_contract_gap",
                "status": "failed",
                "severity": "warning",
                "file": "src/ring.rs",
                "line": 12,
                "message": "Loop invariant missing",
                "why": "Unchecked wraparound on index.",
                "fix": "Add invariant `i < buf.len()`."
            }]
        }"#;
        let anf = parse_cargo_anneal_output(Path::new("/repo"), anneal);
        assert_eq!(anf.len(), 1);
        assert_eq!(anf[0].rule_id, "CARGO_ANNEAL_FUTURE_CONTRACT_GAP");
        assert_eq!(anf[0].severity, Severity::Warning);
        assert_eq!(anf[0].why, "Unchecked wraparound on index.");
        assert_eq!(anf[0].fix, "Add invariant `i < buf.len()`.");
    }

    #[test]
    fn discovers_nested_cargo_root_and_prefixes_finding_paths() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let e2e = tmp.path().join("e2e");
        std::fs::create_dir_all(e2e.join(".unsloppy")).expect("mkdir .unsloppy");
        std::fs::write(
            e2e.join("Cargo.toml"),
            "[package]\nname = \"e2e\"\nversion = \"0.1.0\"\n",
        )
        .expect("write e2e Cargo.toml");
        std::fs::write(e2e.join("Cargo.lock"), "version = 3\n").expect("write e2e Cargo.lock");
        std::fs::write(
            e2e.join(".unsloppy/cargo-audit.json"),
            r#"{"vulnerabilities":{"list":[{"advisory":{"id":"RUSTSEC-2026-9999","title":"Nested advisory"},"package":{"name":"vuln","version":"0.1.0"},"versions":{"patched":[">=0.1.1"]}}]}}"#,
        )
        .expect("write cached cargo-audit.json");

        let findings = collect_rust_ecosystem_findings(tmp.path());
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule_id, "CARGO_AUDIT_RUSTSEC_2026_9999");
        assert_eq!(findings[0].file, "e2e/Cargo.lock");
    }
}

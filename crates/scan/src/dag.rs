//! Strict lower-triangular crate dependency boundary verification (`CORE_BOUNDARY_DAG`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use unsloppy_schema::types::{Finding, Lang, Layer, Severity};

use crate::dsm::{WorkspaceGraph, load_workspace_graph};

/// Checks `crates/*/Cargo.toml` against `layer_order`, explicit `crate_order`, and workspace cycles.
#[must_use]
pub fn check_workspace_dag(
    root: &Path,
    layer_order: &[String],
    crate_order: &[String],
) -> Vec<Finding> {
    let crates = load_workspace_graph(root);
    if crates.is_empty() {
        return Vec::new();
    }

    let mut findings = Vec::new();
    if !layer_order.is_empty() {
        check_layer_ordering(&crates, layer_order, &mut findings);
    }
    if !crate_order.is_empty() {
        check_crate_ordering(&crates, crate_order, &mut findings);
    }
    check_cycles(&crates, &mut findings);
    findings
}

fn resolve_layer<'a>(name: &'a str, layer_order: &[String]) -> Option<(usize, &'a str)> {
    let mut segments = name.split('-');
    let first = segments.next()?;
    if let Some(pos) = layer_order.iter().position(|layer| layer == first) {
        return Some((pos, first));
    }
    let second = segments.next()?;
    let pos = layer_order.iter().position(|layer| layer == second)?;
    Some((pos, second))
}

fn check_layer_ordering(
    crates: &WorkspaceGraph,
    layer_order: &[String],
    findings: &mut Vec<Finding>,
) {
    for (crate_name, meta) in crates {
        let Some((src_rank, src_layer)) = resolve_layer(crate_name, layer_order) else {
            continue;
        };
        for (dep_name, line) in &meta.deps {
            if !crates.contains_key(dep_name) {
                continue;
            }
            let Some((dep_rank, dep_layer)) = resolve_layer(dep_name, layer_order) else {
                continue;
            };
            if dep_rank > src_rank {
                findings.push(dag_finding(
                    &meta.rel_manifest,
                    *line,
                    format!(
                        "Lower-layer crate '{crate_name}' depends on higher-layer crate '{dep_name}' (layer order: {}).",
                        layer_order.join(" -> ")
                    ),
                    "Upward dependencies invert the architecture, pull heavy dependencies into core modules, and cause rebuild cascades or dependency cycles.",
                    format!(
                        "Remove '{dep_name}' from '{}' and move shared types or traits down into a 'core-*' crate.",
                        meta.rel_manifest
                    ),
                    dep_name,
                ));
            } else if src_layer == "pack" && dep_layer == "pack" && dep_name != crate_name {
                findings.push(dag_finding(
                    &meta.rel_manifest,
                    *line,
                    format!(
                        "Language pack '{crate_name}' depends directly on sibling pack '{dep_name}'."
                    ),
                    "Language packs must stay isolated from each other so Rust, Go, and TypeScript support remain modular and independently testable.",
                    format!(
                        "Remove sibling pack dependency '{dep_name}' from '{}' and share cross-pack contracts via `core-*` instead.",
                        meta.rel_manifest
                    ),
                    dep_name,
                ));
            }
        }
    }
}

fn check_crate_ordering(
    crates: &WorkspaceGraph,
    crate_order: &[String],
    findings: &mut Vec<Finding>,
) {
    let rank: BTreeMap<&str, usize> = crate_order
        .iter()
        .enumerate()
        .map(|(i, name)| (name.as_str(), i))
        .collect();

    for (crate_name, meta) in crates {
        let Some(&src_pos) = rank.get(crate_name.as_str()) else {
            findings.push(dag_finding(
                &meta.rel_manifest,
                1,
                format!(
                    "Workspace crate '{crate_name}' is missing from `crate_order` in unsloppy.toml."
                ),
                "Explicit `crate_order` prevents unreviewed intra-layer coupling and accidental upward edges.",
                format!(
                    "Add \"{crate_name}\" to `crate_order` in unsloppy.toml at its intended lower-triangular position."
                ),
                crate_name,
            ));
            continue;
        };

        for (dep_name, line) in &meta.deps {
            if !crates.contains_key(dep_name) {
                continue;
            }
            let Some(&dep_pos) = rank.get(dep_name.as_str()) else {
                continue;
            };
            if dep_pos >= src_pos {
                findings.push(dag_finding(
                    &meta.rel_manifest,
                    *line,
                    format!(
                        "Dependency '{crate_name}' -> '{dep_name}' creates an upper-triangular DSM entry relative to `crate_order`."
                    ),
                    "Dependencies must stay strictly below the DSM diagonal so foundational crates never pull in sibling or higher-level peers.",
                    format!(
                        "Remove '{dep_name}' from '{}' or invert the dependency into an earlier crate in `crate_order`.",
                        meta.rel_manifest
                    ),
                    dep_name,
                ));
            }
        }
    }
}

fn check_cycles(crates: &WorkspaceGraph, findings: &mut Vec<Finding>) {
    let mut state: BTreeMap<&str, u8> = BTreeMap::new();
    let mut path: Vec<&str> = Vec::new();
    let mut reported_cycles: BTreeSet<String> = BTreeSet::new();

    for name in crates.keys() {
        if !state.contains_key(name.as_str()) {
            dfs_cycle(
                name.as_str(),
                crates,
                &mut state,
                &mut path,
                &mut reported_cycles,
                findings,
            );
        }
    }
}

fn dfs_cycle<'a>(
    node: &'a str,
    crates: &'a WorkspaceGraph,
    state: &mut BTreeMap<&'a str, u8>,
    path: &mut Vec<&'a str>,
    reported: &mut BTreeSet<String>,
    findings: &mut Vec<Finding>,
) {
    state.insert(node, 1);
    path.push(node);

    if let Some(meta) = crates.get(node) {
        for (dep, line) in &meta.deps {
            let Some((dep_key, _)) = crates.get_key_value(dep.as_str()) else {
                continue;
            };
            let dep_str = dep_key.as_str();
            match state.get(dep_str).copied().unwrap_or(0) {
                0 => dfs_cycle(dep_str, crates, state, path, reported, findings),
                1 => {
                    if let Some(pos) = path.iter().position(|&n| n == dep_str) {
                        let cycle_nodes = &path[pos..];
                        let cycle_label = format!("{} -> {dep_str}", cycle_nodes.join(" -> "));
                        if !reported.contains(&cycle_label) {
                            let what = format!(
                                "Workspace crate dependency cycle detected: {cycle_label}."
                            );
                            reported.insert(cycle_label);
                            findings.push(dag_finding(
                                &meta.rel_manifest,
                                *line,
                                what,
                                "Circular crate dependencies fail Cargo compilation and destroy modular layering.",
                                format!(
                                    "Break the cycle by extracting shared abstractions between '{node}' and '{dep_str}' into a lower-layer crate."
                                ),
                                dep_str,
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    path.pop();
    state.insert(node, 2);
}

fn dag_finding(
    file: &str,
    line: usize,
    what: String,
    why: &str,
    fix: String,
    snippet: &str,
) -> Finding {
    Finding {
        rule_id: "CORE_BOUNDARY_DAG".to_string(),
        lang: Lang::Agnostic,
        layer: Layer::StaticD0,
        severity: Severity::Error,
        file: file.to_string(),
        line,
        what,
        why: why.to_string(),
        fix,
        snippet: snippet.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn dag_detects_upward_and_sibling_pack_dependencies() {
        let dir = std::env::temp_dir().join(format!("unsloppy-dag-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("crates/core-a")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/lang-rust")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/lang-go")).expect("create test directory");

        fs::write(
            dir.join("crates/core-a/Cargo.toml"),
            "[package]\nname = \"core-a\"\n[dependencies]\npack-rust.workspace = true\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/lang-rust/Cargo.toml"),
            "[package]\nname = \"pack-rust\"\n[dependencies]\npack-go.workspace = true\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/lang-go/Cargo.toml"),
            "[package]\nname = \"pack-go\"\n[dependencies]\n",
        )
        .expect("write test fixture file");

        let order = vec!["core".into(), "pack".into(), "cli".into()];
        let findings = check_workspace_dag(&dir, &order, &[]);
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(findings.len(), 2);
        assert!(
            findings
                .iter()
                .any(|f| f.what.contains("core-a") && f.what.contains("pack-rust"))
        );
        assert!(findings.iter().any(|f| f.what.contains("sibling pack")));
    }

    #[test]
    fn crate_order_catches_missing_crate_and_upper_triangular_dsm_entry() {
        let dir = std::env::temp_dir().join(format!("unsloppy-dsm-order-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("crates/core-a")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/core-b")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/core-c")).expect("create test directory");

        fs::write(
            dir.join("crates/core-a/Cargo.toml"),
            "[package]\nname = \"core-a\"\n[dependencies]\ncore-b.workspace = true\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/core-b/Cargo.toml"),
            "[package]\nname = \"core-b\"\n[dependencies]\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/core-c/Cargo.toml"),
            "[package]\nname = \"core-c\"\n[dependencies]\n",
        )
        .expect("write test fixture file");

        let crate_order = vec!["core-a".into(), "core-b".into()];
        let findings = check_workspace_dag(&dir, &[], &crate_order);
        assert!(
            findings
                .iter()
                .any(|f| f.what.contains("missing from `crate_order`") && f.what.contains("core-c")),
            "expected missing-crate finding, got: {findings:?}"
        );
        assert!(
            findings
                .iter()
                .any(|f| f.what.contains("upper-triangular DSM entry")
                    && f.what.contains("core-a")
                    && f.what.contains("core-b")),
            "expected upper-triangular finding, got: {findings:?}"
        );

        let clean_order = vec!["core-b".into(), "core-a".into(), "core-c".into()];
        let clean = check_workspace_dag(&dir, &[], &clean_order);
        let _ = fs::remove_dir_all(&dir);
        assert!(clean.is_empty(), "expected clean DAG, got: {clean:?}");
    }

    #[test]
    fn dag_catches_renamed_and_target_specific_upward_dependencies() {
        let dir = std::env::temp_dir().join(format!("unsloppy-dag-alias-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("crates/schema")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/lang-rust")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/cli")).expect("create test directory");
        fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/*\"]\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/schema/Cargo.toml"),
            "[package]\nname = \"core-contract\"\n[dependencies]\nalias = { package = \"cli-app\", path = \"../cli-app\" }\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/lang-rust/Cargo.toml"),
            "[package]\nname = \"pack-rust\"\n[target.'cfg(unix)'.dependencies]\ncli-app = { path = \"../cli-app\" }\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/cli/Cargo.toml"),
            "[package]\nname = \"cli-app\"\n",
        )
        .expect("write test fixture file");

        let order = vec!["core-contract".into(), "pack-rust".into(), "cli-app".into()];
        let findings =
            check_workspace_dag(&dir, &["core".into(), "pack".into(), "cli".into()], &order);
        let _ = fs::remove_dir_all(&dir);

        assert!(
            findings
                .iter()
                .any(|f| f.file.contains("crates/schema") && f.what.contains("cli-app")),
            "expected renamed package dep finding, got: {findings:?}"
        );
        assert!(
            findings
                .iter()
                .any(|f| f.file.contains("crates/lang-rust") && f.what.contains("cli-app")),
            "expected target-specific dep finding, got: {findings:?}"
        );
    }

    #[test]
    fn dag_allows_downward_pack_and_cli_edges_and_detects_cycles() {
        let dir = std::env::temp_dir().join(format!("unsloppy-dag-cycles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("crates/core-a")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/pack-a")).expect("create test directory");
        fs::create_dir_all(dir.join("crates/cli-a")).expect("create test directory");

        fs::write(
            dir.join("crates/core-a/Cargo.toml"),
            "[package]\nname = \"core-a\"\n[dependencies]\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/pack-a/Cargo.toml"),
            "[package]\nname = \"pack-a\"\n[dependencies]\ncore-a.workspace = true\n",
        )
        .expect("write test fixture file");
        fs::write(
            dir.join("crates/cli-a/Cargo.toml"),
            "[package]\nname = \"cli-a\"\n[dependencies]\npack-a.workspace = true\n",
        )
        .expect("write test fixture file");

        let layers = vec!["core".into(), "pack".into(), "cli".into()];
        let clean = check_workspace_dag(&dir, &layers, &[]);
        assert!(clean.is_empty(), "expected clean DAG, got: {clean:?}");

        fs::write(
            dir.join("crates/core-a/Cargo.toml"),
            "[package]\nname = \"core-a\"\n[dependencies]\ncli-a.workspace = true\n",
        )
        .expect("write test fixture file");
        let cyclic = check_workspace_dag(&dir, &[], &[]);
        let _ = fs::remove_dir_all(&dir);

        assert_eq!(cyclic.len(), 1);
        assert!(cyclic[0].what.contains("cycle"), "got: {:?}", cyclic[0]);
        assert!(
            cyclic[0]
                .what
                .contains("cli-a -> pack-a -> core-a -> cli-a"),
            "expected full cycle path, got: {:?}",
            cyclic[0]
        );
    }
}

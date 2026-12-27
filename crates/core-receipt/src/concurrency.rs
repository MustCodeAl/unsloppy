//! Deadlock-avoidance and parallel wave planner for concurrent subagent remediation.

use std::collections::{BTreeMap, BTreeSet};

use core_contract::types::Finding;
use serde_json::{Value, json};

use crate::organize::{classify_finding, finding_priority};

/// Deterministic, strictly file-disjoint worker shard for single or multi-agent execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkerShard {
    pub(crate) shard_id: String,
    pub(crate) scope: String,
    pub(crate) priority: &'static str,
    pub(crate) priority_rank: u8,
    pub(crate) owned_files: Vec<String>,
    pub(crate) rules: Vec<String>,
    pub(crate) finding_count: usize,
}

/// Partition of findings into serial-barrier and strictly disjoint parallel worker shards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DisjointShardPlan {
    pub(crate) serial_shards: Vec<WorkerShard>,
    pub(crate) parallel_shards: Vec<WorkerShard>,
    pub(crate) hazards: Vec<Value>,
}

struct FileWork<'a> {
    priority: &'static str,
    priority_rank: u8,
    workspace: String,
    directory: String,
    rules: BTreeSet<&'a str>,
    count: usize,
    has_structural: bool,
    is_lock_file: bool,
}

struct ScopeAcc<'a> {
    priority: &'static str,
    priority_rank: u8,
    files: Vec<String>,
    rules: BTreeSet<&'a str>,
    finding_count: usize,
}

fn is_manifest_or_root_lock(path: &str) -> bool {
    let base = path.rsplit('/').next().unwrap_or(path);
    matches!(
        base,
        "Cargo.toml"
            | "Cargo.lock"
            | "unsloppy.toml"
            | "deslop.toml"
            | "package.json"
            | "tsconfig.json"
            | "pyproject.toml"
            | "deno.json"
            | "go.mod"
            | "go.sum"
            | "lib.rs"
            | "mod.rs"
    )
}

fn is_structural_rule(rule_id: &str) -> bool {
    rule_id.contains("TOO_LONG")
        || rule_id.contains("LONG_FILE")
        || rule_id.contains("WIDE_DIRECTORY")
        || rule_id.contains("FIELD_LEAK")
        || rule_id.contains("TANGLE")
        || rule_id.contains("CYCLE")
        || rule_id.contains("SHALLOW")
        || rule_id.contains("LAYER")
        || matches!(
            rule_id,
            "RUST_PUB_STD_INTO_IMPL"
                | "RUST_AD_HOC_FROM_STR"
                | "RUST_BOX_DYN_ERROR_IN_LIB"
                | "RUST_STRING_ERROR_IN_LIB"
                | "RUST_RAW_BOOL_PARAM"
        )
}

/// Partitions `findings` into serial-barrier shards and strictly disjoint parallel worker shards
/// grouped by crate/workspace, then directory, then individual file so two agents never collide.
#[must_use]
pub(crate) fn partition_disjoint_shards(findings: &[Finding]) -> DisjointShardPlan {
    if findings.is_empty() {
        return DisjointShardPlan {
            serial_shards: Vec::new(),
            parallel_shards: Vec::new(),
            hazards: Vec::new(),
        };
    }

    let mut per_file: BTreeMap<&str, FileWork<'_>> = BTreeMap::new();
    for f in findings {
        let (prio, rank, _) = finding_priority(f);
        let fac = classify_finding(f);
        let entry = per_file.entry(f.file.as_str()).or_insert_with(|| FileWork {
            priority: prio,
            priority_rank: rank,
            workspace: fac.workspace,
            directory: fac.directory,
            rules: BTreeSet::new(),
            count: 0,
            has_structural: false,
            is_lock_file: is_manifest_or_root_lock(&f.file),
        });
        if rank < entry.priority_rank {
            entry.priority = prio;
            entry.priority_rank = rank;
        }
        entry.rules.insert(f.rule_id.as_str());
        entry.count += 1;
        if is_structural_rule(&f.rule_id) {
            entry.has_structural = true;
        }
    }

    let mut hazards: Vec<Value> = Vec::new();
    let mut serial_files: Vec<(&str, &FileWork<'_>)> = Vec::new();
    let mut parallel_files: Vec<(&str, &FileWork<'_>)> = Vec::new();

    for (file, work) in &per_file {
        if work.rules.len() >= 2 {
            hazards.push(json!({
                "kind": "shared_file_contention",
                "severity": "mitigated",
                "file": file,
                "rules": work.rules.iter().copied().collect::<Vec<_>>(),
                "reason": "Multiple rules touch this file; merged into one exclusive shard to prevent write races.",
            }));
        }
        if work.is_lock_file {
            hazards.push(json!({
                "kind": "manifest_or_root_lock",
                "severity": "blocking",
                "file": file,
                "rules": work.rules.iter().copied().collect::<Vec<_>>(),
                "reason": "Manifest or module-root file locks builds/imports across crates; isolated in serial barrier wave.",
            }));
        }
        if work.has_structural {
            hazards.push(json!({
                "kind": "structural_refactor_barrier",
                "severity": "blocking",
                "file": file,
                "rules": work.rules.iter().copied().collect::<Vec<_>>(),
                "reason": "Structural split or cycle fix moves symbols across files; isolated in serial barrier wave.",
            }));
        }

        if work.is_lock_file || work.has_structural {
            serial_files.push((*file, work));
        } else {
            parallel_files.push((*file, work));
        }
    }

    let sort_work = |a: &(&str, &FileWork<'_>), b: &(&str, &FileWork<'_>)| {
        a.1.priority_rank
            .cmp(&b.1.priority_rank)
            .then_with(|| b.1.count.cmp(&a.1.count))
            .then_with(|| a.0.cmp(b.0))
    };
    serial_files.sort_by(sort_work);
    parallel_files.sort_by(sort_work);

    let serial_shards: Vec<WorkerShard> = serial_files
        .iter()
        .enumerate()
        .map(|(idx, (file, w))| WorkerShard {
            shard_id: format!("serial-{}", idx + 1),
            scope: (*file).to_string(),
            priority: w.priority,
            priority_rank: w.priority_rank,
            owned_files: vec![(*file).to_string()],
            rules: w.rules.iter().map(|r| (*r).to_string()).collect(),
            finding_count: w.count,
        })
        .collect();

    let distinct_workspaces: BTreeSet<&str> = parallel_files
        .iter()
        .map(|(_, w)| w.workspace.as_str())
        .collect();
    let distinct_dirs: BTreeSet<&str> = parallel_files
        .iter()
        .map(|(_, w)| w.directory.as_str())
        .collect();

    let mut grouped_parallel: BTreeMap<String, ScopeAcc<'_>> = BTreeMap::new();
    for (file, work) in &parallel_files {
        let scope = if distinct_workspaces.len() >= 2 {
            work.workspace.clone()
        } else if distinct_dirs.len() >= 2 {
            work.directory.clone()
        } else {
            (*file).to_string()
        };
        let entry = grouped_parallel.entry(scope).or_insert_with(|| ScopeAcc {
            priority: work.priority,
            priority_rank: work.priority_rank,
            files: Vec::new(),
            rules: BTreeSet::new(),
            finding_count: 0,
        });
        if work.priority_rank < entry.priority_rank {
            entry.priority = work.priority;
            entry.priority_rank = work.priority_rank;
        }
        entry.files.push((*file).to_string());
        entry.rules.extend(work.rules.iter().copied());
        entry.finding_count += work.count;
    }

    let mut scope_rows: Vec<(String, ScopeAcc<'_>)> = grouped_parallel.into_iter().collect();
    for (_, acc) in &mut scope_rows {
        acc.files.sort();
        acc.files.dedup();
    }
    scope_rows.sort_by(|(sa, a), (sb, b)| {
        a.priority_rank
            .cmp(&b.priority_rank)
            .then_with(|| b.finding_count.cmp(&a.finding_count))
            .then_with(|| sa.cmp(sb))
    });

    let parallel_shards: Vec<WorkerShard> = scope_rows
        .into_iter()
        .enumerate()
        .map(|(idx, (scope, acc))| WorkerShard {
            shard_id: format!("shard-{}", idx + 1),
            scope,
            priority: acc.priority,
            priority_rank: acc.priority_rank,
            owned_files: acc.files,
            rules: acc.rules.into_iter().map(ToString::to_string).collect(),
            finding_count: acc.finding_count,
        })
        .collect();

    DisjointShardPlan {
        serial_shards,
        parallel_shards,
        hazards,
    }
}

/// Builds a deadlock-safe parallel wave plan and contention hazard report for subagents.
///
/// Guarantees:
/// - Every parallel shard owns a strictly disjoint set of files (`owned_files`), preventing write races.
/// - Multiple rules hitting the same file are merged into one shard (`shared_file_contention` mitigated).
/// - Manifests, module roots (`lib.rs`/`mod.rs`), and structural splits are isolated into a serial barrier wave.
#[must_use]
pub fn build_concurrency_plan_json(findings: &[Finding]) -> Value {
    if findings.is_empty() {
        return json!({
            "max_safe_parallelism": 0,
            "coordinator_rule": "No open findings.",
            "hazards": [],
            "waves": [],
        });
    }

    let plan = partition_disjoint_shards(findings);
    let mut waves: Vec<Value> = Vec::new();
    let mut wave_num = 1usize;

    if !plan.serial_shards.is_empty() {
        let shards: Vec<Value> = plan
            .serial_shards
            .iter()
            .map(|s| {
                json!({
                    "shard_id": s.shard_id,
                    "scope": s.scope,
                    "priority": s.priority,
                    "priority_rank": s.priority_rank,
                    "owned_files": s.owned_files,
                    "rules": s.rules,
                    "finding_count": s.finding_count,
                    "verify_scope": "run coordinator gate after structural/root edit before spawning parallel workers",
                })
            })
            .collect();
        waves.push(json!({
            "wave": wave_num,
            "mode": "serial",
            "max_parallel": 1,
            "reason": "Barrier wave for manifests, module roots, or structural splits that would deadlock parallel workers",
            "shards": shards,
        }));
        wave_num += 1;
    }

    let max_parallel = plan.parallel_shards.len();
    if !plan.parallel_shards.is_empty() {
        let shards: Vec<Value> = plan
            .parallel_shards
            .iter()
            .enumerate()
            .map(|(idx, s)| {
                json!({
                    "shard_id": s.shard_id,
                    "shard_index": idx + 1,
                    "shard_total": max_parallel,
                    "scope": s.scope,
                    "script_flag": format!("--shard {}/{max_parallel}", idx + 1),
                    "priority": s.priority,
                    "priority_rank": s.priority_rank,
                    "owned_files": s.owned_files,
                    "rules": s.rules,
                    "finding_count": s.finding_count,
                    "verify_scope": "edit-only (do not run concurrent cargo builds or write receipts; coordinator verifies after wave)",
                })
            })
            .collect();
        waves.push(json!({
            "wave": wave_num,
            "mode": "parallel",
            "max_parallel": max_parallel,
            "reason": "Pairwise-disjoint crate/directory file shards safe for concurrent subagents",
            "shards": shards,
        }));
    }

    json!({
        "max_safe_parallelism": max_parallel.max(usize::from(!plan.serial_shards.is_empty())),
        "coordinator_rule": "Subagents edit only their owned_files (pass --shard N/M to generated scripts); never run concurrent cargo builds or write .unsloppy/receipt.json from parallel workers. Run one coordinator `unsloppy check --changed --strict` after each wave.",
        "hazards": plan.hazards,
        "waves": waves,
    })
}

#[cfg(test)]
mod tests {
    use core_contract::types::{Lang, Layer, Severity};

    use super::*;

    fn mk(rule_id: &str, file: &str, line: usize, severity: Severity) -> Finding {
        Finding {
            rule_id: rule_id.to_string(),
            lang: Lang::Rust,
            layer: Layer::StaticD0,
            severity,
            file: file.to_string(),
            line,
            what: "sample".to_string(),
            why: "reason".to_string(),
            fix: "fix".to_string(),
            snippet: String::new(),
        }
    }

    #[test]
    fn isolates_structural_and_root_locks_and_shards_disjoint_files() {
        let findings = vec![
            mk(
                "RUST_UNWRAP_PROD",
                "crates/api/src/auth.rs",
                19,
                Severity::Error,
            ),
            mk("CORE_TODO", "crates/api/src/auth.rs", 64, Severity::Warning),
            mk(
                "RUST_UNWRAP_PROD",
                "crates/api/src/handler.rs",
                42,
                Severity::Error,
            ),
            mk(
                "RUST_FILE_TOO_LONG",
                "crates/worker/src/exec.rs",
                512,
                Severity::Warning,
            ),
            mk(
                "SEC_SHELL_INJECTION",
                "crates/api/src/lib.rs",
                10,
                Severity::Error,
            ),
        ];

        let plan = build_concurrency_plan_json(&findings);
        assert_eq!(plan["max_safe_parallelism"], 2);
        let waves = plan["waves"].as_array();
        assert_eq!(waves.map(Vec::len), Some(2));
        if let Some(w) = waves {
            assert_eq!(w[0]["mode"], "serial");
            assert_eq!(w[0]["shards"].as_array().map(Vec::len), Some(2));
            assert_eq!(w[0]["shards"][0]["priority"], "P0");
            assert_eq!(w[1]["mode"], "parallel");
            assert_eq!(w[1]["max_parallel"], 2);
            assert_eq!(w[1]["shards"].as_array().map(Vec::len), Some(2));
        }

        let hazards = plan["hazards"].as_array();
        assert!(hazards.is_some_and(|h| h.iter().any(|x| x["kind"] == "shared_file_contention")));
        assert!(hazards.is_some_and(|h| h.iter().any(|x| x["kind"] == "manifest_or_root_lock")));
        assert!(
            hazards.is_some_and(|h| h.iter().any(|x| x["kind"] == "structural_refactor_barrier"))
        );
    }

    #[test]
    fn empty_findings_produce_zero_waves() {
        let plan = build_concurrency_plan_json(&[]);
        assert_eq!(plan["max_safe_parallelism"], 0);
        assert_eq!(plan["waves"], json!([]));
    }
}

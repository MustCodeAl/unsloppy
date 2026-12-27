//! Shared plan data types and serialization helpers rendered by batch-fix script templates.

use serde_json::{Value, json};
use unsloppy_schema::types::{Lang, Severity};

/// Whether a rule group can be remediated safely across parallel file shards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ParallelSafety {
    /// Disjoint file shards can be edited concurrently without write contention.
    ParallelSafe,
    /// Structural edits must run sequentially to avoid cross-file conflicts.
    SerialBarrier,
}

impl ParallelSafety {
    /// Returns `true` when concurrent editing across disjoint files is safe.
    #[must_use]
    pub(super) fn is_parallel_safe(self) -> bool {
        self == Self::ParallelSafe
    }
}

/// Single finding hit coordinate and expected source snippet for pre-edit line verification.
#[derive(Debug, Clone)]
pub(super) struct ScriptSite {
    pub(super) line: usize,
    pub(super) snippet: String,
    pub(super) what: String,
}

/// Plan group serialized into generated scripts and prompts.
#[derive(Debug, Clone)]
pub(super) struct ScriptGroup {
    pub(super) wave: &'static str,
    pub(super) rule_id: String,
    pub(super) lang: Lang,
    pub(super) severity: Severity,
    pub(super) priority: &'static str,
    pub(super) count: usize,
    pub(super) action: &'static str,
    pub(super) patch_kind: &'static str,
    pub(super) parallel_safety: ParallelSafety,
    pub(super) fix: String,
    pub(super) rule_verify_cmd: String,
    pub(super) targets: Vec<ScriptTarget>,
}

/// File target with ascending/descending lines, verified sites, shard assignment, and notes.
#[derive(Debug, Clone)]
pub(super) struct ScriptTarget {
    pub(super) file: String,
    /// `0` marks a serial-barrier file; `1..=M` identifies a strictly disjoint parallel shard.
    pub(super) shard: usize,
    pub(super) shard_id: String,
    pub(super) lines: Vec<usize>,
    pub(super) lines_desc: Vec<usize>,
    pub(super) sites: Vec<ScriptSite>,
    pub(super) notes: Vec<String>,
}

/// Serializes `ScriptGroup` slices into the compact JSON payload embedded in scripts.
#[must_use]
pub(super) fn groups_to_json(groups: &[ScriptGroup]) -> Value {
    Value::Array(
        groups
            .iter()
            .map(|g| {
                let targets: Vec<Value> = g
                    .targets
                    .iter()
                    .map(|t| {
                        let sites: Vec<Value> = t
                            .sites
                            .iter()
                            .map(|s| {
                                json!({
                                    "line": s.line,
                                    "snippet": s.snippet,
                                    "what": s.what,
                                })
                            })
                            .collect();
                        json!({
                            "file": t.file,
                            "shard": t.shard,
                            "shard_id": t.shard_id,
                            "lines": t.lines,
                            "lines_desc": t.lines_desc,
                            "sites": sites,
                            "notes": t.notes,
                        })
                    })
                    .collect();
                json!({
                    "wave": g.wave,
                    "rule_id": g.rule_id,
                    "lang": g.lang.as_str(),
                    "severity": g.severity.as_str(),
                    "priority": g.priority,
                    "count": g.count,
                    "action": g.action,
                    "patch_kind": g.patch_kind,
                    "parallel_safe": g.parallel_safety.is_parallel_safe(),
                    "fix": g.fix,
                    "rule_verify_cmd": g.rule_verify_cmd,
                    "targets": targets,
                })
            })
            .collect(),
    )
}

/// Quotes an arbitrary string safely for POSIX `/bin/sh` single-quoted arguments.
#[must_use]
pub(super) fn posix_quote(input: &str) -> String {
    format!("'{}'", input.replace('\'', "'\\''"))
}

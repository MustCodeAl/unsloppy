//! Shared types, glob pre-filters, telemetry records, and batch-chunking helpers for [`super::StepScheduler`].

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use unsloppy_scan::workspace_roots::path_glob_matches;
use unsloppy_schema::types::{Finding, Lang};

/// Access discipline for a scheduled verification step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepAccess {
    /// Step only reads workspace sources/metadata and may overlap with other `ReadOnly` steps.
    ReadOnly,
    /// Step mutates shared workspace files and acts as a full read/write barrier.
    ExclusiveWrite,
}

/// Contended resource category managed by [`super::StepScheduler`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceGroup {
    /// CPU-bound static analysis or read-only companion subprocesses (bounded by `max_jobs`).
    Cpu,
    /// Cargo compile/test/doc commands sharing `./target` (strictly concurrency 1).
    CargoBuild,
    /// Exclusive filesystem write operation (strictly concurrency 1).
    FsWrite,
}

/// Optional language and glob pre-filter allowing steps to skip immediately when no scoped files match.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileGlobFilter {
    /// Language families relevant to this step (empty means no language restriction).
    pub langs: Vec<Lang>,
    /// Glob patterns (e.g. `**/*.rs`, `Cargo.toml`) relevant to this step.
    pub globs: Vec<String>,
}

impl FileGlobFilter {
    /// Builds a filter matching files for one or more language families.
    #[must_use]
    pub fn for_langs(langs: impl IntoIterator<Item = Lang>) -> Self {
        Self {
            langs: langs.into_iter().collect(),
            globs: Vec::new(),
        }
    }

    /// Builds a filter matching any of the supplied POSIX glob patterns.
    #[must_use]
    pub fn for_globs<I, S>(globs: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            langs: Vec::new(),
            globs: globs.into_iter().map(Into::into).collect(),
        }
    }

    /// Returns `true` when `rel_path` matches at least one configured language or glob.
    #[must_use]
    pub fn matches_path(&self, rel_path: &str) -> bool {
        if self.langs.is_empty() && self.globs.is_empty() {
            return true;
        }
        if self
            .globs
            .iter()
            .any(|pat| path_glob_matches(pat, rel_path))
        {
            return true;
        }
        self.langs
            .iter()
            .any(|&lang| path_matches_lang(rel_path, lang))
    }

    /// Returns `true` when at least one path in `files` matches this filter.
    #[must_use]
    pub fn matches_any(&self, files: &[&str]) -> bool {
        if self.langs.is_empty() && self.globs.is_empty() {
            return true;
        }
        files.iter().any(|path| self.matches_path(path))
    }

    /// Describes this filter concisely for skip telemetry messages.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.langs.is_empty() {
            let names: Vec<&str> = self.langs.iter().map(|l| l.as_str()).collect();
            parts.push(format!("lang={}", names.join(",")));
        }
        if !self.globs.is_empty() {
            parts.push(format!("glob={}", self.globs.join(",")));
        }
        if parts.is_empty() {
            "all".to_string()
        } else {
            parts.join(" ")
        }
    }
}

fn is_ts_or_js_name(name: &str) -> bool {
    name.ends_with(".ts")
        || name.ends_with(".tsx")
        || name.ends_with(".mts")
        || name.ends_with(".cts")
        || name.ends_with(".js")
        || name.ends_with(".jsx")
        || name.ends_with(".mjs")
        || name.ends_with(".cjs")
        || matches!(name, "package.json" | "tsconfig.json" | "jsconfig.json")
}

pub(crate) fn infer_lang_from_path(rel_path: &str) -> Lang {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    if name.ends_with(".rs") || name == "Cargo.toml" {
        Lang::Rust
    } else if name.ends_with(".go") || matches!(name, "go.mod" | "go.work") {
        Lang::Go
    } else if is_ts_or_js_name(name) {
        Lang::TypeScript
    } else {
        Lang::Agnostic
    }
}

fn path_matches_lang(rel_path: &str, lang: Lang) -> bool {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    match lang {
        Lang::Rust => {
            name.ends_with(".rs")
                || matches!(
                    name,
                    "Cargo.toml"
                        | "Cargo.lock"
                        | "clippy.toml"
                        | "deny.toml"
                        | "rust-toolchain.toml"
                        | "deslopfy.toml"
                        | "deslopfy-baseline.toml"
                )
        }
        Lang::Go => {
            name.ends_with(".go")
                || matches!(name, "go.mod" | "go.sum" | "go.work" | ".go-arch-lint.yml")
        }
        Lang::TypeScript => is_ts_or_js_name(name),
        Lang::CrossWire => {
            path_matches_lang(rel_path, Lang::Rust)
                || path_matches_lang(rel_path, Lang::Go)
                || path_matches_lang(rel_path, Lang::TypeScript)
        }
        Lang::Agnostic => true,
    }
}

/// Execution outcome for a single scheduled step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepOutcome<T> {
    /// Step closure ran and produced a value.
    Executed(T),
    /// Step was skipped prior to execution (for example due to a non-matching glob filter).
    Skipped {
        /// Human-readable skip reason recorded in telemetry.
        reason: String,
    },
}

/// Telemetry record emitted per scheduled step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepRecord {
    /// Logical step identifier.
    pub name: String,
    /// Declared read/write discipline.
    pub access: StepAccess,
    /// Contended resource group.
    pub resource: ResourceGroup,
    /// True when pre-filtering skipped execution.
    pub skipped: bool,
    /// Optional skip reason when `skipped` is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip_reason: Option<String>,
    /// Execution duration in milliseconds (`0` when skipped).
    pub duration_ms: u64,
}

/// Aggregate concurrency and speedup telemetry for one scheduler invocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchedulerTelemetry {
    /// Effective maximum concurrent worker slots.
    pub max_jobs: usize,
    /// Wall-clock elapsed time across all waves in milliseconds.
    pub wall_clock_ms: u64,
    /// Sum of individual step execution durations in milliseconds.
    pub sum_step_ms: u64,
    /// Ratio of `sum_step_ms / wall_clock_ms` (`>= 1.0` when steps overlap concurrently).
    pub parallel_speedup: f64,
    /// Count of executed steps.
    pub executed_steps: usize,
    /// Count of skipped steps.
    pub skipped_steps: usize,
    /// Per-step telemetry records in submission order.
    pub records: Vec<StepRecord>,
}

impl Default for SchedulerTelemetry {
    fn default() -> Self {
        Self {
            max_jobs: 1,
            wall_clock_ms: 0,
            sum_step_ms: 0,
            parallel_speedup: 1.0,
            executed_steps: 0,
            skipped_steps: 0,
            records: Vec::new(),
        }
    }
}

impl SchedulerTelemetry {
    /// Merges child step records (such as companion sub-steps) while preserving parent wall clock.
    pub fn merge_child(&mut self, child: Self) {
        self.sum_step_ms = self.sum_step_ms.saturating_add(child.sum_step_ms);
        self.executed_steps = self.executed_steps.saturating_add(child.executed_steps);
        self.skipped_steps = self.skipped_steps.saturating_add(child.skipped_steps);
        self.records.extend(child.records);
        self.parallel_speedup = compute_speedup(self.sum_step_ms, self.wall_clock_ms);
    }
}

/// Single unit of work submitted to [`super::StepScheduler`].
pub struct ScheduledStep<'a, T> {
    /// Logical step identifier.
    pub name: String,
    /// Access discipline (`ReadOnly` vs `ExclusiveWrite` barrier).
    pub access: StepAccess,
    /// Contended resource group (`Cpu`, `CargoBuild`, `FsWrite`).
    pub resource: ResourceGroup,
    /// Optional language/glob pre-filter checked against scoped files.
    pub glob_filter: Option<FileGlobFilter>,
    /// Deferred task executed when scheduling constraints permit.
    pub task: Box<dyn FnOnce() -> T + Send + 'a>,
}

impl<T> std::fmt::Debug for ScheduledStep<'_, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScheduledStep")
            .field("name", &self.name)
            .field("access", &self.access)
            .field("resource", &self.resource)
            .field("glob_filter", &self.glob_filter)
            .finish_non_exhaustive()
    }
}

impl<'a, T> ScheduledStep<'a, T> {
    /// Creates a `ReadOnly` + `Cpu` step with no glob filter.
    #[must_use]
    pub fn read_only(name: impl Into<String>, task: impl FnOnce() -> T + Send + 'a) -> Self {
        Self {
            name: name.into(),
            access: StepAccess::ReadOnly,
            resource: ResourceGroup::Cpu,
            glob_filter: None,
            task: Box::new(task),
        }
    }

    /// Creates a `ReadOnly` step bound to [`ResourceGroup::CargoBuild`] (concurrency 1).
    #[must_use]
    pub fn cargo_build(name: impl Into<String>, task: impl FnOnce() -> T + Send + 'a) -> Self {
        Self {
            name: name.into(),
            access: StepAccess::ReadOnly,
            resource: ResourceGroup::CargoBuild,
            glob_filter: None,
            task: Box::new(task),
        }
    }

    /// Creates an `ExclusiveWrite` barrier step bound to [`ResourceGroup::FsWrite`].
    #[must_use]
    pub fn exclusive_write(name: impl Into<String>, task: impl FnOnce() -> T + Send + 'a) -> Self {
        Self {
            name: name.into(),
            access: StepAccess::ExclusiveWrite,
            resource: ResourceGroup::FsWrite,
            glob_filter: None,
            task: Box::new(task),
        }
    }

    /// Attaches a language/glob pre-filter to skip execution when scoped files do not match.
    #[must_use]
    pub fn with_glob_filter(mut self, filter: FileGlobFilter) -> Self {
        self.glob_filter = Some(filter);
        self
    }
}

/// Partitions `files` into balanced contiguous batches sized for up to `max_jobs` workers.
#[must_use]
pub fn partition_file_batches<T: Clone>(
    files: &[T],
    max_jobs: usize,
    min_batch_size: usize,
) -> Vec<Vec<T>> {
    if files.is_empty() {
        return Vec::new();
    }
    let min_size = min_batch_size.max(1);
    let max_chunks = max_jobs.max(1);
    let desired_chunks = files.len().div_ceil(min_size).clamp(1, max_chunks);
    let base = files.len() / desired_chunks;
    let remainder = files.len() % desired_chunks;

    let mut out = Vec::with_capacity(desired_chunks);
    let mut offset = 0usize;
    for chunk_idx in 0..desired_chunks {
        let len = base + usize::from(chunk_idx < remainder);
        if len > 0 {
            out.push(files[offset..offset + len].to_vec());
            offset += len;
        }
    }
    out
}

/// Merges findings from parallel batch executions, deduplicating and sorting deterministically.
#[must_use]
pub fn merge_and_dedup_findings(batches: Vec<Vec<Finding>>) -> Vec<Finding> {
    let mut seen: BTreeSet<(String, String, usize)> = BTreeSet::new();
    let mut merged: Vec<Finding> = batches
        .into_iter()
        .flatten()
        .filter(|f| seen.insert((f.rule_id.clone(), f.file.clone(), f.line)))
        .collect();
    merged.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then_with(|| a.line.cmp(&b.line))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
            .then_with(|| a.severity.cmp(&b.severity))
    });
    merged
}

pub(crate) fn compute_speedup(sum_step_ms: u64, wall_clock_ms: u64) -> f64 {
    if sum_step_ms == 0 || wall_clock_ms == 0 {
        return 1.0;
    }
    let ratio = u64_to_f64_saturating(sum_step_ms) / u64_to_f64_saturating(wall_clock_ms);
    (ratio * 100.0).round() / 100.0
}

fn u64_to_f64_saturating(value: u64) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

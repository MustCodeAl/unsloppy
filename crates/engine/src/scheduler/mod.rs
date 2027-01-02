//! Lock-aware parallel execution scheduler inspired by `hk.jdx.dev`.
//!
//! Runs independent `ReadOnly` checks and companions concurrently across a bounded worker pool
//! while keeping `CargoBuild` steps mutually exclusive (concurrency 1) and enforcing read/write
//! barriers around `ExclusiveWrite` steps.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::Instant;

use unsloppy_schema::config::env_var;
use unsloppy_schema::types::Finding;

mod types;

use types::compute_speedup;
pub(crate) use types::infer_lang_from_path;
pub use types::{
    FileGlobFilter, ResourceGroup, ScheduledStep, SchedulerTelemetry, StepAccess, StepOutcome,
    StepRecord, merge_and_dedup_findings, partition_file_batches,
};

const MAX_AUTO_JOBS: usize = 16;

/// Resolves worker concurrency from explicit `--jobs`, then `UNSLOPPY_JOBS`, then available CPUs.
#[must_use]
pub fn resolve_max_jobs(explicit: Option<usize>) -> usize {
    if let Some(n) = explicit.filter(|&n| n > 0) {
        return n;
    }
    if let Some(raw) = env_var("JOBS")
        && let Ok(parsed) = raw.trim().parse::<usize>()
        && parsed > 0
    {
        return parsed;
    }
    std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(2)
        .clamp(1, MAX_AUTO_JOBS)
}

/// Lock-aware parallel execution scheduler honoring `max_jobs`, `CargoBuild` mutual exclusion,
/// `ExclusiveWrite` barriers, and language/glob pre-filtering.
#[derive(Debug, Clone, Copy)]
pub struct StepScheduler {
    max_jobs: usize,
}

impl StepScheduler {
    /// Creates a scheduler capped at `max_jobs` concurrent workers (minimum 1).
    #[must_use]
    pub fn new(max_jobs: usize) -> Self {
        Self {
            max_jobs: max_jobs.max(1),
        }
    }

    /// Creates a scheduler resolving concurrency from `explicit_jobs` or `UNSLOPPY_JOBS`.
    #[must_use]
    pub fn from_env(explicit_jobs: Option<usize>) -> Self {
        Self::new(resolve_max_jobs(explicit_jobs))
    }

    /// Returns the configured maximum worker count.
    #[must_use]
    pub const fn max_jobs(&self) -> usize {
        self.max_jobs
    }

    /// Executes `steps` in barrier-respecting parallel waves and returns outcomes in submission order.
    #[must_use]
    pub fn execute<'a, T: Send>(
        &self,
        steps: Vec<ScheduledStep<'a, T>>,
        scoped_files: Option<&[&str]>,
    ) -> (Vec<StepOutcome<T>>, SchedulerTelemetry) {
        let wall_start = Instant::now();
        let total = steps.len();
        let mut results: Vec<Option<StepOutcome<T>>> = (0..total).map(|_| None).collect();
        let mut records: Vec<Option<StepRecord>> = (0..total).map(|_| None).collect();
        let runnable = filter_steps_by_glob(steps, scoped_files, &mut results, &mut records);

        let mut wave: Vec<(usize, ScheduledStep<'a, T>)> = Vec::new();
        for (idx, step) in runnable {
            if step.access == StepAccess::ExclusiveWrite {
                if !wave.is_empty() {
                    run_read_wave(
                        self.max_jobs,
                        std::mem::take(&mut wave),
                        &mut results,
                        &mut records,
                    );
                }
                execute_single_step(idx, step, &mut results, &mut records);
            } else {
                wave.push((idx, step));
            }
        }
        if !wave.is_empty() {
            run_read_wave(self.max_jobs, wave, &mut results, &mut records);
        }

        finalize_execution(self.max_jobs, wall_start, results, records)
    }

    /// Splits `files` into balanced batches, runs `runner` concurrently across batches, and merges
    /// findings deterministically (sorted and deduplicated).
    #[must_use]
    pub fn run_batched_file_step<F>(
        &self,
        step_name: &str,
        files: &[String],
        min_batch_size: usize,
        runner: F,
    ) -> (Vec<Finding>, SchedulerTelemetry)
    where
        F: Fn(&[String]) -> Vec<Finding> + Sync,
    {
        let chunks = partition_file_batches(files, self.max_jobs, min_batch_size);
        if chunks.is_empty() {
            return (Vec::new(), SchedulerTelemetry::default());
        }
        let runner_ref = &runner;
        let steps: Vec<ScheduledStep<'_, Vec<Finding>>> = chunks
            .into_iter()
            .enumerate()
            .map(|(idx, chunk)| {
                ScheduledStep::read_only(format!("{step_name}[batch:{idx}]"), move || {
                    runner_ref(&chunk)
                })
            })
            .collect();
        let (outcomes, telemetry) = self.execute(steps, None);
        let batches: Vec<Vec<Finding>> = outcomes
            .into_iter()
            .filter_map(|out| match out {
                StepOutcome::Executed(items) => Some(items),
                StepOutcome::Skipped { .. } => None,
            })
            .collect();
        (merge_and_dedup_findings(batches), telemetry)
    }
}

fn filter_steps_by_glob<'a, T>(
    steps: Vec<ScheduledStep<'a, T>>,
    scoped_files: Option<&[&str]>,
    results: &mut [Option<StepOutcome<T>>],
    records: &mut [Option<StepRecord>],
) -> Vec<(usize, ScheduledStep<'a, T>)> {
    let mut runnable = Vec::with_capacity(steps.len());
    for (idx, step) in steps.into_iter().enumerate() {
        if let Some(files) = scoped_files
            && let Some(ref filter) = step.glob_filter
            && !filter.matches_any(files)
        {
            let reason = format!(
                "skipped: no scoped files matched filter ({})",
                filter.describe()
            );
            records[idx] = Some(StepRecord {
                name: step.name,
                access: step.access,
                resource: step.resource,
                skipped: true,
                skip_reason: Some(reason.clone()),
                duration_ms: 0,
            });
            results[idx] = Some(StepOutcome::Skipped { reason });
            continue;
        }
        runnable.push((idx, step));
    }
    runnable
}

fn execute_single_step<T>(
    idx: usize,
    step: ScheduledStep<'_, T>,
    results: &mut [Option<StepOutcome<T>>],
    records: &mut [Option<StepRecord>],
) {
    let step_start = Instant::now();
    let value = (step.task)();
    let duration_ms = elapsed_ms(step_start);
    records[idx] = Some(StepRecord {
        name: step.name,
        access: step.access,
        resource: step.resource,
        skipped: false,
        skip_reason: None,
        duration_ms,
    });
    results[idx] = Some(StepOutcome::Executed(value));
}

fn finalize_execution<T>(
    max_jobs: usize,
    wall_start: Instant,
    results: Vec<Option<StepOutcome<T>>>,
    records: Vec<Option<StepRecord>>,
) -> (Vec<StepOutcome<T>>, SchedulerTelemetry) {
    let wall_clock_ms = elapsed_ms(wall_start);
    let final_records: Vec<StepRecord> = records.into_iter().flatten().collect();
    let sum_step_ms: u64 = final_records
        .iter()
        .fold(0u64, |acc, rec| acc.saturating_add(rec.duration_ms));
    let skipped_steps = final_records.iter().filter(|rec| rec.skipped).count();
    let executed_steps = final_records.len().saturating_sub(skipped_steps);
    let final_outcomes: Vec<StepOutcome<T>> = results
        .into_iter()
        .map(|slot| {
            slot.unwrap_or_else(|| StepOutcome::Skipped {
                reason: "worker terminated without producing output".to_string(),
            })
        })
        .collect();

    let telemetry = SchedulerTelemetry {
        max_jobs,
        wall_clock_ms,
        sum_step_ms,
        parallel_speedup: compute_speedup(sum_step_ms, wall_clock_ms),
        executed_steps,
        skipped_steps,
        records: final_records,
    };
    (final_outcomes, telemetry)
}

struct WaveQueue<'a, T> {
    pending: VecDeque<(usize, ScheduledStep<'a, T>)>,
    cargo_busy: bool,
    fs_write_busy: bool,
}

impl<T> WaveQueue<'_, T> {
    const fn resource_available(&self, resource: ResourceGroup) -> bool {
        match resource {
            ResourceGroup::Cpu => true,
            ResourceGroup::CargoBuild => !self.cargo_busy,
            ResourceGroup::FsWrite => !self.fs_write_busy,
        }
    }
}

fn run_read_wave<'a, T: Send>(
    max_jobs: usize,
    wave: Vec<(usize, ScheduledStep<'a, T>)>,
    results: &mut [Option<StepOutcome<T>>],
    records: &mut [Option<StepRecord>],
) {
    let worker_count = max_jobs.min(wave.len()).max(1);
    if worker_count == 1 {
        for (idx, step) in wave {
            execute_single_step(idx, step, results, records);
        }
        return;
    }

    let queue = Mutex::new(WaveQueue {
        pending: VecDeque::from(wave),
        cargo_busy: false,
        fs_write_busy: false,
    });
    let wake = Condvar::new();
    let completed: Mutex<Vec<(usize, T, StepRecord)>> = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            scope.spawn(|| run_worker_loop(&queue, &wake, &completed));
        }
    });

    if let Ok(done) = completed.into_inner() {
        for (idx, value, rec) in done {
            records[idx] = Some(rec);
            results[idx] = Some(StepOutcome::Executed(value));
        }
    }
}

fn run_worker_loop<T: Send>(
    queue: &Mutex<WaveQueue<'_, T>>,
    wake: &Condvar,
    completed: &Mutex<Vec<(usize, T, StepRecord)>>,
) {
    loop {
        let Some((idx, step)) = take_next_runnable(queue, wake) else {
            return;
        };
        let resource = step.resource;
        let name = step.name;
        let access = step.access;
        let step_start = Instant::now();
        let value = (step.task)();
        let duration_ms = elapsed_ms(step_start);

        if let Ok(mut state) = queue.lock() {
            let queue_state = &mut *state;
            release_resource(
                resource,
                &mut queue_state.cargo_busy,
                &mut queue_state.fs_write_busy,
            );
            wake.notify_all();
        }
        if let Ok(mut done) = completed.lock() {
            done.push((
                idx,
                value,
                StepRecord {
                    name,
                    access,
                    resource,
                    skipped: false,
                    skip_reason: None,
                    duration_ms,
                },
            ));
        }
    }
}

fn take_next_runnable<'a, T>(
    queue: &Mutex<WaveQueue<'a, T>>,
    wake: &Condvar,
) -> Option<(usize, ScheduledStep<'a, T>)> {
    let mut state = queue.lock().ok()?;
    loop {
        if state.pending.is_empty() {
            return None;
        }
        if let Some(pos) = state
            .pending
            .iter()
            .position(|(_, s)| state.resource_available(s.resource))
            && let Some((idx, step)) = state.pending.remove(pos)
        {
            let queue_state = &mut *state;
            mark_resource_busy(
                step.resource,
                &mut queue_state.cargo_busy,
                &mut queue_state.fs_write_busy,
            );
            return Some((idx, step));
        }
        state = wake.wait(state).ok()?;
    }
}

const fn mark_resource_busy(
    resource: ResourceGroup,
    cargo_busy: &mut bool,
    fs_write_busy: &mut bool,
) {
    match resource {
        ResourceGroup::Cpu => {}
        ResourceGroup::CargoBuild => *cargo_busy = true,
        ResourceGroup::FsWrite => *fs_write_busy = true,
    }
}

const fn release_resource(
    resource: ResourceGroup,
    cargo_busy: &mut bool,
    fs_write_busy: &mut bool,
) {
    match resource {
        ResourceGroup::Cpu => {}
        ResourceGroup::CargoBuild => *cargo_busy = false,
        ResourceGroup::FsWrite => *fs_write_busy = false,
    }
}

fn elapsed_ms(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
}

//! Top-level workflows for `check`, `gate`, `doctor`, and `init`.

use std::fs;
use std::path::Path;

use unsloppy_schema::config::load_repo_config;
use unsloppy_schema::types::Lang;
use unsloppy_sys::atomic_write;

mod check;
mod check_tracks;
mod gate;
mod helpers;

pub use self::check::{
    ApplyMode, CheckOptions, CheckReport, GateOptions, GateReport, recompute_summary_counts,
    run_check,
};
use self::check::{load_engine_config, run_check_internal, select_packs};
pub use self::gate::run_gate;
pub use crate::native_cache::{CachePolicy, CacheStats};
pub use crate::pack::{CompanionMode, HunkFilter, ScanScope};
use crate::pack::{DoctorCheck, InitAction, InitExecutable, LanguagePack};
pub use crate::scheduler::{
    FileGlobFilter, ResourceGroup, ScheduledStep, SchedulerTelemetry, StepAccess, StepOutcome,
    StepRecord, StepScheduler, merge_and_dedup_findings, partition_file_batches, resolve_max_jobs,
};

/// Runs environment and toolchain diagnostic probes concurrently via `std::thread::scope`.
#[must_use]
pub fn run_doctor(root: &Path, packs: &[&dyn LanguagePack]) -> Vec<DoctorCheck> {
    let config = load_repo_config(root).unwrap_or_default();
    let enabled = select_packs(root, &config, None, packs);
    let mut all_checks = Vec::new();
    std::thread::scope(|scope| {
        let h_comp = scope.spawn(|| crate::doctor_companions::probe_companions(root));
        let handles: Vec<_> = enabled
            .iter()
            .map(|pack| scope.spawn(move || pack.doctor_probes(root)))
            .collect();
        for handle in handles {
            if let Ok(list) = handle.join() {
                all_checks.extend(list);
            }
        }
        if let Ok(comp) = h_comp.join() {
            all_checks.extend(comp);
        }
    });
    crate::doctor_companions::dedup_doctor_checks(&mut all_checks);
    all_checks
}

/// Plans or writes starter configuration files and git hooks across detected packs.
///
/// # Errors
/// Returns an error if writing an initialized file or hook fails.
pub fn run_init(
    root: &Path,
    mode: ApplyMode,
    packs: &[&dyn LanguagePack],
) -> Result<Vec<InitAction>, String> {
    let config = load_engine_config(root)?;
    let enabled = select_packs(root, &config, None, packs);
    let enabled_langs: Vec<Lang> = enabled.iter().map(|p| p.lang()).collect();
    let mut raw_actions = Vec::new();
    for pack in enabled {
        raw_actions.extend(pack.init_actions(root));
    }
    let actions = crate::step_exec::merge_init_actions(raw_actions, &enabled_langs);

    if mode == ApplyMode::Apply {
        for action in &actions {
            if action.disposition == "keep" {
                continue;
            }
            let target = root.join(&action.rel_path);
            atomic_write(&target, action.content.as_bytes()).map_err(|err| {
                format!(
                    "Failed writing initialized file '{}': {err}.",
                    target.display()
                )
            })?;
            #[cfg(unix)]
            if action.executable == InitExecutable::Script {
                use std::os::unix::fs::PermissionsExt;
                let perms = fs::Permissions::from_mode(0o755);
                fs::set_permissions(&target, perms).map_err(|err| {
                    format!(
                        "Wrote '{}', but failed marking it executable: {err}.",
                        target.display()
                    )
                })?;
            }
        }
    }

    Ok(actions)
}

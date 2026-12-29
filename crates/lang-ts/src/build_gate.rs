//! Post-build D1 TypeScript checks (`tsc --noEmit`, `oxlint`/`biome`/`eslint`, `knip`, `deslop-please`) and target-triggered `pre-pr` D2 `ts_tla` across root and nested monorepo projects.

use std::path::{Path, PathBuf};

use unsloppy_engine::companion_deslop_please::run_deslop_please_gate_step;
use unsloppy_engine::pack::{FailFastMode, GateContext, missing_tool_step};
use unsloppy_engine::step_exec::{qualify_step_name, run_bounded_step, should_skip_step};
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::types::{Phase, Status, StepResult};
use unsloppy_sys::probe_tool;

/// Runs TypeScript D1 verification steps across discovered TS roots honoring `--skip` and `--fail-fast`.
#[must_use]
pub fn run_ts_build_steps(ctx: &GateContext<'_>) -> Vec<StepResult> {
    let discovered = WorkspaceRoots::discover_on_disk(ctx.root);
    let ts_roots = discovered.ts_roots();
    let targets: Vec<(String, PathBuf)> = if ts_roots.is_empty() {
        vec![(String::new(), ctx.root.to_path_buf())]
    } else {
        ts_roots
            .iter()
            .map(|sub| {
                let path = if sub.is_empty() {
                    ctx.root.to_path_buf()
                } else {
                    ctx.root.join(sub)
                };
                (sub.clone(), path)
            })
            .collect()
    };

    type TsStepFn = fn(&Path) -> StepResult;
    let planned: &[(&str, TsStepFn)] = &[
        ("ts_typecheck", run_typecheck_step),
        ("ts_lint", run_lint_step),
        ("ts_knip", run_knip_step),
    ];

    let mut steps = Vec::new();
    for (sub, target_root) in &targets {
        let active_planned: Vec<(String, TsStepFn)> = planned
            .iter()
            .filter_map(|&(name, func)| {
                let qualified = qualify_step_name(name, sub);
                (!should_skip_step(ctx.skip_steps, name, &qualified)).then_some((qualified, func))
            })
            .collect();
        let dp_name = qualify_step_name("ts_deslop_please", sub);
        let run_dp = !should_skip_step(ctx.skip_steps, "ts_deslop_please", &dp_name);
        let tla_name = qualify_step_name("ts_tla", sub);
        let tla_specs = if ctx.phase == Phase::PrePr
            && !should_skip_step(ctx.skip_steps, "ts_tla", &tla_name)
        {
            let layout = if targets.len() == 1 {
                crate::tla::TargetLayout::SingleTarget
            } else {
                crate::tla::TargetLayout::MultiTarget
            };
            crate::tla::discover_tla_specs(ctx.root, target_root, sub, ctx.config, layout)
        } else {
            Vec::new()
        };

        if ctx.fail_fast == FailFastMode::RunAll {
            std::thread::scope(|scope| {
                let main_handles: Vec<_> = active_planned
                    .into_iter()
                    .map(|(qualified, func)| {
                        scope.spawn(move || {
                            let mut res = func(target_root);
                            res.name = qualified;
                            res
                        })
                    })
                    .collect();
                let dp_handle = run_dp.then(|| {
                    scope.spawn(|| {
                        let mut res = run_deslop_please_gate_step(
                            "ts_deslop_please",
                            "typescript",
                            target_root,
                            ctx.config,
                        );
                        res.name = dp_name;
                        res
                    })
                });
                let tla_handle = (!tla_specs.is_empty()).then(|| {
                    scope.spawn(|| {
                        let mut res = crate::tla::run_tla_step(ctx.root, target_root, &tla_specs);
                        res.name = tla_name;
                        res
                    })
                });
                for h in main_handles {
                    if let Ok(res) = h.join() {
                        steps.push(res);
                    }
                }
                if let Some(h) = dp_handle
                    && let Ok(res) = h.join()
                {
                    steps.push(res);
                }
                if let Some(h) = tla_handle
                    && let Ok(res) = h.join()
                {
                    steps.push(res);
                }
            });
            continue;
        }

        for (qualified, func) in active_planned {
            let mut res = func(target_root);
            res.name = qualified;
            let failed = res.status == Status::Fail;
            steps.push(res);
            if failed {
                return steps;
            }
        }
        if run_dp {
            let mut res = run_deslop_please_gate_step(
                "ts_deslop_please",
                "typescript",
                target_root,
                ctx.config,
            );
            res.name = dp_name;
            let failed = res.status == Status::Fail;
            steps.push(res);
            if failed {
                return steps;
            }
        }
        if !tla_specs.is_empty() {
            let mut res = crate::tla::run_tla_step(ctx.root, target_root, &tla_specs);
            res.name = tla_name;
            let failed = res.status == Status::Fail;
            steps.push(res);
            if failed {
                return steps;
            }
        }
    }

    if ctx.phase == Phase::PrePr && !should_skip_step(ctx.skip_steps, "ts_tla", "ts_tla") {
        let partition = crate::tla::partition_configured_tla_specs(
            ctx.root,
            &targets,
            &ctx.config.ts_tla_specs,
        );
        if !partition.missing_or_invalid.is_empty() {
            let res = crate::tla::missing_specs_step(&partition.missing_or_invalid);
            steps.push(res);
            if ctx.fail_fast == FailFastMode::StopOnFailure {
                return steps;
            }
        }
        if !partition.unowned_root_specs.is_empty() {
            let res = crate::tla::run_tla_step(ctx.root, ctx.root, &partition.unowned_root_specs);
            steps.push(res);
        }
    }
    steps
}

fn run_typecheck_step(root: &Path) -> StepResult {
    if probe_tool("tsc", "--version", root).is_some() {
        return run_bounded_step(
            "ts_typecheck",
            "tsc",
            &["--noEmit"],
            root,
            "`tsc --noEmit` passed cleanly",
            "`tsc --noEmit` reported TypeScript type errors.",
        );
    }
    let local_tsc = root.join("node_modules/.bin/tsc");
    if local_tsc.is_file() {
        return run_bounded_step(
            "ts_typecheck",
            &local_tsc.to_string_lossy(),
            &["--noEmit"],
            root,
            "`tsc --noEmit` passed cleanly",
            "`tsc --noEmit` reported TypeScript type errors.",
        );
    }
    missing_tool_step(
        "ts_typecheck",
        "bun add -d typescript or npm i -g typescript",
    )
}

fn run_lint_step(root: &Path) -> StepResult {
    if probe_tool("oxlint", "--version", root).is_some() {
        return run_bounded_step(
            "ts_lint",
            "oxlint",
            &["."],
            root,
            "`oxlint` passed cleanly",
            "`oxlint` reported TypeScript lint errors.",
        );
    }
    if probe_tool("biome", "--version", root).is_some() {
        return run_bounded_step(
            "ts_lint",
            "biome",
            &["check", "."],
            root,
            "`biome check` passed cleanly",
            "`biome check` reported lint or formatting issues.",
        );
    }
    if probe_tool("eslint", "--version", root).is_some() {
        return run_bounded_step(
            "ts_lint",
            "eslint",
            &["."],
            root,
            "`eslint` passed cleanly",
            "`eslint` reported lint violations.",
        );
    }
    missing_tool_step("ts_lint", "bun add -d oxlint (or biome / eslint)")
}

fn run_knip_step(root: &Path) -> StepResult {
    if !root.join("package.json").is_file() {
        return StepResult {
            name: "ts_knip".to_string(),
            layer: unsloppy_schema::types::Layer::BuildD1,
            status: Status::Pass,
            duration_ms: 0,
            summary: "Skipped `knip` (sub-directory tsconfig has no standalone `package.json`)"
                .to_string(),
            details: Vec::new(),
            test_counts: None,
        };
    }
    if probe_tool("knip", "--version", root).is_some() {
        return run_bounded_step(
            "ts_knip",
            "knip",
            &[],
            root,
            "`knip` found zero unused TypeScript files or exports",
            "`knip` found dead files, exports, or unused dependencies.",
        );
    }
    missing_tool_step("ts_knip", "bun add -d knip")
}

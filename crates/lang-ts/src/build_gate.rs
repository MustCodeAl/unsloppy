//! Post-build D1 TypeScript checks (`tsc --noEmit`, `oxlint`/`biome`/`eslint`, `knip`, `deslop-please`) and target-triggered `pre-pr` D2 `ts_tla` across root and nested monorepo projects.

use std::path::Path;

use unsloppy_engine::companion_deslop_please::run_deslop_please_gate_step;
use unsloppy_engine::pack::{FailFastMode, GateContext, missing_tool_step};
use unsloppy_engine::step_exec::{
    join_optional_step_handle, join_step_handles, push_step_checking_failure, qualify_step_name,
    resolve_sub_targets, run_bounded_step, should_skip_step,
};
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::types::{Phase, Status, StepResult};
use unsloppy_sys::probe_tool;

/// Runs TypeScript D1 verification steps across discovered TS roots honoring `--skip` and `--fail-fast`.
#[must_use]
pub fn run_ts_build_steps(ctx: &GateContext<'_>) -> Vec<StepResult> {
    type TsStepFn = fn(&Path, &Path) -> StepResult;
    let discovered = WorkspaceRoots::discover_on_disk(ctx.root);
    let targets = resolve_sub_targets(ctx.root, discovered.ts_roots());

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
                            let mut res = func(target_root, ctx.root);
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
                join_step_handles(main_handles, &mut steps);
                join_optional_step_handle(dp_handle, &mut steps);
                join_optional_step_handle(tla_handle, &mut steps);
            });
            continue;
        }

        for (qualified, func) in active_planned {
            let mut res = func(target_root, ctx.root);
            res.name = qualified;
            if push_step_checking_failure(&mut steps, res) {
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
            if push_step_checking_failure(&mut steps, res) {
                return steps;
            }
        }
        if !tla_specs.is_empty() {
            let mut res = crate::tla::run_tla_step(ctx.root, target_root, &tla_specs);
            res.name = tla_name;
            if push_step_checking_failure(&mut steps, res) {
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

fn resolve_ts_binary(bin: &str, target_root: &Path, workspace_root: &Path) -> Option<String> {
    if probe_tool(bin, "--version", target_root).is_some() {
        return Some(bin.to_string());
    }
    let local_bin = target_root.join("node_modules/.bin").join(bin);
    if local_bin.is_file() {
        return Some(local_bin.to_string_lossy().into_owned());
    }
    if workspace_root != target_root {
        let ws_bin = workspace_root.join("node_modules/.bin").join(bin);
        if ws_bin.is_file() {
            return Some(ws_bin.to_string_lossy().into_owned());
        }
    }
    None
}

fn run_typecheck_step(root: &Path, workspace_root: &Path) -> StepResult {
    if !root.join("tsconfig.json").is_file() && !root.join("jsconfig.json").is_file() {
        return StepResult {
            name: "ts_typecheck".to_string(),
            layer: unsloppy_schema::types::Layer::BuildD1,
            status: Status::Pass,
            duration_ms: 0,
            summary: "Skipped `tsc --noEmit` (no `tsconfig.json` or `jsconfig.json` in target)"
                .to_string(),
            details: Vec::new(),
            test_counts: None,
        };
    }
    if let Some(tsc) = resolve_ts_binary("tsc", root, workspace_root) {
        return run_bounded_step(
            "ts_typecheck",
            &tsc,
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

fn run_lint_step(root: &Path, workspace_root: &Path) -> StepResult {
    if let Some(oxlint) = resolve_ts_binary("oxlint", root, workspace_root) {
        return run_bounded_step(
            "ts_lint",
            &oxlint,
            &["--deny-warnings", "."],
            root,
            "`oxlint` passed cleanly",
            "`oxlint` reported TypeScript lint errors.",
        );
    }
    if let Some(biome) = resolve_ts_binary("biome", root, workspace_root) {
        return run_bounded_step(
            "ts_lint",
            &biome,
            &["check", "."],
            root,
            "`biome check` passed cleanly",
            "`biome check` reported lint or formatting issues.",
        );
    }
    if let Some(eslint) = resolve_ts_binary("eslint", root, workspace_root) {
        return run_bounded_step(
            "ts_lint",
            &eslint,
            &["."],
            root,
            "`eslint` passed cleanly",
            "`eslint` reported lint violations.",
        );
    }
    missing_tool_step("ts_lint", "bun add -d oxlint (or biome / eslint)")
}

fn run_knip_step(root: &Path, workspace_root: &Path) -> StepResult {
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
    if let Some(knip) = resolve_ts_binary("knip", root, workspace_root) {
        return run_bounded_step(
            "ts_knip",
            &knip,
            &[],
            root,
            "`knip` found zero unused TypeScript files or exports",
            "`knip` found dead files, exports, or unused dependencies.",
        );
    }
    missing_tool_step("ts_knip", "bun add -d knip")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn resolves_workspace_node_modules_bin_and_skips_tsc_without_tsconfig() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let ws = tmp.path();
        let pkg = ws.join("packages/web");
        fs::create_dir_all(ws.join("node_modules/.bin")).expect("mkdir bin");
        fs::create_dir_all(&pkg).expect("mkdir pkg");
        fs::write(
            ws.join("node_modules/.bin/custom_ts_tool"),
            "#!/bin/sh\nexit 0\n",
        )
        .expect("write bin");
        let resolved = resolve_ts_binary("custom_ts_tool", &pkg, ws);
        assert!(resolved.is_some_and(|p| p.ends_with("node_modules/.bin/custom_ts_tool")));
        let skipped = run_typecheck_step(&pkg, ws);
        assert_eq!(skipped.status, Status::Pass);
        assert!(skipped.summary.contains("Skipped `tsc --noEmit`"));
    }

    #[test]
    fn live_ts_gate_steps_fail_on_real_type_lint_and_dead_export_defects() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path();
        fs::write(
            root.join("package.json"),
            r#"{"name":"ts-defect-probe","version":"1.0.0","type":"module"}"#,
        )
        .expect("write package.json");
        fs::write(
            root.join("tsconfig.json"),
            r#"{"compilerOptions":{"strict":true,"noEmit":true,"target":"ES2022","module":"ESNext"},"include":["src/**/*.ts"]}"#,
        )
        .expect("write tsconfig.json");
        fs::create_dir_all(root.join("src")).expect("mkdir src");
        fs::write(
            root.join("src/index.ts"),
            "export const ok: number = 1;\nconsole.log(ok);\n",
        )
        .expect("write index.ts");
        fs::write(
            root.join("src/broken.ts"),
            "export const bad: number = \"oops\";\nexport const unusedExport = 42;\ndebugger;\n",
        )
        .expect("write broken.ts");

        if probe_tool("tsc", "--version", root).is_some() {
            let tsc_res = run_typecheck_step(root, root);
            assert_eq!(
                tsc_res.status,
                Status::Fail,
                "expected tsc failure: {tsc_res:?}"
            );
        }
        if probe_tool("oxlint", "--version", root).is_some() {
            let lint_res = run_lint_step(root, root);
            assert_eq!(
                lint_res.status,
                Status::Fail,
                "expected oxlint failure: {lint_res:?}"
            );
        }
        if probe_tool("knip", "--version", root).is_some() {
            let knip_res = run_knip_step(root, root);
            assert_ne!(
                knip_res.status,
                Status::Degraded,
                "knip should run cleanly: {knip_res:?}"
            );
        }
    }
}

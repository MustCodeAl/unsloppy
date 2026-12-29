//! Post-build D1 Rust verification steps (`fmt`, `clippy`, `test`, `doc`, `deny`, `machete`, `deslop-please`, `deslopfy`) and target-triggered `rust_kani`.

mod extra_steps;
mod extra_tools;
mod helpers;
pub use helpers::{repo_has_kani_proofs, repo_has_semver_target};

use std::path::{Path, PathBuf};

use unsloppy_engine::pack::{FailFastMode, GateContext, missing_tool_step};
use unsloppy_engine::step_exec::{
    count_rust_compile_errors, gate_step_timeout_ms, is_rust_compile_failure, qualify_step_name,
    run_bounded_step, run_bounded_step_env, should_skip_step, step_from_command_output,
};
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::types::{Layer, Phase, RepoConfig, Status, StepResult};
use unsloppy_sys::{probe_tool, run_command_bounded};

use self::extra_steps::{
    is_binary_only_single_crate, run_deny_step, run_deslop_please_step, run_deslopfy_step,
    run_machete_step, run_test_cmd_step,
};
use self::helpers::{combine_test_counts, feature_args};

/// Runs Rust D1 build verification checks across root or nested Cargo roots honoring `--skip`,
/// `--fail-fast`, and `unsloppy.toml` feature flags.
///
/// Independent non-compiling checks (`rust_fmt`, `rust_deny`, `rust_machete`, `rust_deslop_please`,
/// `rust_deslopfy`) execute in parallel alongside the serialized Cargo compile pipeline
/// (`rust_clippy` -> `rust_test` -> `rust_doc`). If compilation fails, downstream compile-dependent
/// steps short-circuit cleanly with a clear explanation while non-compiling checks still complete.
#[must_use]
pub fn run_rust_build_steps(ctx: &GateContext<'_>) -> Vec<StepResult> {
    let discovered = WorkspaceRoots::discover_on_disk(ctx.root);
    let rust_roots = discovered.rust_roots();
    let targets: Vec<(String, PathBuf)> = if rust_roots.is_empty() {
        vec![(String::new(), ctx.root.to_path_buf())]
    } else {
        rust_roots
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

    let mut steps = Vec::new();
    for (sub, target_root) in &targets {
        if ctx.fail_fast == FailFastMode::StopOnFailure {
            if run_target_sequential(ctx, sub, target_root, &mut steps) {
                return steps;
            }
        } else {
            run_target_parallel_tracks(ctx, sub, target_root, &mut steps);
        }
    }

    steps
}

fn skipped_compile_blocked_step(name: String, layer: Layer, blocker: &str) -> StepResult {
    StepResult {
        name,
        layer,
        status: Status::Degraded,
        duration_ms: 0,
        summary: format!("Skipped: blocked by compilation errors in `{blocker}`."),
        details: vec![
            "Fix the Rust compiler error(s) above, then re-run `unsloppy gate`.".to_string(),
        ],
        test_counts: None,
    }
}

fn run_target_parallel_tracks(
    ctx: &GateContext<'_>,
    sub: &str,
    target_root: &Path,
    out: &mut Vec<StepResult>,
) {
    type GateStepFn = fn(&Path, &RepoConfig) -> StepResult;
    let non_compile_specs: &[(&str, GateStepFn)] = &[
        ("rust_fmt", run_fmt_step),
        ("rust_deny", run_deny_step),
        ("rust_machete", run_machete_step),
        ("rust_deslop_please", run_deslop_please_step),
        ("rust_deslopfy", run_deslopfy_step),
    ];

    let extra_non_compile = extra_tools::non_compile_extra_rust_specs(ctx, target_root);
    let (mut non_compile_map, compile_steps) = std::thread::scope(|scope| {
        let mut nc_handles = Vec::new();
        for &(name, func) in non_compile_specs {
            let qualified = qualify_step_name(name, sub);
            if should_skip_step(ctx.skip_steps, name, &qualified) {
                continue;
            }
            let h = scope.spawn(move || {
                let mut res = func(target_root, ctx.config);
                res.name = qualified;
                (name, res)
            });
            nc_handles.push(h);
        }
        for &(name, func) in &extra_non_compile {
            let qualified = qualify_step_name(name, sub);
            if should_skip_step(ctx.skip_steps, name, &qualified) {
                continue;
            }
            let h = scope.spawn(move || {
                let mut res = func(target_root);
                res.name = qualified;
                (name, res)
            });
            nc_handles.push(h);
        }

        let compile_handle = scope.spawn(|| run_compile_track(ctx, sub, target_root));

        let mut nc_results = std::collections::BTreeMap::new();
        for h in nc_handles {
            if let Ok((base, res)) = h.join() {
                nc_results.insert(base, res);
            }
        }
        let c_res = compile_handle.join().unwrap_or_default();
        (nc_results, c_res)
    });

    if let Some(fmt_res) = non_compile_map.remove("rust_fmt") {
        out.push(fmt_res);
    }
    let mut compile_by_base = std::collections::BTreeMap::new();
    let mut other_compile = Vec::new();
    for step in compile_steps {
        let base = step
            .name
            .split('(')
            .next()
            .unwrap_or(step.name.as_str())
            .to_string();
        if matches!(
            base.as_str(),
            "rust_clippy"
                | "rust_test"
                | "rust_doc"
                | "rust_kani"
                | "rust_semver_checks"
                | "rust_geiger"
                | "rust_llvm_cov"
                | "rust_careful"
                | "rust_mutants"
                | "rust_anneal"
        ) {
            compile_by_base.insert(base, step);
        } else {
            other_compile.push(step);
        }
    }
    for base in [
        "rust_clippy",
        "rust_test",
        "rust_doc",
        "rust_deny",
        "rust_machete",
        "rust_deslop_please",
        "rust_deslopfy",
        "rust_kani",
        "rust_semver_checks",
        "rust_audit",
        "rust_outdated",
        "rust_geiger",
        "rust_llvm_cov",
        "rust_careful",
        "rust_mutants",
        "rust_hakari",
        "rust_vet",
        "rust_anneal",
    ] {
        if let Some(res) = compile_by_base.remove(base) {
            out.push(res);
        } else if let Some(res) = non_compile_map.remove(base) {
            out.push(res);
        }
    }
    out.extend(other_compile);
}

fn run_compile_track(ctx: &GateContext<'_>, sub: &str, target_root: &Path) -> Vec<StepResult> {
    let mut steps = Vec::new();
    let mut compile_blocker: Option<String> = None;

    let clippy_name = qualify_step_name("rust_clippy", sub);
    if !should_skip_step(ctx.skip_steps, "rust_clippy", &clippy_name) {
        let (mut res, compile_failed) = run_clippy_step_checked(target_root, ctx.config);
        res.name.clone_from(&clippy_name);
        if compile_failed {
            compile_blocker = Some(clippy_name);
        }
        steps.push(res);
    }

    let test_name = qualify_step_name("rust_test", sub);
    if !should_skip_step(ctx.skip_steps, "rust_test", &test_name) {
        if let Some(ref blocker) = compile_blocker {
            steps.push(skipped_compile_blocked_step(
                test_name,
                Layer::BuildD1,
                blocker,
            ));
        } else {
            let (mut res, compile_failed) = run_test_step_checked(target_root, ctx.config);
            res.name.clone_from(&test_name);
            if compile_failed {
                compile_blocker = Some(test_name);
            }
            steps.push(res);
        }
    }

    let doc_name = qualify_step_name("rust_doc", sub);
    if !should_skip_step(ctx.skip_steps, "rust_doc", &doc_name) {
        if let Some(ref blocker) = compile_blocker {
            steps.push(skipped_compile_blocked_step(
                doc_name,
                Layer::BuildD1,
                blocker,
            ));
        } else {
            let mut res = run_doc_step(target_root, ctx.config);
            res.name = doc_name;
            steps.push(res);
        }
    }

    let kani_name = qualify_step_name("rust_kani", sub);
    if ctx.phase == Phase::PrePr
        && !should_skip_step(ctx.skip_steps, "rust_kani", &kani_name)
        && repo_has_kani_proofs(target_root)
    {
        if let Some(ref blocker) = compile_blocker {
            steps.push(skipped_compile_blocked_step(
                kani_name,
                Layer::RuntimeD2,
                blocker,
            ));
        } else {
            let mut res = run_kani_step(target_root);
            res.name = kani_name;
            steps.push(res);
        }
    }

    let semver_name = qualify_step_name("rust_semver_checks", sub);
    if ctx.phase == Phase::PrePr
        && !should_skip_step(ctx.skip_steps, "rust_semver_checks", &semver_name)
        && repo_has_semver_target(target_root)
    {
        if let Some(ref blocker) = compile_blocker {
            steps.push(skipped_compile_blocked_step(
                semver_name,
                Layer::BuildD1,
                blocker,
            ));
        } else {
            let mut res = run_semver_checks_step(target_root);
            res.name = semver_name;
            steps.push(res);
        }
    }

    if compile_blocker.is_none() {
        let _ = extra_tools::run_compile_extra_rust_steps(ctx, sub, target_root, &mut steps);
    }
    steps
}

fn run_target_sequential(
    ctx: &GateContext<'_>,
    sub: &str,
    target_root: &Path,
    steps: &mut Vec<StepResult>,
) -> bool {
    type GateStepFn = fn(&Path, &RepoConfig) -> StepResult;
    let planned: &[(&str, GateStepFn)] = &[
        ("rust_fmt", run_fmt_step),
        ("rust_clippy", run_clippy_step),
        ("rust_test", run_test_step),
        ("rust_doc", run_doc_step),
        ("rust_deny", run_deny_step),
        ("rust_machete", run_machete_step),
        ("rust_deslop_please", run_deslop_please_step),
        ("rust_deslopfy", run_deslopfy_step),
    ];
    for (name, func) in planned {
        let qualified = qualify_step_name(name, sub);
        if should_skip_step(ctx.skip_steps, name, &qualified) {
            continue;
        }
        let mut res = func(target_root, ctx.config);
        res.name = qualified;
        let failed = res.status == Status::Fail;
        steps.push(res);
        if failed {
            return true;
        }
    }

    let kani_name = qualify_step_name("rust_kani", sub);
    if ctx.phase == Phase::PrePr
        && !should_skip_step(ctx.skip_steps, "rust_kani", &kani_name)
        && repo_has_kani_proofs(target_root)
    {
        let mut res = run_kani_step(target_root);
        res.name = kani_name;
        let failed = res.status == Status::Fail;
        steps.push(res);
        if failed {
            return true;
        }
    }

    let semver_name = qualify_step_name("rust_semver_checks", sub);
    if ctx.phase == Phase::PrePr
        && !should_skip_step(ctx.skip_steps, "rust_semver_checks", &semver_name)
        && repo_has_semver_target(target_root)
    {
        let mut res = run_semver_checks_step(target_root);
        res.name = semver_name;
        let failed = res.status == Status::Fail;
        steps.push(res);
        if failed {
            return true;
        }
    }

    extra_tools::run_extra_rust_steps(ctx, sub, target_root, steps)
}

fn run_semver_checks_step(root: &Path) -> StepResult {
    if probe_tool("cargo-semver-checks", "--version", root).is_none() {
        return missing_tool_step(
            "rust_semver_checks",
            "cargo install cargo-semver-checks --locked",
        );
    }
    run_bounded_step(
        "rust_semver_checks",
        "cargo",
        &["semver-checks", "check-release"],
        root,
        "Public library API passed semver compatibility checks",
        "cargo-semver-checks detected a semver-breaking public API change.",
    )
}

fn run_kani_step(root: &Path) -> StepResult {
    if probe_tool("cargo-kani", "--version", root).is_none() {
        return StepResult {
            name: "rust_kani".to_string(),
            layer: Layer::RuntimeD2,
            status: Status::Degraded,
            duration_ms: 0,
            summary: "Kani proof harnesses detected, but `cargo-kani` is not installed."
                .to_string(),
            details: vec![
                "Install: cargo install --locked kani-verifier && cargo kani setup".to_string(),
            ],
            test_counts: None,
        };
    }
    let mut res = run_bounded_step(
        "rust_kani",
        "cargo",
        &["kani", "--workspace"],
        root,
        "Kani bounded model-checking proofs verified cleanly",
        "Kani reported failing formal proof harnesses.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

fn run_fmt_step(root: &Path, _cfg: &RepoConfig) -> StepResult {
    run_bounded_step(
        "rust_fmt",
        "cargo",
        &["fmt", "--all", "--", "--check"],
        root,
        "All Rust files are properly formatted",
        "Formatting issues detected — run `cargo fmt --all` to fix them.",
    )
}

/// Detects whether `mbx` (`mr-boxington`) can accelerate Rust build-gate steps
/// without conflicting with an explicit `RUSTC_WRAPPER` or `UNSLOPPY_DISABLE_MBX`.
fn cargo_driver(root: &Path) -> &'static str {
    if unsloppy_schema::config::env_flag("DISABLE_MBX") {
        return "cargo";
    }
    if std::env::var_os("RUSTC_WRAPPER").is_some_and(|v| !v.is_empty()) {
        return "cargo";
    }
    if probe_tool("mbx", "--version", root).is_some() {
        "mbx"
    } else {
        "cargo"
    }
}

fn run_clippy_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    run_clippy_step_checked(root, cfg).0
}

fn run_clippy_step_checked(root: &Path, cfg: &RepoConfig) -> (StepResult, bool) {
    let driver = cargo_driver(root);
    let mut owned = vec![
        "clippy".to_string(),
        "--workspace".to_string(),
        "--all-targets".to_string(),
    ];
    owned.extend(feature_args(cfg));
    owned.extend(["--".to_string(), "-D".to_string(), "warnings".to_string()]);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    let ok_msg = if driver == "mbx" {
        "Clippy passed with zero warnings (via mbx cache)"
    } else {
        "Clippy passed with zero warnings"
    };
    let timeout_ms = gate_step_timeout_ms();
    let outcome = run_command_bounded(driver, &refs, root, timeout_ms);
    let compile_failed = outcome.as_ref().is_ok_and(|out| {
        !out.timed_out
            && out.exit_code != Some(0)
            && is_rust_compile_failure(&out.stdout, &out.stderr)
    });
    let fail_summary = if compile_failed {
        let count = outcome
            .as_ref()
            .map_or(0, |out| count_rust_compile_errors(&out.stdout, &out.stderr));
        if count > 0 {
            format!(
                "Workspace failed to compile ({count} compiler error(s)) — fix compilation errors before tests and docs can run."
            )
        } else {
            "Workspace failed to compile — fix compilation errors before tests and docs can run."
                .to_string()
        }
    } else {
        "Clippy reported warnings or errors — fix them before proceeding.".to_string()
    };
    let step = step_from_command_output(
        "rust_clippy",
        driver,
        timeout_ms,
        outcome,
        ok_msg,
        &fail_summary,
    );
    (step, compile_failed)
}

fn run_test_step_checked(root: &Path, cfg: &RepoConfig) -> (StepResult, bool) {
    let step = run_test_step(root, cfg);
    let compile_failed =
        step.status == Status::Fail && is_rust_compile_failure("", &step.details.join("\n"));
    (step, compile_failed)
}

fn run_test_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    let feat = feature_args(cfg);
    if probe_tool("cargo-nextest", "--version", root).is_some() {
        let mut nextest_args = vec![
            "nextest".to_string(),
            "run".to_string(),
            "--workspace".to_string(),
            "--no-tests=warn".to_string(),
        ];
        nextest_args.extend(feat.iter().cloned());
        let nextest_refs: Vec<&str> = nextest_args.iter().map(String::as_str).collect();
        let nextest = run_test_cmd_step(
            "rust_test",
            "cargo",
            &nextest_refs,
            root,
            "Workspace tests passed via cargo-nextest",
            "Tests failed via cargo-nextest.",
        );
        if nextest.status != Status::Pass {
            return nextest;
        }
        if is_binary_only_single_crate(root) {
            return nextest;
        }
        let mut doc_args = vec![
            "test".to_string(),
            "--workspace".to_string(),
            "--doc".to_string(),
        ];
        doc_args.extend(feat);
        let doc_refs: Vec<&str> = doc_args.iter().map(String::as_str).collect();
        let driver = cargo_driver(root);
        let ok_doc = if driver == "mbx" {
            "Workspace unit, integration, and doc tests passed cleanly (via mbx cache)"
        } else {
            "Workspace unit, integration, and doc tests passed cleanly"
        };
        let mut doc = run_test_cmd_step(
            "rust_test",
            driver,
            &doc_refs,
            root,
            ok_doc,
            "cargo-nextest passed, but doctests failed.",
        );
        if doc.status == Status::Fail
            && doc
                .details
                .iter()
                .any(|d| d.contains("no library targets found"))
        {
            let mut ok = nextest;
            ok.summary =
                "Workspace tests passed via cargo-nextest (no library targets for doctests)"
                    .to_string();
            return ok;
        }
        doc.duration_ms = doc.duration_ms.saturating_add(nextest.duration_ms);
        doc.test_counts = combine_test_counts(nextest.test_counts, doc.test_counts);
        return doc;
    }

    let driver = cargo_driver(root);
    let ok_test = if driver == "mbx" {
        "All workspace unit, integration, and doc tests passed (via mbx cache)"
    } else {
        "All workspace unit, integration, and doc tests passed"
    };
    let mut test_args = vec!["test".to_string(), "--workspace".to_string()];
    test_args.extend(feat);
    let test_refs: Vec<&str> = test_args.iter().map(String::as_str).collect();
    run_test_cmd_step(
        "rust_test",
        driver,
        &test_refs,
        root,
        ok_test,
        "Cargo tests failed.",
    )
}

fn run_doc_step(root: &Path, cfg: &RepoConfig) -> StepResult {
    let driver = cargo_driver(root);
    let ok_doc = if driver == "mbx" {
        "Rustdoc built cleanly with zero broken links or doc warnings (via mbx cache)"
    } else {
        "Rustdoc built cleanly with zero broken links or doc warnings"
    };
    let mut doc_args = vec![
        "doc".to_string(),
        "--workspace".to_string(),
        "--no-deps".to_string(),
    ];
    doc_args.extend(feature_args(cfg));
    let refs: Vec<&str> = doc_args.iter().map(String::as_str).collect();
    run_bounded_step_env(
        "rust_doc",
        driver,
        &refs,
        &[("RUSTDOCFLAGS", "-D warnings")],
        root,
        ok_doc,
        "Rustdoc reported broken intra-doc links or warnings (`RUSTDOCFLAGS=-D warnings`).",
    )
}

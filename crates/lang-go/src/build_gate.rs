//! Post-build D1 Go verification steps (`gofmt`, `go vet`, `mygo vet`, `go test -race`, `golangci-lint`, `deadcode`, `go-arch-lint`, `govulncheck`, `deslop-please`).

use std::fs;
use std::path::{Path, PathBuf};

use unsloppy_engine::companion_deslop_please::run_deslop_please_gate_step;
use unsloppy_engine::pack::{FailFastMode, GateContext, missing_tool_step};
use unsloppy_engine::step_exec::{
    GATE_STEP_TIMEOUT_MS, join_optional_step_handle, join_step_handles, push_step_checking_failure,
    qualify_step_name, resolve_sub_targets, run_bounded_step, should_skip_step,
};
use unsloppy_scan::workspace_roots::WorkspaceRoots;
use unsloppy_schema::types::{Layer, Phase, Status, StepResult};
use unsloppy_sys::{probe_tool, run_command_bounded};

/// Discovers Go module roots (`go.mod`) at `root` and nested subdirectories up to 3 levels deep.
#[must_use]
pub fn discover_go_module_roots(root: &Path) -> Vec<PathBuf> {
    WorkspaceRoots::discover_on_disk(root)
        .go_roots()
        .iter()
        .map(|sub| {
            if sub.is_empty() {
                root.to_path_buf()
            } else {
                root.join(sub)
            }
        })
        .collect()
}

/// Runs Go D1 checks across root and discovered monorepo Go modules honoring `--skip` and `--fail-fast`.
#[must_use]
pub fn run_go_build_steps(ctx: &GateContext<'_>) -> Vec<StepResult> {
    type GoStepFn = fn(&Path) -> StepResult;
    let discovered = WorkspaceRoots::discover_on_disk(ctx.root);
    let targets = resolve_sub_targets(ctx.root, discovered.go_roots());

    let planned: &[(&str, GoStepFn)] = &[
        ("go_fmt", run_gofmt_step),
        ("go_vet", run_govet_step),
        ("go_mygo_vet", run_mygovet_step),
        ("go_mobile_tags", run_gomobile_tags_step),
        ("go_test_race", run_gotest_race_step),
        ("go_golangci_lint", run_golangci_step),
        ("go_deadcode", run_deadcode_step),
        ("go_arch_lint", run_goarchlint_step),
        ("go_govulncheck", run_govulncheck_step),
    ];

    let mut steps = Vec::new();
    for (sub, mod_root) in &targets {
        let has_mygo = mod_root.join("go.mod").is_file()
            && fs::read_to_string(mod_root.join("go.mod"))
                .is_ok_and(|raw| raw.contains("github.com/egoist/mygo/cmd/mygo"));
        let has_mobile_tags = mod_has_mobile_build_tags(mod_root);
        let mut active_fns: Vec<(&'static str, String, GoStepFn)> = Vec::new();
        for &(name, func) in planned {
            if (name == "go_mygo_vet" && !has_mygo)
                || (name == "go_mobile_tags" && !has_mobile_tags)
            {
                continue;
            }
            let qualified = qualify_step_name(name, sub);
            if !should_skip_step(ctx.skip_steps, name, &qualified) {
                active_fns.push((name, qualified, func));
            }
        }
        let dp_name = qualify_step_name("go_deslop_please", sub);
        let run_dp = !should_skip_step(ctx.skip_steps, "go_deslop_please", &dp_name);
        let mut pre_pr_fns: Vec<(String, GoStepFn)> = Vec::new();
        if ctx.phase == Phase::PrePr {
            for (name, func) in [
                ("go_nilaway", run_nilaway_step as GoStepFn),
                ("go_capslock", run_capslock_step as GoStepFn),
            ] {
                let qualified = qualify_step_name(name, sub);
                if !should_skip_step(ctx.skip_steps, name, &qualified) {
                    pre_pr_fns.push((qualified, func));
                }
            }
        }

        if ctx.fail_fast == FailFastMode::RunAll {
            std::thread::scope(|scope| {
                let main_handles: Vec<_> = active_fns
                    .into_iter()
                    .map(|(_, qualified, func)| {
                        scope.spawn(move || {
                            let mut res = func(mod_root);
                            res.name = qualified;
                            res
                        })
                    })
                    .collect();
                let dp_handle = run_dp.then(|| {
                    scope.spawn(|| {
                        let mut res = run_deslop_please_gate_step(
                            "go_deslop_please",
                            "go",
                            mod_root,
                            ctx.config,
                        );
                        res.name = dp_name;
                        res
                    })
                });
                let pre_pr_handles: Vec<_> = pre_pr_fns
                    .into_iter()
                    .map(|(qualified, func)| {
                        scope.spawn(move || {
                            let mut res = func(mod_root);
                            res.name = qualified;
                            res
                        })
                    })
                    .collect();
                join_step_handles(main_handles, &mut steps);
                join_optional_step_handle(dp_handle, &mut steps);
                join_step_handles(pre_pr_handles, &mut steps);
            });
            continue;
        }

        for (_, qualified, func) in active_fns {
            let mut res = func(mod_root);
            res.name = qualified;
            if push_step_checking_failure(&mut steps, res) {
                return steps;
            }
        }
        if run_dp {
            let mut res =
                run_deslop_please_gate_step("go_deslop_please", "go", mod_root, ctx.config);
            res.name = dp_name;
            if push_step_checking_failure(&mut steps, res) {
                return steps;
            }
        }
        for (qualified, func) in pre_pr_fns {
            let mut res = func(mod_root);
            res.name = qualified;
            if push_step_checking_failure(&mut steps, res) {
                return steps;
            }
        }
    }
    steps
}

fn run_gofmt_step(root: &Path) -> StepResult {
    if probe_tool("gofmt", "-h", root).is_none() && probe_tool("go", "version", root).is_none() {
        return missing_tool_step("go_fmt", "https://go.dev/dl/");
    }
    match run_command_bounded("gofmt", &["-l", "."], root, GATE_STEP_TIMEOUT_MS) {
        Ok(out) if out.exit_code == Some(0) && out.stdout.trim().is_empty() => StepResult {
            name: "go_fmt".to_string(),
            layer: Layer::BuildD1,
            status: Status::Pass,
            duration_ms: out.duration_ms,
            summary: "All Go files are properly formatted (`gofmt -l .`)".to_string(),
            details: Vec::new(),
            test_counts: None,
        },
        Ok(out) => StepResult {
            name: "go_fmt".to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: out.duration_ms,
            summary: "Unformatted Go files detected — run `gofmt -w .` to fix them.".to_string(),
            details: out
                .stdout
                .lines()
                .take(20)
                .map(ToString::to_string)
                .collect(),
            test_counts: None,
        },
        Err(err) => StepResult {
            name: "go_fmt".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: err,
            details: Vec::new(),
            test_counts: None,
        },
    }
}

fn run_govet_step(root: &Path) -> StepResult {
    if probe_tool("go", "version", root).is_none() {
        return missing_tool_step("go_vet", "https://go.dev/dl/");
    }
    run_bounded_step(
        "go_vet",
        "go",
        &["vet", "./..."],
        root,
        "`go vet ./...` passed cleanly",
        "`go vet ./...` found suspicious Go constructs.",
    )
}

fn run_mygovet_step(root: &Path) -> StepResult {
    if probe_tool("go", "version", root).is_none() {
        return missing_tool_step("go_mygo_vet", "https://go.dev/dl/");
    }
    run_bounded_step(
        "go_mygo_vet",
        "go",
        &["tool", "mygo", "vet", "."],
        root,
        "`go tool mygo vet .` passed cleanly",
        "`go tool mygo vet .` detected MyGo UI anti-patterns.",
    )
}

pub(crate) fn probe_go_flag_tool(program: &str, arg: &str, root: &Path) -> Option<String> {
    if let Some(ver) = probe_tool(program, arg, root) {
        return Some(ver);
    }
    let out = run_command_bounded(program, &[arg], root, 3_000).ok()?;
    if out.timed_out || !matches!(out.exit_code, Some(0 | 2)) {
        return None;
    }
    let line = out.trimmed_output_lines().find(|l| !l.is_empty())?;
    let lower = line.to_ascii_lowercase();
    if lower.contains("usage") || lower.contains(program) || line.starts_with('-') {
        Some(line.to_string())
    } else {
        None
    }
}

fn run_deadcode_step(root: &Path) -> StepResult {
    if probe_go_flag_tool("deadcode", "-h", root).is_none() {
        return missing_tool_step(
            "go_deadcode",
            "go install golang.org/x/tools/cmd/deadcode@latest",
        );
    }
    match run_command_bounded("deadcode", &["-test", "./..."], root, GATE_STEP_TIMEOUT_MS) {
        Ok(out) if out.exit_code == Some(0) && out.stdout.trim().is_empty() => StepResult {
            name: "go_deadcode".to_string(),
            layer: Layer::BuildD1,
            status: Status::Pass,
            duration_ms: out.duration_ms,
            summary: "`deadcode -test ./...` found zero unreachable Go functions".to_string(),
            details: Vec::new(),
            test_counts: None,
        },
        Ok(out) => StepResult {
            name: "go_deadcode".to_string(),
            layer: Layer::BuildD1,
            status: Status::Fail,
            duration_ms: out.duration_ms,
            summary: "`deadcode -test ./...` detected unreachable Go functions — delete dead code or wire it cleanly.".to_string(),
            details: out
                .stdout
                .lines()
                .chain(out.stderr.lines())
                .filter(|l| !l.trim().is_empty())
                .take(20)
                .map(ToString::to_string)
                .collect(),
            test_counts: None,
        },
        Err(err) => StepResult {
            name: "go_deadcode".to_string(),
            layer: Layer::BuildD1,
            status: Status::Degraded,
            duration_ms: 0,
            summary: err,
            details: Vec::new(),
            test_counts: None,
        },
    }
}

fn run_gotest_race_step(root: &Path) -> StepResult {
    if probe_tool("go", "version", root).is_none() {
        return missing_tool_step("go_test_race", "https://go.dev/dl/");
    }
    run_bounded_step(
        "go_test_race",
        "go",
        &["test", "-race", "-shuffle=on", "-count=1", "./..."],
        root,
        "`go test -race -shuffle=on -count=1 ./...` passed with zero data races",
        "`go test -race -shuffle=on -count=1 ./...` failed or detected a race condition.",
    )
}

fn run_gomobile_tags_step(root: &Path) -> StepResult {
    if probe_tool("go", "version", root).is_none() {
        return missing_tool_step("go_mobile_tags", "https://go.dev/dl/");
    }
    run_bounded_step(
        "go_mobile_tags",
        "go",
        &["test", "-tags", "ios", "-run", "^$", "./..."],
        root,
        "`go test -tags ios -run ^$ ./...` compiled all mobile-tagged Go packages cleanly",
        "`go test -tags ios -run ^$ ./...` failed — check `//go:build ios || android` stub parity.",
    )
}

fn mod_has_mobile_build_tags(dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if path.is_dir() {
            if matches!(name_str.as_ref(), "build" | "vendor" | ".git") {
                continue;
            }
            if mod_has_mobile_build_tags(&path) {
                return true;
            }
            continue;
        }
        if name_str.ends_with(".go")
            && fs::read_to_string(&path).is_ok_and(|raw| {
                raw.lines().take(20).any(|l| {
                    l.starts_with("//go:build") && (l.contains("ios") || l.contains("android"))
                })
            })
        {
            return true;
        }
    }
    false
}

fn run_golangci_step(root: &Path) -> StepResult {
    if probe_tool("golangci-lint", "--version", root).is_none() {
        return missing_tool_step(
            "go_golangci_lint",
            "brew install golangci-lint or go install github.com/golangci/golangci-lint/v2/cmd/golangci-lint@latest",
        );
    }
    run_bounded_step(
        "go_golangci_lint",
        "golangci-lint",
        &["run"],
        root,
        "`golangci-lint run` passed cleanly",
        "`golangci-lint run` reported lint violations.",
    )
}

fn run_goarchlint_step(root: &Path) -> StepResult {
    if !root.join(".go-arch-lint.yml").is_file() {
        return missing_tool_step(
            "go_arch_lint",
            "deslop init --apply (creates .go-arch-lint.yml)",
        );
    }
    if probe_tool("go-arch-lint", "version", root).is_none() {
        return missing_tool_step(
            "go_arch_lint",
            "go install github.com/fe3dback/go-arch-lint/v3@latest",
        );
    }
    run_bounded_step(
        "go_arch_lint",
        "go-arch-lint",
        &["check"],
        root,
        "`go-arch-lint check` passed deep architecture verification",
        "`go-arch-lint check` reported component boundary or DI gate violations.",
    )
}

fn run_govulncheck_step(root: &Path) -> StepResult {
    if probe_tool("govulncheck", "-version", root).is_none() {
        return missing_tool_step(
            "go_govulncheck",
            "go install golang.org/x/vuln/cmd/govulncheck@latest",
        );
    }
    run_bounded_step(
        "go_govulncheck",
        "govulncheck",
        &["./..."],
        root,
        "`govulncheck ./...` found no reachable Go vulnerabilities",
        "`govulncheck ./...` detected reachable vulnerable dependencies.",
    )
}

fn run_nilaway_step(root: &Path) -> StepResult {
    if probe_go_flag_tool("nilaway", "-help", root).is_none() {
        return missing_tool_step(
            "go_nilaway",
            "go install go.uber.org/nilaway/cmd/nilaway@latest",
        );
    }
    let mut res = run_bounded_step(
        "go_nilaway",
        "nilaway",
        &["./..."],
        root,
        "`nilaway ./...` proved zero nil-pointer dereference paths",
        "`nilaway ./...` detected potential nil-pointer panic paths.",
    );
    res.layer = Layer::RuntimeD2;
    res
}

fn run_capslock_step(root: &Path) -> StepResult {
    if probe_go_flag_tool("capslock", "-h", root).is_none() {
        return missing_tool_step(
            "go_capslock",
            "go install github.com/google/capslock/cmd/capslock@latest",
        );
    }
    run_bounded_step(
        "go_capslock",
        "capslock",
        &["-packages=./..."],
        root,
        "`capslock -packages=./...` capability audit completed",
        "`capslock` capability analysis failed.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn probe_go_flag_tool_accepts_exit_code_2_usage() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().expect("tempdir");
        let bin = tmp.path().join("fake-go-tool");
        std::fs::write(
            &bin,
            "#!/bin/sh\necho 'Usage of fake-go-tool: [flags] ./...' >&2\nexit 2\n",
        )
        .expect("write fake script");
        let mut perms = std::fs::metadata(&bin).expect("metadata").permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&bin, perms).expect("chmod");

        let obs = probe_go_flag_tool(&bin.to_string_lossy(), "-h", tmp.path());
        assert!(obs.is_some_and(|s| s.contains("Usage of fake-go-tool")));
    }
}

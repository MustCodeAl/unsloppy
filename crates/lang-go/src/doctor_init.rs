//! Go toolchain diagnostics (`deslop doctor`) and starter configs (`deslop init`).

use std::path::Path;

use unsloppy_engine::companion_deslop_please::probe_deslop_please;
use unsloppy_engine::pack::{
    DoctorCheck, InitAction, InitExecutable, ProbeLevel, broken_doctor_check,
};
use unsloppy_sys::{ToolProbe, probe_tool, probe_tool_status};

/// Probes installed Go toolchain binaries concurrently.
#[must_use]
pub fn probe_go_environment(root: &Path) -> Vec<DoctorCheck> {
    let mut checks = Vec::new();
    std::thread::scope(|scope| {
        let h_go = scope.spawn(|| match probe_tool("go", "version", root) {
            Some(v) => DoctorCheck {
                name: "go".to_string(),
                level: ProbeLevel::Healthy,
                observation: v,
                action: String::new(),
            },
            None => DoctorCheck {
                name: "go".to_string(),
                level: ProbeLevel::Blocking,
                observation: "missing from PATH".to_string(),
                action: "Install Go from https://go.dev/dl/.".to_string(),
            },
        });
        let h_lint = scope.spawn(|| {
            probe_opt(
                "golangci-lint",
                "--version",
                root,
                "go install github.com/golangci/golangci-lint/v2/cmd/golangci-lint@latest",
            )
        });
        let h_arch = scope.spawn(|| {
            probe_opt(
                "go-arch-lint",
                "version",
                root,
                "go install github.com/fe3dback/go-arch-lint/v3@latest",
            )
        });
        let h_vuln = scope.spawn(|| {
            probe_opt(
                "govulncheck",
                "-version",
                root,
                "go install golang.org/x/vuln/cmd/govulncheck@latest",
            )
        });
        let h_deadcode = scope.spawn(|| {
            probe_opt(
                "deadcode",
                "-h",
                root,
                "go install golang.org/x/tools/cmd/deadcode@latest",
            )
        });
        let h_staticcheck = scope.spawn(|| {
            probe_opt(
                "staticcheck",
                "-version",
                root,
                "go install honnef.co/go/tools/cmd/staticcheck@latest",
            )
        });
        let h_deslop_please = scope.spawn(|| probe_deslop_please(root));

        for h in [
            h_go,
            h_lint,
            h_arch,
            h_vuln,
            h_deadcode,
            h_staticcheck,
            h_deslop_please,
        ] {
            if let Ok(c) = h.join() {
                checks.push(c);
            }
        }
    });
    checks
}

/// Proposes starter `.golangci.yml` and `.go-arch-lint.yml` configs for Go repositories.
#[must_use]
pub fn plan_go_init(root: &Path) -> Vec<InitAction> {
    let items = [
        (
            ".golangci.yml",
            "Configures strict Go static linters (errcheck, govet, bodyclose, errorlint, gocritic, noctx, staticcheck, unparam).",
            "version: \"2\"\nlinters:\n  default: standard\n  enable:\n    - bidichk\n    - bodyclose\n    - copyloopvar\n    - durationcheck\n    - errcheck\n    - errorlint\n    - fatcontext\n    - gocritic\n    - govet\n    - ineffassign\n    - misspell\n    - nilerr\n    - noctx\n    - staticcheck\n    - unconvert\n    - unparam\n    - unused\n",
        ),
        (
            ".go-arch-lint.yml",
            "Enforces clean component dependency boundaries across Go packages.",
            "version: 3\nworkdir: internal\ncomponents:\n  handler:\n    in: handler/**\n  service:\n    in: service/**\n  model:\n    in: model/**\ndeps:\n  handler:\n    mayDependOn:\n      - service\n      - model\n  service:\n    mayDependOn:\n      - model\n",
        ),
    ];

    items
        .into_iter()
        .map(|(rel_path, purpose, content)| InitAction {
            rel_path: rel_path.to_string(),
            purpose: purpose.to_string(),
            disposition: if root.join(rel_path).is_file() {
                "keep".to_string()
            } else {
                "create".to_string()
            },
            content: content.to_string(),
            executable: InitExecutable::Regular,
        })
        .collect()
}

fn probe_opt(cmd: &str, arg: &str, root: &Path, install: &str) -> DoctorCheck {
    let probed = if matches!(arg, "-h" | "-help") {
        match crate::build_gate::probe_go_flag_tool(cmd, arg, root) {
            Some(v) => ToolProbe::Available(v),
            None => probe_tool_status(cmd, arg, root),
        }
    } else {
        probe_tool_status(cmd, arg, root)
    };
    match probed {
        ToolProbe::Available(v) => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Healthy,
            observation: v,
            action: String::new(),
        },
        ToolProbe::Broken {
            path,
            exit_code,
            reason,
        } => broken_doctor_check(cmd, &path, exit_code, &reason, install),
        ToolProbe::Missing => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: format!("Install optional Go check `{cmd}` via `{install}`."),
        },
    }
}

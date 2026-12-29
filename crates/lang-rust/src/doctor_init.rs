//! Environment diagnostics (`unsloppy doctor`) and dry-run-first starter setup (`unsloppy init`) for Rust.

use std::path::Path;

use unsloppy_engine::companion_deslop_please::{parse_semver_triple, probe_deslop_please};
use unsloppy_engine::pack::{DoctorCheck, InitAction, InitExecutable, ProbeLevel};
use unsloppy_sys::{binary_exists_on_path, probe_system_tool, run_command_bounded};

use crate::doctor_cache::{
    check_mbx_integration_from_probe, check_rustc_wrapper_conflict,
    check_worktree_and_build_cache_from_inputs, probe_mbx_once, probe_worktree_cache_inputs,
};

/// Probes Rust toolchain binaries, `deslopfy`, `mbx`, and `RUSTC_WRAPPER` conflicts.
#[must_use]
pub fn probe_rust_environment(root: &Path) -> Vec<DoctorCheck> {
    let mut checks = Vec::new();

    std::thread::scope(|scope| {
        let h_rustc = scope.spawn(|| {
            probe_required(
                "rustc",
                "--version",
                root,
                "Install Rust via https://rustup.rs",
            )
        });
        let h_cargo = scope
            .spawn(|| probe_required("cargo", "--version", root, "Install Cargo alongside rustup"));
        let h_fmt = scope
            .spawn(|| probe_optional("rustfmt", "--version", root, "rustup component add rustfmt"));
        let h_clippy = scope.spawn(|| {
            probe_optional(
                "cargo-clippy",
                "--version",
                root,
                "rustup component add clippy",
            )
        });
        let h_deny = scope.spawn(|| {
            probe_optional(
                "cargo-deny",
                "--version",
                root,
                "cargo install cargo-deny --locked",
            )
        });
        let h_audit = scope.spawn(|| {
            probe_optional(
                "cargo-audit",
                "--version",
                root,
                "cargo install cargo-audit --locked",
            )
        });
        let h_outdated = scope.spawn(|| {
            probe_optional(
                "cargo-outdated",
                "--version",
                root,
                "cargo install cargo-outdated --locked",
            )
        });
        let h_geiger = scope.spawn(|| {
            probe_optional(
                "cargo-geiger",
                "--version",
                root,
                "cargo install cargo-geiger --locked",
            )
        });
        let h_llvm_cov = scope.spawn(|| {
            probe_optional(
                "cargo-llvm-cov",
                "--version",
                root,
                "cargo install cargo-llvm-cov --locked && rustup component add llvm-tools-preview",
            )
        });
        let h_careful = scope.spawn(|| probe_careful(root));
        let h_mutants = scope.spawn(|| {
            probe_optional(
                "cargo-mutants",
                "--version",
                root,
                "cargo install cargo-mutants --locked",
            )
        });
        let h_anneal = scope.spawn(|| {
            probe_optional(
                "cargo-anneal",
                "--version",
                root,
                "cargo install --locked cargo-anneal && cargo anneal setup",
            )
        });
        let h_hakari = scope.spawn(|| {
            probe_optional(
                "cargo-hakari",
                "--version",
                root,
                "cargo install cargo-hakari --locked",
            )
        });
        let h_vet = scope.spawn(|| {
            probe_optional(
                "cargo-vet",
                "--version",
                root,
                "cargo install cargo-vet --locked",
            )
        });
        let h_machete = scope.spawn(|| {
            if let Some(ver) = probe_system_tool("cargo-shear", "--version", root) {
                DoctorCheck {
                    name: "cargo-shear".to_string(),
                    level: ProbeLevel::Healthy,
                    observation: ver,
                    action: String::new(),
                }
            } else {
                probe_optional(
                    "cargo-machete",
                    "--version",
                    root,
                    "cargo install cargo-shear --locked (or cargo-machete)",
                )
            }
        });
        let h_nextest = scope.spawn(|| {
            probe_optional(
                "cargo-nextest",
                "--version",
                root,
                "cargo install cargo-nextest --locked",
            )
        });
        let h_deslop_please = scope.spawn(|| probe_deslop_please(root));
        let h_deslopfy = scope.spawn(|| probe_deslopfy(root));
        let h_ra = scope.spawn(|| {
            probe_optional(
                "rust-analyzer",
                "--version",
                root,
                "rustup component add rust-analyzer",
            )
        });
        let h_mbx_probe = scope.spawn(|| probe_mbx_once(root));
        let h_worktree_inputs = scope.spawn(|| probe_worktree_cache_inputs(root));
        let h_lints = scope.spawn(|| probe_workspace_lints(root));

        for handle in [
            h_rustc,
            h_cargo,
            h_fmt,
            h_clippy,
            h_deny,
            h_audit,
            h_outdated,
            h_geiger,
            h_llvm_cov,
            h_careful,
            h_mutants,
            h_anneal,
            h_hakari,
            h_vet,
            h_machete,
            h_nextest,
            h_deslop_please,
            h_deslopfy,
            h_ra,
        ] {
            if let Ok(item) = handle.join() {
                checks.push(item);
            }
        }
        if let Ok(mbx_probe) = h_mbx_probe.join() {
            checks.push(check_mbx_integration_from_probe(&mbx_probe));
            checks.push(check_rustc_wrapper_conflict(root, Some(mbx_probe.state)));
            if let Ok(wt_inputs) = h_worktree_inputs.join() {
                checks.push(check_worktree_and_build_cache_from_inputs(
                    wt_inputs,
                    mbx_probe.version.as_deref(),
                ));
            }
        }
        if let Ok(item) = h_lints.join() {
            checks.push(item);
        }
    });

    if crate::build_gate::repo_has_kani_proofs(root) {
        checks.push(probe_optional(
            "cargo-kani",
            "--version",
            root,
            "cargo install --locked kani-verifier && cargo kani setup",
        ));
    }

    if crate::build_gate::repo_has_semver_target(root) {
        checks.push(probe_optional(
            "cargo-semver-checks",
            "--version",
            root,
            "cargo install cargo-semver-checks --locked",
        ));
    }

    checks
}

/// Proposes starter config files and git hooks for a Rust repository.
#[must_use]
pub fn plan_rust_init(root: &Path) -> Vec<InitAction> {
    let candidates = [
        (
            "clippy.toml",
            "Strict clippy.toml: flags raw boolean parameters while permitting unwrap/expect/panic/dbg/print inside unit tests.",
            "max-fn-params-bools = 0\nallow-unwrap-in-tests = true\nallow-expect-in-tests = true\nallow-panic-in-tests = true\nallow-dbg-in-tests = true\nallow-print-in-tests = true\n",
            InitExecutable::Regular,
        ),
        (
            "deny.toml",
            "Restricts dependencies to permissive licenses and flags multiple versions or unknown registries.",
            "[graph]\nall-features = true\n\n[advisories]\nversion = 2\nyanked = \"warn\"\n\n[licenses]\nversion = 2\nallow = [\"MIT\", \"Apache-2.0\", \"BSD-2-Clause\", \"BSD-3-Clause\", \"ISC\", \"Unicode-3.0\", \"Zlib\"]\n\n[bans]\nmultiple-versions = \"warn\"\nwildcards = \"deny\"\nallow-wildcard-paths = true\n",
            InitExecutable::Regular,
        ),
        (
            "unsloppy.toml",
            "Configures unsloppy languages, max production file lines, and module layer order.",
            "languages = [\"rust\"]\nmax_prod_file_lines = 500\nlayer_order = [\"core\", \"pack\", \"ai\", \"cli\", \"mcp\"]\nexclude_dirs = []\ndisabled_rules = []\n",
            InitExecutable::Regular,
        ),
        (
            ".unsloppy/rust-lints.toml",
            "BeautifulRust drop-in [workspace.lints] starter snippet (paste into Cargo.toml) delegating 16 static rules to rustc/Clippy with Bevy 0.20 guidance.",
            STARTER_RUST_LINTS_TOML,
            InitExecutable::Regular,
        ),
        (
            "clippy.toml",
            "BeautifulRust Clippy config enforcing zero bool params (max-fn-params-bools = 0) while allowing unwrap/print inside tests.",
            STARTER_CLIPPY_TOML,
            InitExecutable::Regular,
        ),
        (
            ".unsloppy/hooks/post-edit.sh",
            "Sub-second D0 check hook runnable by agents after editing Rust files.",
            "#!/bin/sh\nset -eu\nunsloppy check --changed --strict\n",
            InitExecutable::Script,
        ),
    ];

    candidates
        .into_iter()
        .map(|(rel_path, purpose, content, executable)| {
            let exists = root.join(rel_path).is_file();
            InitAction {
                rel_path: rel_path.to_string(),
                purpose: purpose.to_string(),
                disposition: if exists {
                    "keep".to_string()
                } else {
                    "create".to_string()
                },
                content: content.to_string(),
                executable,
            }
        })
        .collect()
}

fn probe_workspace_lints(root: &Path) -> DoctorCheck {
    let manifest_path = root.join("Cargo.toml");
    let Ok(text) = std::fs::read_to_string(&manifest_path) else {
        return DoctorCheck {
            name: "workspace-lints".to_string(),
            level: ProbeLevel::Healthy,
            observation: "no root Cargo.toml".to_string(),
            action: String::new(),
        };
    };
    let has_lints = text.contains("[lints.clippy]") || text.contains("[workspace.lints.clippy]");
    let has_clippy_toml = root.join("clippy.toml").is_file() || root.join(".clippy.toml").is_file();
    let uses_bevy = text.contains("bevy") && (text.contains("bevy =") || text.contains("bevy_ecs"));
    if has_lints && has_clippy_toml {
        let mut obs = "Cargo.toml defines [lints.clippy] + clippy.toml".to_string();
        if uses_bevy && !text.contains("needless_pass_by_value") {
            obs.push_str(" (Bevy detected: add the 4 Bevy 0.20 allows from rust-best-practices/references/bevy.md)");
        }
        DoctorCheck {
            name: "workspace-lints".to_string(),
            level: ProbeLevel::Healthy,
            observation: obs,
            action: String::new(),
        }
    } else if has_lints {
        DoctorCheck {
            name: "workspace-lints".to_string(),
            level: ProbeLevel::Healthy,
            observation: "Cargo.toml defines [lints.clippy] (add clippy.toml with max-fn-params-bools = 0 for full BeautifulRust enforcement)".to_string(),
            action: String::new(),
        }
    } else {
        DoctorCheck {
            name: "workspace-lints".to_string(),
            level: ProbeLevel::Degraded,
            observation: "Cargo.toml has no [lints.clippy] or [workspace.lints.clippy] table".to_string(),
            action:
                "Run `unsloppy init --apply`, copy `clippy.toml`, and paste `.unsloppy/rust-lints.toml` into Cargo.toml."
                    .to_string(),
        }
    }
}

fn probe_deslopfy(root: &Path) -> DoctorCheck {
    const MIN_DESLOPFY_VERSION: (u64, u64, u64) = (0, 5, 0);
    let ver = probe_system_tool("cargo-deslopfy", "--version", root).or_else(|| {
        run_command_bounded("cargo", &["deslopfy", "--version"], root, 3_000)
            .ok()
            .filter(|o| o.exit_code == Some(0))
            .map(|o| o.stdout.trim().to_string())
            .filter(|s| !s.is_empty())
    });
    if let Some(ver) = ver {
        if parse_semver_triple(&ver).is_some_and(|v| v < MIN_DESLOPFY_VERSION) {
            return DoctorCheck {
                name: "deslopfy".to_string(),
                level: ProbeLevel::Degraded,
                observation: format!("{ver} (requires >= 0.5.0)"),
                action: "Upgrade via `cargo install deslopfy --locked --force` (`--format json`, `--changed-since`, and `deslopfy-baseline.toml` require v0.5.0+)."
                    .to_string(),
            };
        }
        let mut notes = Vec::new();
        if root.join("deslopfy.toml").is_file() {
            notes.push("deslopfy.toml");
        }
        if root.join("deslopfy-baseline.toml").is_file() {
            notes.push("deslopfy-baseline.toml");
        }
        let observation = if notes.is_empty() {
            ver
        } else {
            format!("{ver}; {} active", notes.join(" + "))
        };
        return DoctorCheck {
            name: "deslopfy".to_string(),
            level: ProbeLevel::Healthy,
            observation,
            action: String::new(),
        };
    }
    let ok = run_command_bounded("cargo", &["deslopfy", "--help"], root, 3_000)
        .is_ok_and(|o| o.exit_code == Some(0));
    if ok {
        DoctorCheck {
            name: "deslopfy".to_string(),
            level: ProbeLevel::Healthy,
            observation: "available via `cargo deslopfy`".to_string(),
            action: String::new(),
        }
    } else {
        DoctorCheck {
            name: "deslopfy".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Install via `cargo install deslopfy --locked` (https://github.com/Miki000000/deslopfy) for deterministic AI-slop and bug-prone Rust linting.".to_string(),
        }
    }
}

fn probe_careful(root: &Path) -> DoctorCheck {
    // `cargo-careful` exits non-zero for `--version` and rejects direct invocation
    // outside `cargo careful <subcommand>`, so check PATH presence and nightly rust-src.
    if binary_exists_on_path("cargo-careful") {
        let has_nightly_src = run_command_bounded(
            "rustup",
            &["component", "list", "--installed", "--toolchain", "nightly"],
            root,
            3_000,
        )
        .is_ok_and(|o| o.exit_code == Some(0) && o.stdout.contains("rust-src"));
        let observation = if has_nightly_src {
            "installed (cargo careful; nightly rust-src ready)".to_string()
        } else {
            "installed (add nightly rust-src via `rustup component add rust-src --toolchain nightly`)".to_string()
        };
        DoctorCheck {
            name: "cargo-careful".to_string(),
            level: ProbeLevel::Healthy,
            observation,
            action: String::new(),
        }
    } else {
        DoctorCheck {
            name: "cargo-careful".to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: "Optional tool 'cargo-careful' is missing; install with `cargo install cargo-careful --locked && rustup component add rust-src --toolchain nightly` so full gates pass cleanly.".to_string(),
        }
    }
}

fn probe_required(cmd: &str, arg: &str, root: &Path, fix: &str) -> DoctorCheck {
    match probe_system_tool(cmd, arg, root) {
        Some(ver) => {
            let observation = if cmd == "rustc"
                && (root.join("rust-toolchain.toml").is_file()
                    || root.join("rust-toolchain").is_file())
            {
                format!("{ver} (system default; repo defines local rust-toolchain)")
            } else {
                ver
            };
            DoctorCheck {
                name: cmd.to_string(),
                level: ProbeLevel::Healthy,
                observation,
                action: String::new(),
            }
        }
        None => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Blocking,
            observation: "missing from PATH".to_string(),
            action: format!("Required tool '{cmd}' is missing. {fix}."),
        },
    }
}

fn probe_optional(cmd: &str, arg: &str, root: &Path, install: &str) -> DoctorCheck {
    match probe_system_tool(cmd, arg, root) {
        Some(ver) => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Healthy,
            observation: ver,
            action: String::new(),
        },
        None => DoctorCheck {
            name: cmd.to_string(),
            level: ProbeLevel::Degraded,
            observation: "not installed".to_string(),
            action: format!(
                "Optional tool '{cmd}' is missing; install with `{install}` so full gates pass cleanly."
            ),
        },
    }
}

const STARTER_CLIPPY_TOML: &str = "\
# BeautifulRust drop-in clippy.toml
max-fn-params-bools = 0
allow-unwrap-in-tests = true
allow-print-in-tests = true
";

const STARTER_RUST_LINTS_TOML: &str = "\
# unsloppy + BeautifulRust drop-in lints (target edition = \"2024\", rust-version >= 1.81)
# Paste [workspace.lints.*] (with `[lints] workspace = true` in members) or [lints.*] into Cargo.toml.
# Enforce strictly in CI/gates via: cargo clippy --all-targets --all-features -- -D warnings
[workspace.lints.rust]
unsafe_op_in_unsafe_fn = \"warn\"
missing_debug_implementations = \"warn\"
missing_docs = \"warn\"                    # [lib] drop in pure binaries
unreachable_pub = \"warn\"
rust_2018_idioms = { level = \"warn\", priority = -1 }

[workspace.lints.clippy]
all = { level = \"warn\", priority = -1 }
pedantic = { level = \"warn\", priority = -1 }

unwrap_used = \"warn\"
expect_used = \"warn\"                     # libraries: require #[expect(..., reason = \"...\")]
panic_in_result_fn = \"warn\"
missing_panics_doc = \"warn\"              # [lib]
missing_errors_doc = \"warn\"              # [lib]
missing_assert_message = \"warn\"
allow_attributes = \"warn\"
allow_attributes_without_reason = \"warn\"
undocumented_unsafe_blocks = \"warn\"
multiple_unsafe_ops_per_block = \"warn\"
await_holding_lock = \"warn\"
fn_params_excessive_bools = \"warn\"       # pairs with clippy.toml max-fn-params-bools = 0
struct_excessive_bools = \"warn\"
clone_on_ref_ptr = \"warn\"
redundant_clone = \"warn\"
rc_buffer = \"warn\"
exhaustive_enums = \"warn\"                # [lib]
string_add = \"warn\"
wildcard_imports = \"warn\"
dbg_macro = \"warn\"
todo = \"warn\"
print_stdout = \"warn\"                    # [lib]
print_stderr = \"warn\"                    # [lib]
map_err_ignore = \"warn\"
mem_forget = \"warn\"                       # ANSSI MEM-FORGET-LINT
as_conversions = \"warn\"                  # ANSSI LANG-ARITH
cast_possible_truncation = \"warn\"
cast_possible_wrap = \"warn\"
cast_sign_loss = \"warn\"
# Optional stricter ANSSI LANG-ARRINDEXING: indexing_slicing = \"warn\"
# Microsoft Rust Engineering Practices: add [profile.dev.package.\"*\"] opt-level = 2,
# use CARGO_ENCODED_RUSTFLAGS in CI (never RUSTFLAGS=-Dwarnings), honor SOURCE_DATE_EPOCH in build.rs.
module_name_repetitions = \"allow\"
must_use_candidate = \"allow\"
module_inception = \"allow\"
enum_glob_use = \"allow\"

# Bevy 0.20 crates: add these 4 allows (see rust-best-practices/references/bevy.md):
# [workspace.lints.rust]   -> elided_lifetimes_in_paths = \"allow\"
# [workspace.lints.clippy] -> needless_pass_by_value = \"allow\", type_complexity = \"allow\", too_many_arguments = \"allow\"
";

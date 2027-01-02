//! End-to-end CLI tests verifying help output, unknown-flag rejection, checks, waivers, and receipt diffs.

use std::fs;
use std::process::Command;

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_unsloppy")
}

fn temp_repo(label: &str) -> std::io::Result<tempfile::TempDir> {
    tempfile::Builder::new()
        .prefix(&format!("unsloppy-cli-{label}-"))
        .tempdir()
}

#[test]
fn cli_help_and_unknown_flag_rejection() {
    let help = Command::new(bin_path())
        .arg("--help")
        .output()
        .expect("run subprocess command");
    assert!(help.status.success());
    let stdout = String::from_utf8_lossy(&help.stdout);
    assert!(stdout.contains("unsloppy"));
    assert!(stdout.contains("check"));
    assert!(stdout.contains("gate"));

    for sub in [
        "doctor", "init", "check", "gate", "inspect", "deps", "dsm", "timings", "selftest",
    ] {
        let bad = Command::new(bin_path())
            .args([sub, "--definitely-invalid-flag"])
            .output()
            .expect("run subprocess command");
        assert_eq!(
            bad.status.code(),
            Some(1),
            "expected exit 1 on unknown flag for {sub}"
        );
        let err = String::from_utf8_lossy(&bad.stderr);
        assert!(
            err.contains("--help"),
            "expected helpful hint for {sub}, got: {err}"
        );
    }
}

#[test]
fn cli_check_catches_bad_rust_and_passes_clean_rust() {
    let temp_dir = temp_repo("check").expect("create temp repo");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[lints.clippy]\nunwrap_used = \"warn\"\n",
    )
    .expect("write test fixture file");
    fs::write(
        dir.join("src/main.rs"),
        "fn main() { let _x = Some(1).unwrap(); }\n",
    )
    .expect("write test fixture file");

    let bad = Command::new(bin_path())
        .args(["check", "--cwd", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(bad.status.code(), Some(2));
    let out = String::from_utf8_lossy(&bad.stdout);
    assert!(out.contains("RUST_PROD_UNWRAP"));
    assert!(out.contains("Legend:"));
    assert!(out.contains("ERROR"));
    assert!(out.contains("fix:"));
    assert!(!out.contains("possible-fp"));

    fs::write(
        dir.join("src/main.rs"),
        "fn main() { let _x = Some(1).unwrap_or(0); }\n",
    )
    .expect("write test fixture file");
    let good = Command::new(bin_path())
        .args(["check", "--strict", "--cwd", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(
        good.status.code(),
        Some(0),
        "stdout: {}",
        String::from_utf8_lossy(&good.stdout)
    );
}

#[test]
fn cli_waive_validation_and_inspect_diff_regression() {
    let temp_dir = temp_repo("waive-diff").expect("create temp repo");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n")
        .expect("write test fixture file");
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").expect("write test fixture file");

    let trivial_short = Command::new(bin_path())
        .args([
            "waive",
            "RUST_PROD_UNWRAP",
            "--reason",
            "fix",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(trivial_short.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&trivial_short.stderr).contains("too short"));

    let trivial_placeholder = Command::new(bin_path())
        .args([
            "waive",
            "RUST_PROD_UNWRAP",
            "--reason",
            "temporary workaround",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(trivial_placeholder.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&trivial_placeholder.stderr).contains("placeholder"));

    let base_out = Command::new(bin_path())
        .args([
            "gate",
            "--phase",
            "pre-commit",
            "--receipt",
            "base.json",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(base_out.status.code(), Some(0));

    let ok_waive = Command::new(bin_path())
        .args([
            "waive",
            "RUST_CLONE_DENSITY",
            "--reason",
            "Parser state cloning retained temporarily until borrow refactor completes",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(ok_waive.status.code(), Some(0));

    let head_out = Command::new(bin_path())
        .args([
            "gate",
            "--phase",
            "pre-commit",
            "--skip",
            "static_audit",
            "--receipt",
            "head.json",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(head_out.status.code(), Some(0));

    let diff_out = Command::new(bin_path())
        .args([
            "inspect",
            "--diff",
            "base.json",
            "head.json",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(diff_out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&diff_out.stdout).contains("REGRESSION DETECTED"));
}

#[test]
fn cli_supports_go_ts_and_wire_packs_end_to_end() {
    let temp_dir = temp_repo("polyglot").expect("create temp repo");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("pkg")).expect("create test directory");
    fs::create_dir_all(dir.join("web")).expect("create test directory");
    fs::write(dir.join("go.mod"), "module example.com/poly\n").expect("write test fixture file");
    fs::write(dir.join("package.json"), "{}\n").expect("write test fixture file");
    fs::write(
        dir.join("pkg/lib.go"),
        "package pkg\nfunc Bad() { _ = save() }\n",
    )
    .expect("write test fixture file");
    fs::write(
        dir.join("web/app.ts"),
        "export function x(v: any) { source.addEventListener(\"dead_topic\", () => {}); return v; }\n",
    )
    .expect("write test fixture file");

    let go_out = Command::new(bin_path())
        .args(["check", "--lang", "go", "--cwd", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(go_out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&go_out.stdout).contains("GO_IGNORED_ERROR"));

    let ts_out = Command::new(bin_path())
        .args(["check", "--lang", "ts", "--cwd", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(ts_out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&ts_out.stdout).contains("TS_EXPLICIT_ANY"));

    let wire_out = Command::new(bin_path())
        .args([
            "check",
            "--lang",
            "wire",
            "--strict",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(wire_out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&wire_out.stdout).contains("WIRE_ORPHAN_EVENT_TOPIC"));
}

#[test]
fn cli_ai_sync_check_and_review_copy_work_end_to_end() {
    let temp_dir = temp_repo("ai-sync").expect("create temp repo");
    let dir = temp_dir.path();

    let sync_out = Command::new(bin_path())
        .args(["ai", "sync", "--out", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(sync_out.status.code(), Some(0));

    let check_ok = Command::new(bin_path())
        .args(["ai", "sync", "--check", "--out", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(check_ok.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&check_ok.stdout).contains("OK:"));

    fs::write(dir.join("plugin.json"), "{}").expect("write test fixture file");
    let check_drift = Command::new(bin_path())
        .args(["ai", "sync", "--check", "--out", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(check_drift.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&check_drift.stdout).contains("DRIFT DETECTED"));

    let packet = Command::new(bin_path())
        .args(["ai", "review-copy"])
        .output()
        .expect("run subprocess command");
    assert_eq!(packet.status.code(), Some(0));
    let pkt = String::from_utf8_lossy(&packet.stdout);
    assert!(pkt.contains("RUST_PROD_UNWRAP"));
    assert!(pkt.contains("GO_IGNORED_ERROR"));
    assert!(pkt.contains("TS_EXPLICIT_ANY"));
    assert!(pkt.contains("WIRE_EXHAUSTIVE_DESTRUCTURE"));
}

#[test]
fn cli_validation_and_deps_tls_regression_guards() {
    let bad_phase = Command::new(bin_path())
        .args(["gate", "--phase", "init"])
        .output()
        .expect("run subprocess command");
    assert_eq!(bad_phase.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_phase.stderr).contains("pre-commit"));

    let bad_inspect = Command::new(bin_path())
        .args(["inspect", "a.json", "b.json"])
        .output()
        .expect("run subprocess command");
    assert_eq!(bad_inspect.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad_inspect.stderr).contains("--diff"));

    let temp_dir = temp_repo("deps-tls").expect("create temp repo");
    let dir = temp_dir.path();
    fs::write(
        dir.join("Cargo.lock"),
        "version = 3\n\n[[package]]\nname = \"openssl-sys\"\nversion = \"0.9.102\"\n",
    )
    .expect("write test fixture file");
    let deps = Command::new(bin_path())
        .args(["deps", "--json", "--cwd", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(deps.status.code(), Some(0));
    let out = String::from_utf8_lossy(&deps.stdout);
    assert!(out.contains("native_tls_crates"));
    assert!(out.contains("openssl-sys"));
}

#[test]
fn cli_selftest_crate_context_and_mcp_setup() {
    let selftest = Command::new(bin_path())
        .args(["selftest", "--json"])
        .output()
        .expect("run subprocess command");
    assert_eq!(selftest.status.code(), Some(0));
    let st_out = String::from_utf8_lossy(&selftest.stdout);
    assert!(st_out.contains("\"passed\": true"));
    assert!(st_out.contains("RUST_POISON_INTO_INNER"));
    assert!(st_out.contains("receipt-test-shrink-regression"));

    let temp_dir = temp_repo("crate-ctx").expect("create temp repo");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"svc\"\nedition = \"2024\"\n[dependencies]\ntokio = { version = \"1\", features = [\"sync\"] }\n",
    )
    .expect("write test fixture file");
    fs::write(dir.join("src/main.rs"), "fn main() {}\n").expect("write test fixture file");
    fs::write(
        dir.join("src/lib.rs"),
        "//! Service crate docs.\npub fn serve_requests(port: u16) -> u16 { port }\n",
    )
    .expect("write test fixture file");

    let ctx = Command::new(bin_path())
        .args([
            "ai",
            "crate-context",
            "--cwd",
            &dir.to_string_lossy(),
            "--write",
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(ctx.status.code(), Some(0));
    let ctx_out = String::from_utf8_lossy(&ctx.stdout);
    assert!(ctx_out.contains("Project Crate Context"));
    assert!(ctx_out.contains("tokio"));
    assert!(dir.join(".unsloppy/crate-context.md").is_file());

    let api_inspect = Command::new(bin_path())
        .args([
            "ai",
            "crate-context",
            "--cwd",
            &dir.to_string_lossy(),
            "--crate",
            "svc",
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(api_inspect.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&api_inspect.stdout).contains("pub fn serve_requests"));

    let mcp_print = Command::new(bin_path())
        .args(["mcp", "print", "--client", "all"])
        .output()
        .expect("run subprocess command");
    assert_eq!(mcp_print.status.code(), Some(0));
    let mp_out = String::from_utf8_lossy(&mcp_print.stdout);
    assert!(mp_out.contains("\"mcpServers\""));
    assert!(mp_out.contains("[mcp_servers.unsloppy]"));

    let fake_home = dir.join("fake-home");
    fs::create_dir_all(fake_home.join(".gemini/config")).expect("create test directory");
    fs::write(fake_home.join(".gemini/config/mcp_config.json"), "{}\n")
        .expect("write test fixture file");
    let mcp_dry = Command::new(bin_path())
        .args(["mcp", "install", "--provider", "all", "--dry-run", "--json"])
        .env("HOME", &fake_home)
        .env("XDG_CONFIG_HOME", fake_home.join(".config"))
        .output()
        .expect("run subprocess command");
    assert_eq!(
        mcp_dry.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&mcp_dry.stdout),
        String::from_utf8_lossy(&mcp_dry.stderr)
    );
    assert!(String::from_utf8_lossy(&mcp_dry.stdout).contains("dry-run"));
}

#[test]
fn cli_dsm_reports_strictly_lower_triangular_workspace() {
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonicalize test path");
    let dsm = Command::new(bin_path())
        .args(["dsm", "--json", "--cwd", &repo_root.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(
        dsm.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&dsm.stderr)
    );
    let out = String::from_utf8_lossy(&dsm.stdout);
    assert!(out.contains("\"upper_violations\": []"), "got: {out}");
    assert!(out.contains("unsloppy-schema"), "got: {out}");
}

#[test]
fn cli_gate_require_untainted_rejects_dirty_tree_and_passes_clean_tree() {
    let temp_dir = temp_repo("gate-untainted").expect("create temp repo");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"clean_gate\"\nversion = \"0.1.0\"\n\n[lints.clippy]\nunwrap_used = \"warn\"\n",
    )
    .expect("write test fixture file");
    fs::write(dir.join("src/lib.rs"), "pub fn ok() -> i32 { 1 }\n")
        .expect("write test fixture file");

    for args in [
        ["init"].as_slice(),
        &["config", "user.email", "test@example.com"],
        &["config", "user.name", "Test"],
        &["add", "."],
        &["commit", "-m", "init"],
    ] {
        let ok = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .expect("run subprocess command");
        assert!(ok.success(), "git {args:?} failed");
    }

    let clean_gate = Command::new(bin_path())
        .args([
            "gate",
            "--phase",
            "pre-commit",
            "--strict",
            "--require-untainted",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(
        clean_gate.status.code(),
        Some(0),
        "expected clean tree pass, stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&clean_gate.stdout),
        String::from_utf8_lossy(&clean_gate.stderr)
    );

    fs::write(dir.join("src/lib.rs"), "pub fn ok() -> i32 { 2 }\n")
        .expect("write test fixture file");
    let dirty_gate = Command::new(bin_path())
        .args([
            "gate",
            "--phase",
            "pre-commit",
            "--strict",
            "--require-untainted",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(
        dirty_gate.status.code(),
        Some(2),
        "expected dirty tree exit 2, stdout:\n{}",
        String::from_utf8_lossy(&dirty_gate.stdout)
    );
    assert!(
        String::from_utf8_lossy(&dirty_gate.stdout).contains("TAINTED"),
        "expected TAINTED in stdout"
    );
}

#[test]
fn cli_usage_rs_completions_spec_and_antigravity_tokensave_mcp() {
    let comp = Command::new(bin_path())
        .args(["completions", "bash"])
        .output()
        .expect("run subprocess command");
    assert_eq!(comp.status.code(), Some(0));
    let comp_out = String::from_utf8_lossy(&comp.stdout);
    assert!(
        comp_out.contains("unsloppy"),
        "expected bash completion for unsloppy, got: {comp_out}"
    );

    let spec = Command::new(bin_path())
        .arg("spec")
        .output()
        .expect("run subprocess command");
    assert_eq!(spec.status.code(), Some(0));
    let spec_out = String::from_utf8_lossy(&spec.stdout);
    assert!(
        spec_out.contains("bin \"unsloppy\"") || spec_out.contains("unsloppy"),
        "expected KDL spec for unsloppy, got: {spec_out}"
    );
    let usage_alias = Command::new(bin_path())
        .arg("usage")
        .output()
        .expect("run subprocess command");
    assert_eq!(usage_alias.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&usage_alias.stdout),
        spec_out,
        "`usage` alias should match `spec` output"
    );

    let agy_print = Command::new(bin_path())
        .args([
            "mcp",
            "print",
            "--client",
            "antigravity",
            "--with-tokensave",
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(agy_print.status.code(), Some(0));
    let agy_out = String::from_utf8_lossy(&agy_print.stdout);
    assert!(
        agy_out.contains(".gemini/config/mcp_config.json"),
        "got: {agy_out}"
    );
    assert!(
        agy_out.contains(".agents/mcp_config.json"),
        "got: {agy_out}"
    );
    assert!(agy_out.contains("\"tokensave\""), "got: {agy_out}");

    let agy_install = Command::new(bin_path())
        .args([
            "mcp",
            "install",
            "--provider",
            "antigravity",
            "--scope",
            "project",
            "--dry-run",
            "--json",
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(agy_install.status.code(), Some(0));
    let agy_inst_out = String::from_utf8_lossy(&agy_install.stdout);
    assert!(agy_inst_out.contains("antigravity"), "got: {agy_inst_out}");
    assert!(agy_inst_out.contains("dry-run"), "got: {agy_inst_out}");
}

#[test]
fn cli_usage_spec_file_all_shells_and_color_flag_behavior() {
    for shell in ["bash", "zsh", "fish", "powershell", "elvish"] {
        let comp = Command::new(bin_path())
            .args(["completions", shell])
            .output()
            .expect("run subprocess command");
        assert_eq!(
            comp.status.code(),
            Some(0),
            "completions {shell} failed: {}",
            String::from_utf8_lossy(&comp.stderr)
        );
        let text = String::from_utf8_lossy(&comp.stdout);
        assert!(
            text.contains("unsloppy"),
            "completions {shell} missing binary name"
        );
    }

    let spec = Command::new(bin_path())
        .arg("spec")
        .output()
        .expect("run subprocess command");
    assert_eq!(spec.status.code(), Some(0));
    let committed_kdl = include_str!("../../../completions/unsloppy.usage.kdl");
    assert_eq!(
        String::from_utf8_lossy(&spec.stdout),
        committed_kdl,
        "completions/unsloppy.usage.kdl drifted from live `unsloppy spec`; regenerate it"
    );

    let temp_dir = temp_repo("color-policy").expect("create temp repo");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"colordemo\"\n")
        .expect("write test fixture file");
    fs::write(
        dir.join("src/main.rs"),
        "fn main() { let _x = Some(1).unwrap(); }\n",
    )
    .expect("write test fixture file");

    let always = Command::new(bin_path())
        .args([
            "--color",
            "always",
            "check",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .env_remove("NO_COLOR")
        .output()
        .expect("run subprocess command");
    assert_eq!(always.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&always.stdout).contains('\u{1b}'),
        "expected ANSI escape codes with `--color always`"
    );

    let never = Command::new(bin_path())
        .args(["--color", "never", "check", "--cwd", &dir.to_string_lossy()])
        .env("CLICOLOR_FORCE", "1")
        .output()
        .expect("run subprocess command");
    assert_eq!(never.status.code(), Some(2));
    assert!(
        !String::from_utf8_lossy(&never.stdout).contains('\u{1b}'),
        "expected zero ANSI escape codes with `--color never`"
    );
}

#[test]
fn cli_plan_script_generates_and_runs_python_mechanical_batch_fix() {
    let temp_dir = temp_repo("plan-script").expect("create temp repo");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"plan_demo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("write test fixture file");
    fs::write(
        dir.join("src/lib.rs"),
        "/// Example\n/// ```\n/// let _n: u32 = \"7\".parse().unwrap();\n/// ```\npub fn compute(x: Option<i32>) -> i32 {\n    x.unwrap()\n}\n",
    )
    .expect("write test fixture file");

    let script_path = dir.join("fix.py");
    let generated = Command::new(bin_path())
        .args([
            "plan",
            "--cwd",
            &dir.to_string_lossy(),
            "--script",
            "python",
            "--script-scope",
            "mechanical-only",
            "-o",
            &script_path.to_string_lossy(),
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(
        generated.status.code(),
        Some(0),
        "plan --script python failed: {}",
        String::from_utf8_lossy(&generated.stderr)
    );
    let script_body = fs::read_to_string(&script_path).expect("read test file");
    assert!(script_body.contains("RUST_DOC_EXAMPLE_UNWRAP"));
    assert!(!script_body.contains("RUST_PROD_UNWRAP"));

    // Dry-run executes cleanly without mutating the file
    let dry = Command::new("python3")
        .arg(&script_path)
        .current_dir(dir)
        .output()
        .expect("run subprocess command");
    assert_eq!(
        dry.status.code(),
        Some(0),
        "generated python dry-run failed: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_stdout = String::from_utf8_lossy(&dry.stdout);
    assert!(
        dry_stdout.contains(".parse()?;"),
        "expected unified diff rewriting doc-example unwrap to ?, got:\n{dry_stdout}"
    );
    assert!(
        fs::read_to_string(dir.join("src/lib.rs"))
            .expect("read test file")
            .contains(".parse().unwrap();")
    );

    // Apply rewrites the doc-example unwrap cleanly while leaving contextual unwrap() intact
    let applied = Command::new("python3")
        .args([
            script_path.to_string_lossy().as_ref(),
            "--apply",
            "--no-verify",
        ])
        .current_dir(dir)
        .output()
        .expect("run subprocess command");
    assert_eq!(
        applied.status.code(),
        Some(0),
        "generated python --apply failed: {}",
        String::from_utf8_lossy(&applied.stderr)
    );
    let after = fs::read_to_string(dir.join("src/lib.rs")).expect("read test file");
    assert!(
        !after.contains(".parse().unwrap();") && after.contains(".parse()?;"),
        "doc-example unwrap should be rewritten to ?: {after}"
    );
    assert!(
        after.contains("x.unwrap()"),
        "contextual unwrap should remain: {after}"
    );

    // Text-engine fallback dry-run and --json mode both exit cleanly
    let json_rerun = Command::new("python3")
        .args([
            script_path.to_string_lossy().as_ref(),
            "--engine",
            "text",
            "--json",
            "--no-verify",
        ])
        .current_dir(dir)
        .output()
        .expect("run subprocess command");
    assert_eq!(
        json_rerun.status.code(),
        Some(0),
        "generated python --engine text --json failed: {}",
        String::from_utf8_lossy(&json_rerun.stderr)
    );
    let rerun_json: serde_json::Value =
        serde_json::from_slice(&json_rerun.stdout).expect("valid json stdout");
    assert_eq!(rerun_json["edits_applied"], 0);

    // JSON metadata mode for --script
    let json_gen = Command::new(bin_path())
        .args([
            "plan",
            "--cwd",
            &dir.to_string_lossy(),
            "--script",
            "prompt",
            "--json",
        ])
        .output()
        .expect("run subprocess command");
    assert_eq!(json_gen.status.code(), Some(0));
    let json_out = String::from_utf8_lossy(&json_gen.stdout);
    assert!(json_out.contains("\"format\": \"prompt\""));
    assert!(json_out.contains("\"filename\": \"unsloppy_swarm_prompt.md\""));
}

#[test]
fn cli_jdx_err_diagnostics_stay_ansi_free_under_no_color_and_machine_flags() {
    let temp_dir = temp_repo("jdx-err-plain").expect("create temp repo");
    let dir = temp_dir.path();

    let missing_receipt = Command::new(bin_path())
        .args([
            "--color",
            "never",
            "inspect",
            "--cwd",
            &dir.to_string_lossy(),
        ])
        .env("CLICOLOR_FORCE", "1")
        .output()
        .expect("run subprocess command");
    assert_eq!(missing_receipt.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&missing_receipt.stderr);
    assert!(
        !stderr.contains('\u{1b}'),
        "expected zero ANSI codes in stderr under `--color never`, got: {stderr:?}"
    );
    assert!(
        stderr.contains("unsloppy gate --receipt"),
        "expected jdx-err help guidance in stderr, got: {stderr}"
    );

    let json_err = Command::new(bin_path())
        .args(["inspect", "--json", "--cwd", &dir.to_string_lossy()])
        .env("CLICOLOR_FORCE", "1")
        .output()
        .expect("run subprocess command");
    assert_eq!(json_err.status.code(), Some(1));
    let json_stderr = String::from_utf8_lossy(&json_err.stderr);
    assert!(
        !json_stderr.contains('\u{1b}'),
        "expected zero ANSI codes in stderr under `--json`, got: {json_stderr:?}"
    );
}

#[test]
fn cli_complete_word_returns_subcommands_for_zsh_and_config_reports_limits() {
    let comp = Command::new(bin_path())
        .args(["__complete_word__", "--shell", "zsh", "--line", "unsloppy "])
        .output()
        .expect("run subprocess command");
    assert_eq!(
        comp.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&comp.stderr)
    );
    let out = String::from_utf8_lossy(&comp.stdout);
    assert!(
        out.contains("check"),
        "expected `check` in completions: {out}"
    );
    assert!(
        out.contains("doctor"),
        "expected `doctor` in completions: {out}"
    );

    let temp_dir = temp_repo("config-limits").expect("create temp repo");
    let dir = temp_dir.path();
    fs::write(
        dir.join("unsloppy.toml"),
        "max_prod_file_lines = 500\nmax_fn_lines = 95\nmax_dir_files = 14\n",
    )
    .expect("write test fixture file");
    let cfg_out = Command::new(bin_path())
        .args(["config", "--json", "--cwd", &dir.to_string_lossy()])
        .output()
        .expect("run subprocess command");
    assert_eq!(cfg_out.status.code(), Some(0));
    let cfg_json = String::from_utf8_lossy(&cfg_out.stdout);
    assert!(
        cfg_json.contains("\"max_prod_file_lines\": 500"),
        "{cfg_json}"
    );
    assert!(cfg_json.contains("\"max_fn_lines\": 95"), "{cfg_json}");
    assert!(cfg_json.contains("\"max_dir_files\": 14"), "{cfg_json}");
}

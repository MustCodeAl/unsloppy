//! Integration tests for hook installation, `HooksBackend` (`git`, `hk`, `both`), `hk.pkl` merging,
//! `--check` / `--dry-run` verification, and idempotency.

use std::fs;

use serde_json::Value;
use unsloppy_harnesses::hooks::{
    HookMode, HookProvider, HooksBackend, install_hooks, install_hooks_with_backend,
};
use unsloppy_harnesses::hooks_hk::{HK_CONFIG_PATH, merge_hk_pkl, render_default_hk_pkl};

#[test]
fn installs_hooks_for_all_clients_idempotently_and_preserves_existing_keys() {
    let temp = tempfile::tempdir().expect("create tempdir");
    let dir = temp.path();
    fs::create_dir_all(dir.join(".claude")).expect("create test directory");
    fs::write(dir.join(".claude/settings.json"), r#"{"theme":"dark"}"#)
        .expect("write test fixture file");

    let preview = install_hooks(dir, HookProvider::All, HookMode::DryRun)
        .expect("install_hooks should succeed");
    assert!(preview.dry_run);
    assert!(!preview.in_sync);
    assert_eq!(preview.actions.len(), 5);

    let applied = install_hooks(dir, HookProvider::All, HookMode::Apply)
        .expect("install_hooks should succeed");
    assert!(!applied.dry_run);
    assert!(applied.in_sync);
    assert!(dir.join(".claude/settings.json").is_file());
    assert!(dir.join(".codex/hooks.json").is_file());
    assert!(dir.join(".cursor/hooks.json").is_file());
    assert!(dir.join(".agents/hooks.json").is_file());

    let claude_json: Value = serde_json::from_str(
        &fs::read_to_string(dir.join(".claude/settings.json")).expect("read test file"),
    )
    .expect("parse claude settings");
    assert_eq!(claude_json["theme"], "dark");
    assert!(claude_json["hooks"]["PostToolUse"].is_array());

    // Verify existing git pre-commit hook is preserved and appended, not overwritten.
    fs::create_dir_all(dir.join(".git/hooks")).expect("create test directory");
    fs::write(
        dir.join(".git/hooks/pre-commit"),
        "#!/usr/bin/env sh\necho custom\n",
    )
    .expect("write test fixture file");
    let git_upd = install_hooks(dir, HookProvider::Git, HookMode::Apply)
        .expect("install_hooks should succeed");
    assert_eq!(git_upd.actions[0].status, "updated");
    let hook_body = fs::read_to_string(dir.join(".git/hooks/pre-commit")).expect("read test file");
    assert!(hook_body.contains("echo custom"));
    assert!(hook_body.contains("unsloppy check --changed --strict"));

    let check_ok =
        install_hooks(dir, HookProvider::All, HookMode::Check).expect("check mode should succeed");
    assert!(check_ok.in_sync);
    assert!(check_ok.actions.iter().all(|a| a.status == "unchanged"));
}

#[test]
fn hk_backend_generates_verifies_and_merges_hk_pkl_idempotently() {
    let temp = tempfile::tempdir().expect("create tempdir");
    let dir = temp.path();

    // Check detects drift before creation without touching disk.
    let before =
        install_hooks_with_backend(dir, HookProvider::Git, HooksBackend::Hk, HookMode::Check)
            .expect("check hk backend");
    assert!(before.dry_run);
    assert!(!before.in_sync);
    assert_eq!(before.backend, "hk");
    assert_eq!(before.actions.len(), 1);
    assert_eq!(before.actions[0].status, "drift");
    assert!(!dir.join(HK_CONFIG_PATH).exists());

    // DryRun plans without writing.
    let preview =
        install_hooks_with_backend(dir, HookProvider::Git, HooksBackend::Hk, HookMode::DryRun)
            .expect("dry-run hk backend");
    assert_eq!(preview.actions[0].status, "planned");
    assert!(!dir.join(HK_CONFIG_PATH).exists());

    // Apply writes clean hk.pkl with pre-commit (batch + glob) and pre-push gate.
    let applied =
        install_hooks_with_backend(dir, HookProvider::Git, HooksBackend::Hk, HookMode::Apply)
            .expect("apply hk backend");
    assert_eq!(applied.actions[0].status, "created");
    let written = fs::read_to_string(dir.join(HK_CONFIG_PATH)).expect("read hk.pkl");
    assert!(written.contains("[\"pre-commit\"]"));
    assert!(written.contains("batch = true"));
    assert!(written.contains("glob = List("));
    assert!(written.contains("unsloppy check --changed --strict"));
    assert!(written.contains("[\"pre-push\"]"));
    assert!(written.contains("unsloppy gate --phase post-build --strict"));

    // Second apply and check are completely idempotent.
    let second =
        install_hooks_with_backend(dir, HookProvider::Git, HooksBackend::Hk, HookMode::Apply)
            .expect("re-apply hk backend");
    assert_eq!(second.actions[0].status, "unchanged");

    let check_clean =
        install_hooks_with_backend(dir, HookProvider::Git, HooksBackend::Hk, HookMode::Check)
            .expect("verify hk backend");
    assert!(check_clean.in_sync);
    assert_eq!(check_clean.actions[0].status, "unchanged");
}

#[test]
fn hk_backend_merges_into_existing_user_hk_pkl_without_clobbering_steps() {
    let existing = r#"amends "package://github.com/jdx/hk/releases/download/v1.18.0/hk@1.18.0#/Config.pkl"

hooks {
  ["pre-commit"] {
    steps {
      ["rustfmt"] {
        glob = "*.rs"
        check = "cargo fmt --check"
      }
    }
  }
}
"#;
    let merged = merge_hk_pkl(existing);
    assert!(merged.contains("[\"rustfmt\"]"));
    assert!(merged.contains("cargo fmt --check"));
    assert!(merged.contains("[\"unsloppy-check\"]"));
    assert!(merged.contains("batch = true"));
    assert!(merged.contains("[\"pre-push\"]"));
    assert!(merged.contains("[\"unsloppy-gate\"]"));

    // Merging a second time produces byte-for-byte identical output.
    let merged_twice = merge_hk_pkl(&merged);
    assert_eq!(merged, merged_twice);

    // Default render is also idempotent under merge.
    let default_pkl = render_default_hk_pkl();
    assert!(default_pkl.contains("v2.20.0"));
    assert!(default_pkl.contains("exclusive = true"));
    assert_eq!(merge_hk_pkl(&default_pkl), default_pkl);

    // Real hk v2.20 `hooks = new { ... steps = new { ... } }` syntax also merges cleanly.
    let v2_existing = r#"amends "package://github.com/jdx/hk/releases/download/v2.20.0/hk@2.20.0#/Config.pkl"

hooks = new {
  ["pre-commit"] {
    steps = new {
      ["cargo-fmt"] {
        glob = "*.rs"
        check = "cargo fmt --check"
      }
    }
  }
}
"#;
    let v2_merged = merge_hk_pkl(v2_existing);
    assert!(v2_merged.contains("[\"cargo-fmt\"]"));
    assert!(v2_merged.contains("[\"unsloppy-check\"]"));
    assert!(v2_merged.contains("[\"unsloppy-gate\"]"));
    assert_eq!(merge_hk_pkl(&v2_merged), v2_merged);
}

#[test]
fn both_backend_installs_git_hook_and_hk_pkl_together() {
    let temp = tempfile::tempdir().expect("create tempdir");
    let dir = temp.path();
    fs::create_dir_all(dir.join(".git/hooks")).expect("create .git/hooks");

    let report =
        install_hooks_with_backend(dir, HookProvider::Git, HooksBackend::Both, HookMode::Apply)
            .expect("apply both backends");
    assert_eq!(report.backend, "both");
    assert_eq!(report.actions.len(), 2);
    assert!(dir.join(".git/hooks/pre-commit").is_file());
    assert!(dir.join(HK_CONFIG_PATH).is_file());

    let check =
        install_hooks_with_backend(dir, HookProvider::Git, HooksBackend::Both, HookMode::Check)
            .expect("check both backends");
    assert!(check.in_sync);
    assert!(check.actions.iter().all(|a| a.status == "unchanged"));
}

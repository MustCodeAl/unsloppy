//! Verification tests for deterministic 4-harness generation and drift detection.

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use ai_harness::catalog::AGENTS;
use ai_harness::review_packet::build_copy_review_packet;
use ai_harness::sync::{SyncMode, sync_harnesses};
use core_contract::types::{Lang, Layer, RuleSpec, Severity};

static SYNC_SEQ: AtomicU64 = AtomicU64::new(0);

#[test]
fn sync_writes_all_harnesses_detects_drift_and_enforces_codex_and_agent_rules() {
    let id = SYNC_SEQ.fetch_add(1, Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!("deslop-ai-sync-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();

    let first = sync_harnesses(&root, SyncMode::Write).unwrap();
    assert!(!first.written.is_empty());
    assert!(root.join(".antigravity-plugin/plugin.json").is_file());
    assert!(root.join("plugin.json").is_file());
    assert!(root.join("assets/logo.svg").is_file());
    assert!(root.join("ui/deslop-dashboard.html").is_file());
    assert!(root.join("mcp_config.json").is_file());
    assert!(root.join("hooks.json").is_file());
    assert!(root.join("scripts/antigravity-hook.sh").is_file());
    assert!(root.join("rules/AGENTS.md").is_file());
    assert!(root.join("rules/rust-guardrails.md").is_file());
    assert!(root.join("rules/go-ts-guardrails.md").is_file());
    assert!(root.join(".agents/rules/deslop-guardrails.md").is_file());
    assert!(root.join(".agents/skills.json").is_file());
    assert!(root.join(".agents/agents.json").is_file());
    let agy_rule = fs::read_to_string(root.join(".agents/rules/deslop-guardrails.md")).unwrap();
    assert!(agy_rule.starts_with("---\ntrigger: always_on\n"));
    let rust_rule = fs::read_to_string(root.join("rules/rust-guardrails.md")).unwrap();
    assert!(rust_rule.contains("trigger: glob"));
    assert!(root.join(".claude-plugin/plugin.json").is_file());
    assert!(root.join(".codex-plugin/plugin.json").is_file());
    assert!(root.join(".cursor-plugin/plugin.json").is_file());
    assert!(root.join(".mcp.json").is_file());
    assert!(
        root.join("skills/deslop-router/agents/openai.yaml")
            .is_file()
    );
    assert!(
        !root
            .join("skills/setup-deslop/agents/openai.yaml")
            .is_file()
    );
    assert!(
        !root
            .join("skills/rust-metacognition/agents/openai.yaml")
            .is_file()
    );
    assert!(root.join("skills/rust-review/agents/openai.yaml").is_file());
    assert!(root.join("skills/rust-port/agents/openai.yaml").is_file());
    assert!(root.join("skills/rust-metacognition/SKILL.md").is_file());
    assert!(root.join("skills/rust-review/SKILL.md").is_file());
    assert!(root.join("skills/rust-port/SKILL.md").is_file());
    assert!(root.join("agents/copy-clarity-reviewer.md").is_file());
    assert!(root.join("agents/deslop-verifier.md").is_file());

    for agent in AGENTS {
        let md = fs::read_to_string(root.join(format!("agents/{}.md", agent.slug))).unwrap();
        assert!(
            !md.contains("\nmodel:"),
            "Antigravity skips agents defining Cursor model slugs ({})",
            agent.slug
        );
    }
    assert!(AGENTS.len() >= 2);

    let clean = sync_harnesses(&root, SyncMode::Check).unwrap();
    assert!(clean.in_sync);
    assert!(clean.drifted.is_empty());

    fs::write(root.join("plugin.json"), "{}").unwrap();
    let drifted = sync_harnesses(&root, SyncMode::Check).unwrap();
    assert!(!drifted.in_sync);
    assert_eq!(drifted.drifted, vec!["plugin.json".to_string()]);

    let sample_rule = [RuleSpec {
        id: "DEMO_RULE",
        lang: Lang::Agnostic,
        layer: Layer::StaticD0,
        default_severity: Severity::Error,
        summary: "Concrete problem description for test.",
        why: "Concrete explanation of real impact.",
        fix: "Concrete fix command for operators.",
    }];
    let packet = build_copy_review_packet(
        &[("root".to_string(), "usage text".to_string())],
        &[&sample_rule],
    );
    assert!(packet.contains("DEMO_RULE"));
    assert!(packet.contains("usage text"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn antigravity_ui_matches_mcp_catalog_and_hook_modes() {
    let ui = include_str!("../assets/ai/ui/deslop-dashboard.html");
    for tool in [
        "unsloppy_doctor",
        "unsloppy_check",
        "unsloppy_gate",
        "unsloppy_inspect",
        "unsloppy_deps",
        "unsloppy_ai_sync",
        "unsloppy_review_copy",
        "unsloppy_selftest",
        "unsloppy_crate_context",
        "unsloppy_dsm",
        "unsloppy_timings",
        "unsloppy_rules",
        "unsloppy_init",
        "unsloppy_hooks_install",
        "unsloppy_batch_script",
    ] {
        assert!(
            ui.contains(tool),
            "Antigravity UI must reference real MCP tool `{tool}`"
        );
    }
    assert!(ui.contains("session-start"));
    assert!(ui.contains("post-edit"));
    assert!(ui.contains("lines_desc"));
}

#[test]
fn bundled_ai_assets_match_workspace_root_ai_directory() {
    let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_ai = crate_dir.join("../../ai");
    let bundled_ai = crate_dir.join("assets/ai");
    for rel in [
        "principles.md",
        "eval-rubric.md",
        "ui/deslop-dashboard.html",
        "agents/copy-clarity-reviewer.md",
        "agents/deslop-verifier.md",
        "skills/setup-deslop/SKILL.md",
        "skills/deslop-router/SKILL.md",
        "skills/formal-verification/SKILL.md",
        "skills/deletion-first-audit/SKILL.md",
        "skills/comment-and-prose-hygiene/SKILL.md",
        "skills/blast-radius/SKILL.md",
        "skills/copy-clarity-review/SKILL.md",
        "skills/rust-metacognition/SKILL.md",
        "skills/rust-review/SKILL.md",
        "skills/rust-port/SKILL.md",
    ] {
        let copy = fs::read_to_string(bundled_ai.join(rel));
        assert!(copy.is_ok(), "missing bundled assets/ai/{rel}: {copy:?}");
        let copy_text = copy.unwrap_or_default();
        assert!(
            !copy_text.is_empty(),
            "bundled assets/ai/{rel} must not be empty"
        );
        if workspace_ai.is_dir() {
            let src = fs::read_to_string(workspace_ai.join(rel));
            assert!(src.is_ok(), "missing workspace ai/{rel}: {src:?}");
            assert_eq!(
                copy_text,
                src.unwrap_or_default(),
                "crates/ai-harness/assets/ai/{rel} drifted from repo-root ai/{rel}; sync with `cp -R ai crates/ai-harness/assets/`"
            );
        }
    }
}

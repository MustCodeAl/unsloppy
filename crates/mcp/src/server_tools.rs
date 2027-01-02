//! Declarative `rmcp` `#[tool_router]` registration for core `unsloppy_*` MCP tools.

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};

use crate::UnsloppyMcpServer;
use crate::params::{
    AiSyncParams, BatchScriptParams, CheckParams, CrateContextParams, CwdParams, EmptyParams,
    GateParams, HistoryParams, HooksInstallParams, InitParams, InspectParams, RulesParams,
    SelftestParams, TimingsParams,
};
use crate::tools::{
    cwd_path, run_ai_sync_tool, run_check_tool, run_crate_context_tool, run_doctor_tool,
    run_gate_tool, run_review_copy_tool, run_selftest_tool,
};
use crate::tools_async::{run_deps_tool_async, run_inspect_tool_async, run_timings_tool_async};
use crate::tools_extra::{
    run_batch_script_tool, run_dsm_tool, run_hooks_install_tool, run_init_tool, run_rules_tool,
};
use crate::tools_history::run_history_tool_async;

#[tool_router(router = core_tool_router, vis = "pub(crate)")]
impl UnsloppyMcpServer {
    #[tool(
        name = "unsloppy_doctor",
        description = "Check installed toolchains (Rust/Go/TypeScript), deslop-please >= 0.3.0, deslopfy >= 0.5.0, anti-slop, rust-analyzer, mbx/kache/worktree setup, and conflicting RUSTC_WRAPPER settings.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_doctor(
        &self,
        Parameters(params): Parameters<CwdParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |packs, _| run_doctor_tool(&cwd_path(params.cwd.as_deref()), packs))
            .await
    }

    #[tool(
        name = "unsloppy_check",
        description = "Run sub-second incremental Turso-cached D0 static checks plus companion integrations across Rust, Go, TypeScript, and Wire contracts. Supports exact `files`, `hunks_only`, `fast` (cached companions only), and lean structured output by default (`include_details: true` for full triage sections).",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_check(
        &self,
        Parameters(params): Parameters<CheckParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |packs, _| {
            let root = cwd_path(params.cwd.as_deref());
            run_check_tool(&root, &params, packs)
        })
        .await
    }

    #[tool(
        name = "unsloppy_gate",
        description = "Run static checks (D0) plus compiler/linter/test/doc checks (D1/D2) and optionally write a verification receipt.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_gate(
        &self,
        Parameters(params): Parameters<GateParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |packs, _| {
            let root = cwd_path(params.cwd.as_deref());
            run_gate_tool(&root, params, packs)
        })
        .await
    }

    #[tool(
        name = "unsloppy_inspect",
        description = "Read a single verification receipt (read-only) or diff base vs. head receipts for regressions.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_inspect(
        &self,
        Parameters(params): Parameters<InspectParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(run_inspect_tool_async(&root, params)
            .await
            .into_call_tool_result())
    }

    #[tool(
        name = "unsloppy_deps",
        description = "Analyze Cargo.lock and workspace Cargo.toml files for duplicate crate versions, git deps, native TLS crates, and declared features.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_deps(
        &self,
        Parameters(params): Parameters<CwdParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(run_deps_tool_async(&root).await.into_call_tool_result())
    }

    #[tool(
        name = "unsloppy_ai_sync",
        description = "Generate or drift-check Antigravity, Claude Code, Codex, and Cursor plugin files.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_ai_sync(
        &self,
        Parameters(params): Parameters<AiSyncParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |_, _| {
            let root = cwd_path(params.cwd.as_deref());
            run_ai_sync_tool(&root, &params)
        })
        .await
    }

    #[tool(
        name = "unsloppy_review_copy",
        description = "Generate the complete blinded self-explanatory copy review packet (help + rules + skills).",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_review_copy(
        &self,
        Parameters(_params): Parameters<EmptyParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(run_review_copy_tool(&self.packs, &self.cli_helps).into_call_tool_result())
    }

    #[tool(
        name = "unsloppy_selftest",
        description = "Plant deliberately broken and clean fixtures in a temporary folder and verify unsloppy rules and receipt diffs catch every defect.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_selftest(
        &self,
        Parameters(params): Parameters<SelftestParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |packs, _| run_selftest_tool(&params, packs))
            .await
    }

    #[tool(
        name = "unsloppy_crate_context",
        description = "Inspect edition, MSRV, dependency versions, and ecosystem guidance, or extract a specific crate's real `pub` API offline from workspace or $CARGO_HOME.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_crate_context(
        &self,
        Parameters(params): Parameters<CrateContextParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |_, _| {
            let root = cwd_path(params.cwd.as_deref());
            run_crate_context_tool(&root, &params)
        })
        .await
    }

    #[tool(
        name = "unsloppy_dsm",
        description = "Render the workspace Dependency Structure Matrix (DSM), crate coupling metrics (Ca/Ce/instability), and detect upper-triangular DAG violations.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_dsm(
        &self,
        Parameters(params): Parameters<CwdParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |_, _| run_dsm_tool(&cwd_path(params.cwd.as_deref())))
            .await
    }

    #[tool(
        name = "unsloppy_timings",
        description = "Parse `cargo build --timings` HTML reports to rank slowest crates and highlight duplicate versions slowing down compilation.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_timings(
        &self,
        Parameters(params): Parameters<TimingsParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(run_timings_tool_async(&root, params)
            .await
            .into_call_tool_result())
    }

    #[tool(
        name = "unsloppy_rules",
        description = "Search or list unsloppy's deterministic rule catalog (filter by language or keyword) with exact rule IDs, rationales, and fixes.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_rules(
        &self,
        Parameters(params): Parameters<RulesParams>,
    ) -> Result<CallToolResult, ErrorData> {
        Ok(run_rules_tool(&params, &self.packs).into_call_tool_result())
    }

    #[tool(
        name = "unsloppy_init",
        description = "Preview (dry-run by default) or apply starter unsloppy guardrails, mise.mbx.toml, and project configuration.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_init(
        &self,
        Parameters(params): Parameters<InitParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |packs, _| {
            let root = cwd_path(params.cwd.as_deref());
            run_init_tool(&root, &params, packs)
        })
        .await
    }

    #[tool(
        name = "unsloppy_hooks_install",
        description = "Preview (dry-run by default) or install verification hooks for Claude Code, Codex, Cursor, Antigravity, Git, or all clients.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_hooks_install(
        &self,
        Parameters(params): Parameters<HooksInstallParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |_, _| {
            let root = cwd_path(params.cwd.as_deref());
            run_hooks_install_tool(&root, &params)
        })
        .await
    }

    #[tool(
        name = "unsloppy_batch_script",
        description = "Generate a runnable, wave-ordered, atomic batch-fix script (python, node, shell) or file-disjoint swarm prompt from static D0 findings with safe mechanical auto-transforms and dry-run unified diff preview.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_batch_script(
        &self,
        Parameters(params): Parameters<BatchScriptParams>,
    ) -> Result<CallToolResult, ErrorData> {
        self.run_blocking(move |packs, _| {
            let root = cwd_path(params.cwd.as_deref());
            run_batch_script_tool(&root, params, packs)
        })
        .await
    }

    #[tool(
        name = "unsloppy_history",
        description = "List recent persisted Turso verification runs for a repository and optionally diff the latest 2 runs for score delta, fixed findings, and newly introduced findings.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_history(
        &self,
        Parameters(params): Parameters<HistoryParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(run_history_tool_async(&root, params)
            .await
            .into_call_tool_result())
    }
}

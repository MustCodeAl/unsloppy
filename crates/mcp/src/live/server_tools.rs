//! Declarative `rmcp` `#[tool_router]` registration for the 5 live diagnostic MCP tools.

use std::sync::Arc;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::CallToolResult;
use rmcp::{ErrorData, tool, tool_router};

use super::params::{
    LiveCheckBufferParams, LiveDiagnosticsParams, LiveHoverRuleParams, LiveSuggestFixParams,
    LiveWatchParams,
};
use super::tools::{
    run_live_check_buffer_tool, run_live_diagnostics_tool, run_live_hover_rule_tool,
    run_live_suggest_fix_tool, run_live_watch_tool,
};
use crate::UnsloppyMcpServer;
use crate::tools::cwd_path;

#[tool_router(router = live_tool_router, vis = "pub(crate)")]
impl UnsloppyMcpServer {
    #[tool(
        name = "unsloppy_live_check_buffer",
        description = "Evaluate an unsaved in-memory buffer without touching disk, update virtual overlay state, compute diagnostic delta vs disk, and optionally generate AST quick-fix proposals.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_live_check_buffer(
        &self,
        Parameters(params): Parameters<LiveCheckBufferParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(
            run_live_check_buffer_tool(
                &root,
                params,
                &self.live_workspace,
                Arc::clone(&self.packs),
            )
            .await
            .into_call_tool_result(),
        )
    }

    #[tool(
        name = "unsloppy_live_diagnostics",
        description = "Query the persistent live diagnostic workspace across warm disk caches and virtual overlays, filtering by path, line range, severity, rule_id, or changed_only.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_live_diagnostics(
        &self,
        Parameters(params): Parameters<LiveDiagnosticsParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(
            run_live_diagnostics_tool(&root, params, &self.live_workspace, Arc::clone(&self.packs))
                .await
                .into_call_tool_result(),
        )
    }

    #[tool(
        name = "unsloppy_live_suggest_fix",
        description = "Generate non-destructive AST-backed structured quick-fix edit proposals for a file or unsaved buffer.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_live_suggest_fix(
        &self,
        Parameters(params): Parameters<LiveSuggestFixParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(
            run_live_suggest_fix_tool(&root, params, &self.live_workspace, Arc::clone(&self.packs))
                .await
                .into_call_tool_result(),
        )
    }

    #[tool(
        name = "unsloppy_live_hover_rule",
        description = "Inspect active diagnostics, rule catalog rationales, Cargo.toml lint posture, clippy.toml thresholds, and matching unsloppy.toml exceptions at a cursor line.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_live_hover_rule(
        &self,
        Parameters(params): Parameters<LiveHoverRuleParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(
            run_live_hover_rule_tool(&root, params, &self.live_workspace, Arc::clone(&self.packs))
                .await
                .into_call_tool_result(),
        )
    }

    #[tool(
        name = "unsloppy_live_watch",
        description = "Start, stop, refresh, or inspect the debounced background workspace watcher pushing `notifications/resources/updated` on live diagnostic changes.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = true
        )
    )]
    async fn unsloppy_live_watch(
        &self,
        Parameters(params): Parameters<LiveWatchParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let root = cwd_path(params.cwd.as_deref());
        Ok(run_live_watch_tool(
            &root,
            params,
            &self.live_workspace,
            &self.live_watcher,
            Arc::clone(&self.packs),
        )
        .await
        .into_call_tool_result())
    }
}

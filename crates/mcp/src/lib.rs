//! Stdio MCP server powered by `rmcp` `3.17` (`#[tool_router]`, `#[prompt_router]`, `schemars`).

pub mod params;
mod prompts;
pub mod tools;
mod tools_async;
mod tools_extra;
mod tools_history;

use std::sync::Arc;

use rmcp::handler::server::ServerHandler;
use rmcp::handler::server::router::prompt::PromptRouter;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::{ToolCallContext, schema_for_output};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ErrorData, GetPromptRequestParams,
    GetPromptResponse, Implementation, ListPromptsResult, ListToolsResult, PaginatedRequestParams,
    PromptsCapability, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::transport::IntoTransport;
use rmcp::transport::io::stdio;
use rmcp::{serve_server, tool, tool_router};
use unsloppy_engine::pack::LanguagePack;

use crate::params::{
    AiSyncOutputSchema, AiSyncParams, BatchScriptOutputSchema, BatchScriptParams,
    CheckOutputSchema, CheckParams, CrateContextOutputSchema, CrateContextParams, CwdParams,
    DepsOutputSchema, DoctorOutputSchema, DsmOutputSchema, EmptyParams, GateOutputSchema,
    GateParams, HistoryOutputSchema, HistoryParams, HooksInstallOutputSchema, HooksInstallParams,
    InitOutputSchema, InitParams, InspectOutputSchema, InspectParams, ReviewCopyOutputSchema,
    RulesOutputSchema, RulesParams, SelftestOutputSchema, SelftestParams, TimingsOutputSchema,
    TimingsParams,
};
use crate::tools::{
    ToolCallResult, cwd_path, run_ai_sync_tool, run_check_tool, run_crate_context_tool,
    run_doctor_tool, run_gate_tool, run_review_copy_tool, run_selftest_tool, waive_blocked_result,
};
use crate::tools_async::{run_deps_tool_async, run_inspect_tool_async, run_timings_tool_async};
use crate::tools_extra::{
    run_batch_script_tool, run_dsm_tool, run_hooks_install_tool, run_init_tool, run_rules_tool,
};
use crate::tools_history::run_history_tool_async;

const SERVER_INSTRUCTIONS: &str = "Unsloppy verification server: `unsloppy_check` returns lean, zero-ANSI rule-deduplicated agent diagnostics backed by 122 native D0 rules + Turso-cached companions (use `files`, `hunks_only`, `fast`, or `include_details` to control scope and detail). Use `unsloppy_history` to inspect recent Turso runs and fixed/introduced finding deltas, `unsloppy_batch_script` for multi-file cleanup waves, `unsloppy_crate_context` before editing Rust crates, and `unsloppy_gate` before PRs. Waivers stay human-only in the CLI.";

/// Errors returned while starting or running the `rmcp` MCP server.
#[derive(Debug, thiserror::Error)]
pub enum McpServerError {
    /// Initializing the `rmcp` transport handshake failed.
    #[error("failed starting rmcp server: {0}")]
    Startup(#[source] Box<dyn std::error::Error + Send + Sync>),
    /// The running `rmcp` session task terminated with an error.
    #[error("rmcp server terminated with error: {0}")]
    Runtime(#[source] tokio::task::JoinError),
    /// Building the Tokio runtime for stdio mode failed.
    #[error("failed starting Tokio runtime for MCP server: {0}")]
    TokioInit(#[source] std::io::Error),
}

#[derive(Debug, thiserror::Error)]
enum McpWorkerError {
    #[error("MCP tool worker panicked: {0}")]
    Join(#[from] tokio::task::JoinError),
}

impl From<McpWorkerError> for ErrorData {
    fn from(err: McpWorkerError) -> Self {
        Self::internal_error(err.to_string(), None)
    }
}

/// `rmcp` [`ServerHandler`] exposing all 16 `unsloppy_*` tools (plus refused `unsloppy_waive`) and 6 guided prompts.
#[derive(Clone)]
pub struct UnsloppyMcpServer {
    packs: Arc<[&'static dyn LanguagePack]>,
    cli_helps: Arc<[(String, String)]>,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

impl std::fmt::Debug for UnsloppyMcpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnsloppyMcpServer")
            .field("pack_count", &self.packs.len())
            .field("help_pages", &self.cli_helps.len())
            .finish()
    }
}

impl UnsloppyMcpServer {
    /// Creates an `rmcp` MCP server instance backed by language packs and dynamically rendered CLI help pages.
    #[must_use]
    pub fn new(
        packs: &'static [&'static dyn LanguagePack],
        cli_helps: Vec<(String, String)>,
    ) -> Self {
        Self {
            packs: Arc::from(packs),
            cli_helps: Arc::from(cli_helps),
            tool_router: Self::tool_router(),
            prompt_router: Self::prompt_router(),
        }
    }

    /// Returns the server's declared `rmcp` tool catalog with `schemars`-generated input and output schemas.
    #[must_use]
    pub fn list_tool_defs(&self) -> Vec<Tool> {
        self.tool_router
            .list_all()
            .into_iter()
            .map(attach_output_schema)
            .collect()
    }

    /// Returns the server's declared `rmcp` prompt catalog.
    #[must_use]
    pub fn list_prompt_defs(&self) -> Vec<rmcp::model::Prompt> {
        self.prompt_router.list_all()
    }

    async fn run_blocking<F>(&self, work: F) -> Result<CallToolResult, ErrorData>
    where
        F: FnOnce(&[&dyn LanguagePack], &[(String, String)]) -> ToolCallResult + Send + 'static,
    {
        let packs = Arc::clone(&self.packs);
        let cli_helps = Arc::clone(&self.cli_helps);
        let result = tokio::task::spawn_blocking(move || work(&packs, &cli_helps))
            .await
            .map_err(McpWorkerError::from)?;
        Ok(result.into_call_tool_result())
    }
}

#[tool_router]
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
            run_check_tool(&root, params, packs)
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
            run_ai_sync_tool(&root, params)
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
        self.run_blocking(move |packs, _| run_selftest_tool(params, packs))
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
            run_crate_context_tool(&root, params)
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
        Ok(run_rules_tool(params, &self.packs).into_call_tool_result())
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
            run_init_tool(&root, params, packs)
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
            run_hooks_install_tool(&root, params)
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

fn attach_output_schema(mut tool: Tool) -> Tool {
    let schema = match tool.name.as_ref() {
        "unsloppy_doctor" => Some(schema_for_output::<DoctorOutputSchema>()),
        "unsloppy_check" => Some(schema_for_output::<CheckOutputSchema>()),
        "unsloppy_gate" => Some(schema_for_output::<GateOutputSchema>()),
        "unsloppy_inspect" => Some(schema_for_output::<InspectOutputSchema>()),
        "unsloppy_deps" => Some(schema_for_output::<DepsOutputSchema>()),
        "unsloppy_ai_sync" => Some(schema_for_output::<AiSyncOutputSchema>()),
        "unsloppy_review_copy" => Some(schema_for_output::<ReviewCopyOutputSchema>()),
        "unsloppy_selftest" => Some(schema_for_output::<SelftestOutputSchema>()),
        "unsloppy_crate_context" => Some(schema_for_output::<CrateContextOutputSchema>()),
        "unsloppy_dsm" => Some(schema_for_output::<DsmOutputSchema>()),
        "unsloppy_timings" => Some(schema_for_output::<TimingsOutputSchema>()),
        "unsloppy_rules" => Some(schema_for_output::<RulesOutputSchema>()),
        "unsloppy_init" => Some(schema_for_output::<InitOutputSchema>()),
        "unsloppy_hooks_install" => Some(schema_for_output::<HooksInstallOutputSchema>()),
        "unsloppy_batch_script" => Some(schema_for_output::<BatchScriptOutputSchema>()),
        "unsloppy_history" => Some(schema_for_output::<HistoryOutputSchema>()),
        _ => None,
    };
    if let Some(s) = schema {
        tool = tool.with_raw_output_schema(s);
    }
    tool
}

#[expect(
    clippy::manual_async_fn,
    reason = "rmcp::ServerHandler declares these methods returning `impl Future`"
)]
impl ServerHandler for UnsloppyMcpServer {
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder().enable_tools().build();
        capabilities.prompts = Some(PromptsCapability::default());
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("unsloppy", env!("CARGO_PKG_VERSION")))
            .with_instructions(SERVER_INSTRUCTIONS)
    }

    fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListToolsResult, ErrorData>> + '_ {
        async move {
            Ok(ListToolsResult {
                tools: self.list_tool_defs(),
                ..Default::default()
            })
        }
    }

    fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<ListPromptsResult, ErrorData>> + '_ {
        async move { Ok(ListPromptsResult::with_all_items(self.list_prompt_defs())) }
    }

    fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<GetPromptResponse, ErrorData>> + '_ {
        async move {
            let pctx = rmcp::handler::server::prompt::PromptContext::new(
                self,
                request.name,
                request.arguments,
                context,
            );
            self.prompt_router.get_prompt(pctx).await
        }
    }

    fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> impl Future<Output = Result<CallToolResponse, ErrorData>> + '_ {
        async move {
            if request.name.as_ref() == "unsloppy_waive" {
                return Ok(CallToolResponse::Complete(
                    waive_blocked_result().into_call_tool_result(),
                ));
            }
            let tcc = ToolCallContext::new(self, request, context);
            self.tool_router.call(tcc).await
        }
    }
}

/// Runs the `rmcp` MCP server over any transport until the client disconnects.
///
/// # Errors
/// Returns [`McpServerError`] if transport startup or session execution fails.
pub async fn serve_on<T, E, A>(
    server: UnsloppyMcpServer,
    transport: T,
) -> Result<(), McpServerError>
where
    T: IntoTransport<RoleServer, E, A>,
    E: std::error::Error + Send + Sync + 'static,
{
    let running = serve_server(server, transport)
        .await
        .map_err(|err| McpServerError::Startup(Box::new(err)))?;
    running
        .waiting()
        .await
        .map(|_| ())
        .map_err(McpServerError::Runtime)
}

/// Runs the `rmcp` stdio MCP server synchronously using an internal Tokio runtime.
///
/// # Errors
/// Returns [`McpServerError`] if the Tokio runtime or stdio transport fails.
pub fn run_stdio_server(
    packs: &'static [&'static dyn LanguagePack],
    cli_helps: Vec<(String, String)>,
) -> Result<(), McpServerError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(McpServerError::TokioInit)?;
    let server = UnsloppyMcpServer::new(packs, cli_helps);
    runtime.block_on(async move { Box::pin(serve_on(server, stdio())).await })
}

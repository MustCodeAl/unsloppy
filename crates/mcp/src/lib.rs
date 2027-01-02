//! Stdio MCP server powered by `rmcp` `3.17` (`#[tool_router]`, `#[prompt_router]`, `schemars`).

pub mod live;
pub mod params;
mod prompts;
mod resources;
mod server_tools;
pub mod tools;
mod tools_async;
mod tools_extra;
mod tools_history;

use std::sync::Arc;

use rmcp::handler::server::ServerHandler;
use rmcp::handler::server::router::prompt::PromptRouter;
use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::tool::ToolCallContext;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ErrorData, GetPromptRequestParams,
    GetPromptResponse, Implementation, ListPromptsResult, ListResourceTemplatesResult,
    ListResourcesResult, ListToolsResult, PaginatedRequestParams, PromptsCapability,
    ReadResourceRequestParams, ReadResourceResponse, ServerCapabilities, ServerConfig,
    SubscribeRequestParams, SubscriptionFilter, Tool, UnsubscribeRequestParams,
};
use rmcp::serve_server;
use rmcp::service::{NotificationContext, RequestContext, RoleServer, SubscriptionContext};
use rmcp::transport::IntoTransport;
use rmcp::transport::io::stdio;
use unsloppy_engine::pack::LanguagePack;

use crate::live::{LiveWatcherController, LiveWorkspace};
use crate::resources::{
    attach_output_schema, list_live_resource_templates, list_live_resources, read_live_resource,
};
use crate::tools::{ToolCallResult, waive_blocked_result};

const SERVER_INSTRUCTIONS: &str = "Unsloppy verification server: `unsloppy_check` returns lean, zero-ANSI rule-deduplicated agent diagnostics backed by 122 native D0 rules + Turso-cached companions (use `files`, `hunks_only`, `fast`, or `include_details` to control scope and detail). Use `unsloppy_history` to inspect recent Turso runs and fixed/introduced finding deltas, `unsloppy_batch_script` for multi-file cleanup waves, `unsloppy_crate_context` before editing Rust crates, and `unsloppy_gate` before PRs. Waivers stay human-only in the CLI.";

/// Errors returned while starting or running the `rmcp` MCP server.
#[non_exhaustive]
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

/// `rmcp` [`ServerHandler`] exposing all 21 `unsloppy_*` tools (plus refused `unsloppy_waive`),
/// live `unsloppy://live/*` resources, and 6 guided prompts.
#[derive(Clone)]
pub struct UnsloppyMcpServer {
    pub(crate) packs: Arc<[&'static dyn LanguagePack]>,
    pub(crate) cli_helps: Arc<[(String, String)]>,
    pub(crate) live_workspace: LiveWorkspace,
    pub(crate) live_watcher: LiveWatcherController,
    tool_router: ToolRouter<Self>,
    prompt_router: PromptRouter<Self>,
}

impl std::fmt::Debug for UnsloppyMcpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UnsloppyMcpServer")
            .field("pack_count", &self.packs.len())
            .field("help_pages", &self.cli_helps.len())
            .field("live_workspace", &self.live_workspace)
            .field("live_watcher", &self.live_watcher)
            .finish_non_exhaustive()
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
            live_workspace: LiveWorkspace::new(),
            live_watcher: LiveWatcherController::new(),
            tool_router: Self::core_tool_router() + Self::live_tool_router(),
            prompt_router: Self::prompt_router(),
        }
    }

    /// Returns a handle to the persistent live diagnostic workspace.
    #[must_use]
    pub const fn live_workspace(&self) -> &LiveWorkspace {
        &self.live_workspace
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

    pub(crate) async fn run_blocking<F>(&self, work: F) -> Result<CallToolResult, ErrorData>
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

impl ServerHandler for UnsloppyMcpServer {
    fn get_info(&self) -> ServerConfig {
        let mut capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_resources_subscribe()
            .build();
        capabilities.prompts = Some(PromptsCapability::default());
        ServerConfig::new(capabilities)
            .with_server_info(Implementation::new("unsloppy", env!("CARGO_PKG_VERSION")))
            .with_instructions(SERVER_INSTRUCTIONS)
    }

    async fn on_initialized(&self, context: NotificationContext<RoleServer>) {
        self.live_workspace.register_peer(context.peer);
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        Ok(list_live_resources(&self.live_workspace))
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        Ok(list_live_resource_templates())
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        read_live_resource(&self.live_workspace, &request.uri)
    }

    fn accepted_subscription_filter(
        &self,
        requested: &SubscriptionFilter,
    ) -> Option<SubscriptionFilter> {
        let uris = requested.resource_subscriptions.clone().unwrap_or_default();
        Some(
            SubscriptionFilter::builder()
                .resource_subscriptions(uris)
                .build(),
        )
    }

    async fn listen(&self, context: SubscriptionContext) -> Result<(), ErrorData> {
        let uris = context
            .accepted()
            .resource_subscriptions
            .clone()
            .unwrap_or_default();
        for uri in &uris {
            self.live_workspace.subscribe(uri.clone());
        }
        context.cancelled().await;
        for uri in &uris {
            self.live_workspace.unsubscribe(uri);
        }
        Ok(())
    }

    async fn subscribe(
        &self,
        request: SubscribeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        self.live_workspace.subscribe(request.uri);
        Ok(())
    }

    async fn unsubscribe(
        &self,
        request: UnsubscribeRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        self.live_workspace.unsubscribe(&request.uri);
        Ok(())
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult {
            tools: self.list_tool_defs(),
            ..Default::default()
        })
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(ListPromptsResult::with_all_items(self.list_prompt_defs()))
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        let pctx = rmcp::handler::server::prompt::PromptContext::new(
            self,
            request.name,
            request.arguments,
            context,
        );
        self.prompt_router.get_prompt(pctx).await
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if request.name.as_ref() == "unsloppy_waive" {
            return Ok(CallToolResponse::Complete(
                waive_blocked_result().into_call_tool_result(),
            ));
        }
        let tcc = ToolCallContext::new(self, request, context);
        self.tool_router.call(tcc).await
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

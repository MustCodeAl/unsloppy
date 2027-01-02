//! Output schema attachment and live MCP resource projection (`unsloppy://live/*`).

use rmcp::handler::server::tool::schema_for_output;
use rmcp::model::{
    ErrorData, ListResourceTemplatesResult, ListResourcesResult, ReadResourceResponse,
    ReadResourceResult, Resource, ResourceContents, ResourceTemplate, Tool,
};

use crate::live::params::{
    LiveCheckBufferOutputSchema, LiveDiagnosticsOutputSchema, LiveHoverRuleOutputSchema,
    LiveSuggestFixOutputSchema, LiveWatchOutputSchema,
};
use crate::live::{LIVE_DIAGNOSTICS_URI_PREFIX, LIVE_SUMMARY_URI, LiveWorkspace};
use crate::params::{
    AiSyncOutputSchema, BatchScriptOutputSchema, CheckOutputSchema, CrateContextOutputSchema,
    DepsOutputSchema, DoctorOutputSchema, DsmOutputSchema, GateOutputSchema, HistoryOutputSchema,
    HooksInstallOutputSchema, InitOutputSchema, InspectOutputSchema, ReviewCopyOutputSchema,
    RulesOutputSchema, SelftestOutputSchema, TimingsOutputSchema,
};

pub(crate) fn attach_output_schema(mut tool: Tool) -> Tool {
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
        "unsloppy_live_check_buffer" => Some(schema_for_output::<LiveCheckBufferOutputSchema>()),
        "unsloppy_live_diagnostics" => Some(schema_for_output::<LiveDiagnosticsOutputSchema>()),
        "unsloppy_live_suggest_fix" => Some(schema_for_output::<LiveSuggestFixOutputSchema>()),
        "unsloppy_live_hover_rule" => Some(schema_for_output::<LiveHoverRuleOutputSchema>()),
        "unsloppy_live_watch" => Some(schema_for_output::<LiveWatchOutputSchema>()),
        _ => None,
    };
    if let Some(s) = schema {
        tool = tool.with_raw_output_schema(s);
    }
    tool
}

pub(crate) fn list_live_resources(workspace: &LiveWorkspace) -> ListResourcesResult {
    let mut resources = Vec::new();
    resources.push(
        Resource::new(LIVE_SUMMARY_URI, "live-summary")
            .with_description(
                "Aggregated live diagnostic workspace summary, cache hit metrics, and active overlays.",
            )
            .with_mime_type("application/json"),
    );
    for (rel_path, uri, diag_count, is_overlay) in workspace.list_file_resources() {
        let source_label = if is_overlay {
            "virtual overlay"
        } else {
            "disk cache"
        };
        resources.push(
            Resource::new(uri, rel_path)
                .with_description(format!(
                    "Live diagnostics ({diag_count} finding(s), source: {source_label})."
                ))
                .with_mime_type("application/json"),
        );
    }
    ListResourcesResult::with_all_items(resources)
}

pub(crate) fn list_live_resource_templates() -> ListResourceTemplatesResult {
    let template = ResourceTemplate::new(
        format!("{LIVE_DIAGNOSTICS_URI_PREFIX}{{path}}"),
        "live-file-diagnostics",
    )
    .with_description("Per-file live diagnostics backed by virtual overlays and warm disk cache.")
    .with_mime_type("application/json");
    ListResourceTemplatesResult::with_all_items(vec![template])
}

#[derive(Debug, thiserror::Error)]
#[error("failed serializing live resource payload: {0}")]
struct ResourceSerializeError(#[from] serde_json::Error);

impl From<ResourceSerializeError> for ErrorData {
    fn from(err: ResourceSerializeError) -> Self {
        Self::internal_error(err.to_string(), None)
    }
}

pub(crate) fn read_live_resource(
    workspace: &LiveWorkspace,
    uri: &str,
) -> Result<ReadResourceResponse, ErrorData> {
    if uri == LIVE_SUMMARY_URI {
        let body = serde_json::to_string_pretty(&workspace.summary_resource_json())
            .map_err(ResourceSerializeError)?;
        return Ok(ReadResourceResponse::Complete(ReadResourceResult::new(
            vec![ResourceContents::text(body, LIVE_SUMMARY_URI).with_mime_type("application/json")],
        )));
    }
    if let Some(rel_path) = uri.strip_prefix(LIVE_DIAGNOSTICS_URI_PREFIX) {
        let Some(payload) = workspace.file_resource_json(rel_path) else {
            return Err(ErrorData::resource_not_found(
                format!("No tracked live diagnostics for `{rel_path}`."),
                None,
            ));
        };
        let body = serde_json::to_string_pretty(&payload).map_err(ResourceSerializeError)?;
        return Ok(ReadResourceResponse::Complete(ReadResourceResult::new(
            vec![ResourceContents::text(body, uri).with_mime_type("application/json")],
        )));
    }
    Err(ErrorData::resource_not_found(
        format!("Unknown live MCP resource URI `{uri}`."),
        None,
    ))
}

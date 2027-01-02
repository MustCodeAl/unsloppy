//! Full `rmcp` `3.14` stdio/duplex protocol round-trip tests for `UnsloppyMcpServer`.

use std::fs;

use rmcp::handler::server::ServerHandler;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use unsloppy_engine::pack::LanguagePack;
use unsloppy_lang_go::GoPack;
use unsloppy_lang_rust::RustPack;
use unsloppy_lang_ts::TypeScriptPack;
use unsloppy_lang_wire::WirePack;
use unsloppy_mcp::{UnsloppyMcpServer, serve_on};

static RUST_PACK: RustPack = RustPack;
static GO_PACK: GoPack = GoPack;
static TS_PACK: TypeScriptPack = TypeScriptPack;
static WIRE_PACK: WirePack = WirePack;
static ALL_PACKS: &[&dyn LanguagePack] = &[&RUST_PACK, &GO_PACK, &TS_PACK, &WIRE_PACK];

fn sample_helps() -> Vec<(String, String)> {
    vec![("root".to_string(), "usage help text".to_string())]
}

async fn send_and_recv(
    writer: &mut tokio::io::WriteHalf<tokio::io::DuplexStream>,
    reader: &mut BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    line: &str,
) -> Result<Value, Box<dyn std::error::Error>> {
    writer.write_all(line.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    writer.flush().await?;
    let mut reply = String::new();
    reader.read_line(&mut reply).await?;
    Ok(serde_json::from_str(&reply)?)
}

#[test]
fn rmcp_server_info_tools_and_prompts_metadata_are_complete() {
    let server = UnsloppyMcpServer::new(ALL_PACKS, sample_helps());
    let info = server.get_info();
    assert_eq!(info.server_info.name, "unsloppy");
    assert_eq!(info.server_info.version, env!("CARGO_PKG_VERSION"));
    assert!(info.capabilities.tools.is_some());
    assert!(info.capabilities.resources.is_some());
    assert!(info.capabilities.prompts.is_some());

    let tools = server.list_tool_defs();
    assert_eq!(tools.len(), 21);
    for expected in [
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
        "unsloppy_history",
        "unsloppy_live_check_buffer",
        "unsloppy_live_diagnostics",
        "unsloppy_live_suggest_fix",
        "unsloppy_live_hover_rule",
        "unsloppy_live_watch",
    ] {
        assert!(
            tools.iter().any(|t| t.name.as_ref() == expected),
            "missing tool {expected}"
        );
    }
    assert!(!tools.iter().any(|t| t.name.as_ref().contains("waive")));
    assert!(tools[0].output_schema.is_some());
    assert!(tools[0].annotations.is_some());

    let prompts = server.list_prompt_defs();
    assert_eq!(prompts.len(), 6);
    for expected in [
        "rust_best_practices",
        "rust_metacognition",
        "rust_review",
        "rust_port",
        "deletion_first_audit",
        "copy_clarity_review",
    ] {
        assert!(
            prompts.iter().any(|p| p.name == expected),
            "missing prompt {expected}"
        );
    }
}

#[tokio::test]
async fn rmcp_duplex_protocol_roundtrip_handles_initialize_tools_and_prompts() {
    let (client_stream, server_stream) = tokio::io::duplex(256 * 1024);
    let (server_read, server_write) = tokio::io::split(server_stream);
    let (client_read, mut client_write) = tokio::io::split(client_stream);
    let mut reader = BufReader::new(client_read);

    let server = UnsloppyMcpServer::new(ALL_PACKS, sample_helps());
    let server_task =
        tokio::spawn(async move { serve_on(server, (server_read, server_write)).await });

    // 1. Initialize handshake
    let init = send_and_recv(
        &mut client_write,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test-client","version":"1.0.0"}}}"#,
    )
    .await
    .expect("exchange JSON-RPC message with MCP server");
    assert_eq!(init["result"]["serverInfo"]["name"], "unsloppy");
    assert!(init["result"]["protocolVersion"].is_string());

    // Send initialized notification
    client_write
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .expect("write bytes to stream");
    client_write.flush().await.expect("flush output stream");

    // 2. tools/list
    let tools_resp = send_and_recv(
        &mut client_write,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
    )
    .await
    .expect("exchange JSON-RPC message with MCP server");
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("JSON value should be an array");
    assert_eq!(tools.len(), 21);
    assert!(tools.iter().any(|t| t["name"] == "unsloppy_check"));
    assert!(tools.iter().any(|t| t["name"] == "unsloppy_batch_script"));
    assert!(tools.iter().any(|t| t["name"] == "unsloppy_history"));
    assert!(
        tools
            .iter()
            .any(|t| t["name"] == "unsloppy_live_check_buffer")
    );
    assert!(
        tools
            .iter()
            .any(|t| t["name"] == "unsloppy_live_diagnostics")
    );
    assert!(
        tools
            .iter()
            .any(|t| t["name"] == "unsloppy_live_suggest_fix")
    );
    assert!(
        tools
            .iter()
            .any(|t| t["name"] == "unsloppy_live_hover_rule")
    );
    assert!(tools.iter().any(|t| t["name"] == "unsloppy_live_watch"));

    // 3. prompts/list + prompts/get
    let prompts_resp = send_and_recv(
        &mut client_write,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":3,"method":"prompts/list","params":{}}"#,
    )
    .await
    .expect("exchange JSON-RPC message with MCP server");
    assert_eq!(
        prompts_resp["result"]["prompts"]
            .as_array()
            .expect("JSON value should be an array")
            .len(),
        6
    );

    let prompt_get = send_and_recv(
        &mut client_write,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":4,"method":"prompts/get","params":{"name":"rust_best_practices","arguments":{"target":"E0382"}}}"#,
    )
    .await
    .expect("exchange JSON-RPC message with MCP server");
    let prompt_text = prompt_get["result"]["messages"][0]["content"]["text"]
        .as_str()
        .expect("JSON value should be a string");
    assert!(prompt_text.contains("E0382"));

    // 4. tools/call on a real temp repo (bad -> error, fixed -> ok)
    let temp_dir = tempfile::tempdir().expect("create temp directory");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join("src")).expect("create test directory");
    fs::write(dir.join("Cargo.toml"), "[package]\nname = \"demo\"\n")
        .expect("write test fixture file");
    fs::write(
        dir.join("src/main.rs"),
        "fn main() { let _ = Some(1).unwrap(); }\n",
    )
    .expect("write test fixture file");

    let bad_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": { "name": "unsloppy_check", "arguments": { "cwd": dir.to_string_lossy() } }
    })
    .to_string();
    let bad_resp = send_and_recv(&mut client_write, &mut reader, &bad_req)
        .await
        .expect("exchange JSON-RPC message with MCP server");
    assert_eq!(bad_resp["result"]["isError"], Value::Bool(true));

    fs::write(
        dir.join("src/main.rs"),
        "fn main() { let _ = Some(1).unwrap_or(0); }\n",
    )
    .expect("write test fixture file");
    let good_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": { "name": "unsloppy_check", "arguments": { "cwd": dir.to_string_lossy() } }
    })
    .to_string();
    let good_resp = send_and_recv(&mut client_write, &mut reader, &good_req)
        .await
        .expect("exchange JSON-RPC message with MCP server");
    assert!(good_resp["result"]["isError"] != Value::Bool(true));

    // 5. Human-only waiver guard
    let waive_resp = send_and_recv(
        &mut client_write,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"unsloppy_waive","arguments":{"rule":"RUST_PROD_UNWRAP","reason":"testing refusal"}}}"#,
    )
    .await
    .expect("exchange JSON-RPC message with MCP server");
    assert_eq!(waive_resp["result"]["isError"], Value::Bool(true));
    assert!(
        waive_resp["result"]["content"][0]["text"]
            .as_str()
            .expect("JSON value should be a string")
            .contains("human-only")
    );

    drop(client_write);
    drop(reader);
    let _ = server_task.await;
}

#[tokio::test]
async fn rmcp_async_fs_handlers_inspect_deps_and_timings_roundtrip() {
    let temp_dir = tempfile::tempdir().expect("create temp directory");
    let dir = temp_dir.path();
    fs::create_dir_all(dir.join(".unsloppy")).expect("create test directory");

    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n\n[features]\nasync_io = []\n",
    )
    .expect("write test fixture file");
    fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"syn\"\nversion = \"2.0.1\"\n\n[[package]]\nname = \"syn\"\nversion = \"2.0.2\"\n",
    )
    .expect("write test fixture file");
    let timing_html = dir.join("cargo-timing-sample.html");
    fs::write(
        &timing_html,
        r#"<html><script>const UNIT_DATA = [{"name":"syn","target":"lib","duration":1.5}];</script></html>"#,
    )
    .expect("write test fixture file");

    let base_receipt =
        unsloppy_report::builder::build_receipt(unsloppy_report::builder::ReceiptInput {
            generated_at: "2026-01-01T00:00:00Z".to_string(),
            git_head: None,
            git_dirty: unsloppy_report::builder::GitDirtyState::Clean,
            toolchain_versions: std::collections::BTreeMap::new(),
            lockfile_hashes: std::collections::BTreeMap::new(),
            steps: Vec::new(),
            skipped_steps: Vec::new(),
            assumptions: unsloppy_schema::types::CodeAssumptions::default(),
            audit: unsloppy_schema::types::AuditSummary::default(),
        });
    let receipt_json = unsloppy_report::builder::receipt_to_json(&base_receipt)
        .expect("serialize verification receipt");
    fs::write(dir.join(".unsloppy/receipt.json"), &receipt_json).expect("write test fixture file");
    fs::write(dir.join(".unsloppy/base.json"), &receipt_json).expect("write test fixture file");

    let (client_stream, server_stream) = tokio::io::duplex(256 * 1024);
    let (server_read, server_write) = tokio::io::split(server_stream);
    let (client_read, mut client_write) = tokio::io::split(client_stream);
    let mut reader = BufReader::new(client_read);

    let server = UnsloppyMcpServer::new(ALL_PACKS, sample_helps());
    let server_task =
        tokio::spawn(async move { serve_on(server, (server_read, server_write)).await });

    let _init = send_and_recv(
        &mut client_write,
        &mut reader,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test-client","version":"1.0.0"}}}"#,
    )
    .await
    .expect("exchange JSON-RPC message with MCP server");
    client_write
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .expect("write bytes to stream");
    client_write.flush().await.expect("flush output stream");

    let deps_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "unsloppy_deps", "arguments": { "cwd": dir.to_string_lossy() } }
    })
    .to_string();
    let deps_resp = send_and_recv(&mut client_write, &mut reader, &deps_req)
        .await
        .expect("exchange JSON-RPC message with MCP server");
    assert!(deps_resp["result"]["isError"] != Value::Bool(true));
    assert_eq!(
        deps_resp["result"]["structuredContent"]["total_packages"],
        2
    );
    assert!(
        deps_resp["result"]["structuredContent"]["declared_features"]["demo"]
            .as_array()
            .is_some_and(|f| f.iter().any(|v| v == "async_io"))
    );

    let timings_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "unsloppy_timings",
            "arguments": {
                "cwd": dir.to_string_lossy(),
                "file": timing_html.to_string_lossy()
            }
        }
    })
    .to_string();
    let timings_resp = send_and_recv(&mut client_write, &mut reader, &timings_req)
        .await
        .expect("exchange JSON-RPC message with MCP server");
    assert!(timings_resp["result"]["isError"] != Value::Bool(true));
    assert_eq!(
        timings_resp["result"]["structuredContent"]["slowest_units"][0]["name"],
        "syn"
    );
    assert_eq!(
        timings_resp["result"]["structuredContent"]["slowest_units"][0]["is_duplicate_in_lock"],
        Value::Bool(true)
    );

    let inspect_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": { "name": "unsloppy_inspect", "arguments": { "cwd": dir.to_string_lossy() } }
    })
    .to_string();
    let inspect_resp = send_and_recv(&mut client_write, &mut reader, &inspect_req)
        .await
        .expect("exchange JSON-RPC message with MCP server");
    assert!(inspect_resp["result"]["isError"] != Value::Bool(true));
    assert_eq!(
        inspect_resp["result"]["structuredContent"]["mode"],
        "single"
    );

    let diff_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "unsloppy_inspect",
            "arguments": {
                "cwd": dir.to_string_lossy(),
                "base": ".unsloppy/base.json",
                "head": ".unsloppy/receipt.json"
            }
        }
    })
    .to_string();
    let diff_resp = send_and_recv(&mut client_write, &mut reader, &diff_req)
        .await
        .expect("exchange JSON-RPC message with MCP server");
    assert!(diff_resp["result"]["isError"] != Value::Bool(true));
    assert_eq!(diff_resp["result"]["structuredContent"]["mode"], "diff");
    assert_eq!(
        diff_resp["result"]["structuredContent"]["regressed"],
        Value::Bool(false)
    );

    drop(client_write);
    drop(reader);
    let _ = server_task.await;
}

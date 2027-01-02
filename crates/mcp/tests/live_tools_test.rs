//! End-to-end `rmcp` protocol and workspace tests for the 5 live MCP tools and `unsloppy://live/*` resources.

use std::fs;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use unsloppy_engine::pack::LanguagePack;
use unsloppy_lang_go::GoPack;
use unsloppy_lang_rust::RustPack;
use unsloppy_lang_ts::TypeScriptPack;
use unsloppy_lang_wire::WirePack;
use unsloppy_mcp::live::{LIVE_DIAGNOSTICS_URI_PREFIX, LIVE_SUMMARY_URI};
use unsloppy_mcp::{UnsloppyMcpServer, serve_on};

static RUST_PACK: RustPack = RustPack;
static GO_PACK: GoPack = GoPack;
static TS_PACK: TypeScriptPack = TypeScriptPack;
static WIRE_PACK: WirePack = WirePack;
static ALL_PACKS: &[&dyn LanguagePack] = &[&RUST_PACK, &GO_PACK, &TS_PACK, &WIRE_PACK];

async fn send_and_recv(
    writer: &mut tokio::io::WriteHalf<tokio::io::DuplexStream>,
    reader: &mut BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    req: &Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    let line = req.to_string();
    writer.write_all(line.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    writer.flush().await?;

    loop {
        let mut reply = String::new();
        reader.read_line(&mut reply).await?;
        let parsed: Value = serde_json::from_str(&reply)?;
        if parsed.get("id").is_some() {
            return Ok(parsed);
        }
    }
}

#[tokio::test]
async fn live_tools_and_resources_roundtrip_over_mcp_duplex() {
    let temp = tempfile::tempdir().expect("create temp workspace");
    let root = temp.path();
    fs::create_dir_all(root.join("src")).expect("create src directory");
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"livedemo\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("write Cargo.toml");
    fs::write(
        root.join("src/lib.rs"),
        "pub fn clean(v: Option<i32>) -> i32 { v.unwrap_or(0) }\n",
    )
    .expect("write src/lib.rs");

    let (client_stream, server_stream) = tokio::io::duplex(256 * 1024);
    let (server_read, server_write) = tokio::io::split(server_stream);
    let (client_read, mut client_write) = tokio::io::split(client_stream);
    let mut reader = BufReader::new(client_read);

    let server = UnsloppyMcpServer::new(ALL_PACKS, Vec::new());
    let server_task =
        tokio::spawn(async move { serve_on(server, (server_read, server_write)).await });

    let init = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "live-test", "version": "1.0.0" }
            }
        }),
    )
    .await
    .expect("initialize MCP session");
    assert!(init["result"]["capabilities"]["resources"].is_object());
    assert_eq!(
        init["result"]["capabilities"]["resources"]["subscribe"],
        Value::Bool(true)
    );

    client_write
        .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
        .await
        .expect("write initialized notification");
    client_write.flush().await.expect("flush initialized");

    let templates = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({ "jsonrpc": "2.0", "id": 2, "method": "resources/templates/list", "params": {} }),
    )
    .await
    .expect("list resource templates");
    assert!(
        templates["result"]["resourceTemplates"]
            .as_array()
            .is_some_and(|arr| arr
                .iter()
                .any(|t| { t["uriTemplate"] == format!("{LIVE_DIAGNOSTICS_URI_PREFIX}{{path}}") }))
    );

    let sub_summary = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/subscribe",
            "params": { "uri": LIVE_SUMMARY_URI }
        }),
    )
    .await
    .expect("subscribe to summary resource");
    assert!(sub_summary.get("error").is_none(), "{sub_summary:?}");

    let bad_buf = concat!("pub fn bad(v: Option<i32>) -> i32 { v.", "unwrap() }\n");
    let check_buf = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "unsloppy_live_check_buffer",
                "arguments": {
                    "cwd": root.to_string_lossy(),
                    "path": "src/lib.rs",
                    "content": bad_buf,
                    "cursor_line": 1,
                    "include_fixes": true,
                    "action": "open"
                }
            }
        }),
    )
    .await
    .expect("call unsloppy_live_check_buffer");
    assert!(check_buf["result"]["isError"] != Value::Bool(true));
    assert_eq!(
        check_buf["result"]["structuredContent"]["overlay_active"],
        Value::Bool(true)
    );
    assert!(
        check_buf["result"]["structuredContent"]["errors"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    assert!(
        check_buf["result"]["structuredContent"]["fixes"]
            .as_array()
            .is_some_and(|arr| !arr.is_empty())
    );

    let diags = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "unsloppy_live_diagnostics",
                "arguments": { "cwd": root.to_string_lossy(), "path": "src/lib.rs" }
            }
        }),
    )
    .await
    .expect("call unsloppy_live_diagnostics");
    assert!(diags["result"]["isError"] != Value::Bool(true));
    assert!(
        diags["result"]["structuredContent"]["total_diagnostics"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );

    let suggest = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "unsloppy_live_suggest_fix",
                "arguments": {
                    "cwd": root.to_string_lossy(),
                    "path": "src/lib.rs",
                    "line": 1
                }
            }
        }),
    )
    .await
    .expect("call unsloppy_live_suggest_fix");
    assert!(suggest["result"]["isError"] != Value::Bool(true));
    assert!(
        suggest["result"]["structuredContent"]["total_proposals"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );

    let hover = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "unsloppy_live_hover_rule",
                "arguments": {
                    "cwd": root.to_string_lossy(),
                    "path": "src/lib.rs",
                    "line": 1
                }
            }
        }),
    )
    .await
    .expect("call unsloppy_live_hover_rule");
    assert!(hover["result"]["isError"] != Value::Bool(true));
    assert!(
        hover["result"]["structuredContent"]["active_diagnostics"]
            .as_array()
            .is_some_and(|arr| !arr.is_empty())
    );

    let watch_refresh = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "unsloppy_live_watch",
                "arguments": { "cwd": root.to_string_lossy(), "action": "refresh" }
            }
        }),
    )
    .await
    .expect("call unsloppy_live_watch");
    assert!(watch_refresh["result"]["isError"] != Value::Bool(true));
    assert_eq!(
        watch_refresh["result"]["structuredContent"]["watching"],
        Value::Bool(false)
    );

    let resources = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({ "jsonrpc": "2.0", "id": 9, "method": "resources/list", "params": {} }),
    )
    .await
    .expect("list live resources");
    let res_arr = resources["result"]["resources"]
        .as_array()
        .expect("resources array");
    assert!(res_arr.iter().any(|r| r["uri"] == LIVE_SUMMARY_URI));
    let file_uri = format!("{LIVE_DIAGNOSTICS_URI_PREFIX}src/lib.rs");
    assert!(res_arr.iter().any(|r| r["uri"] == file_uri));

    let read_summary = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "resources/read",
            "params": { "uri": LIVE_SUMMARY_URI }
        }),
    )
    .await
    .expect("read live summary resource");
    let summary_text = read_summary["result"]["contents"][0]["text"]
        .as_str()
        .expect("summary text");
    assert!(summary_text.contains("livedemo") || summary_text.contains("src/lib.rs"));

    let read_file = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "resources/read",
            "params": { "uri": file_uri }
        }),
    )
    .await
    .expect("read live file resource");
    let file_text = read_file["result"]["contents"][0]["text"]
        .as_str()
        .expect("file resource text");
    assert!(file_text.contains("virtual_overlay"));

    let html_buf = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "unsloppy_live_check_buffer",
                "arguments": {
                    "cwd": root.to_string_lossy(),
                    "path": "web/index.html",
                    "content": "<!doctype html>\n<html lang=\"en\">\n<head>\n  <title>Live HTML</title>\n  <meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'self'\">\n</head>\n<body>\n  <img src=\"a.png\">\n  <script>alert(1)</script>\n</body>\n</html>\n"
                }
            }
        }),
    )
    .await
    .expect("check HTML buffer via BarrierLab");
    assert!(html_buf["result"]["isError"] != Value::Bool(true));
    let html_diags = html_buf["result"]["structuredContent"]["diagnostics"]
        .as_array()
        .expect("html diagnostics array");
    assert!(
        html_diags.iter().any(|d| d["rule_id"]
            .as_str()
            .is_some_and(|r| r.starts_with("UI_A11Y_") || r.starts_with("UI_HTML_"))),
        "expected BarrierLab UI_A11Y_* or UI_HTML_* diagnostic, got {html_diags:?}"
    );

    let unsub = send_and_recv(
        &mut client_write,
        &mut reader,
        &json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "resources/unsubscribe",
            "params": { "uri": LIVE_SUMMARY_URI }
        }),
    )
    .await
    .expect("unsubscribe from summary resource");
    assert!(unsub.get("error").is_none(), "{unsub:?}");

    drop(client_write);
    drop(reader);
    let _ = server_task.await;
}

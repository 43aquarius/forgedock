pub mod approval;
pub mod events;
pub mod mesh;

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Html,
    routing::{get, post},
    Json, Router,
};
use events::{handle_sse_events, ConsoleEvent};
use fd_core::{resolve_safe_path, PolicyEngine};
use fd_mcp_proxy::{skills::SkillLoader, upstream::McpAggregator};
use fd_protocol::{core_tool_schemas, JsonRpcRequest, JsonRpcResponse, RiskLevel};
use fd_storage::Storage;
use fd_tools_dev::job::JobManager;
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc, time::Instant};
use tokio::sync::broadcast;
use uuid::Uuid;

#[derive(Clone)]
pub struct HubState {
    pub workspace_root: PathBuf,
    pub bearer_token: String,
    pub storage: Storage,
    pub policy: Arc<PolicyEngine>,
    pub jobs: JobManager,
    pub nodes: mesh::NodeRegistry,
    pub approvals: approval::ApprovalManager,
    pub skills: SkillLoader,
    pub mcp_proxy: McpAggregator,
    pub event_tx: broadcast::Sender<ConsoleEvent>,
}

pub fn build_router(state: HubState) -> Router {
    Router::new()
        .route("/", get(serve_console_html))
        .route("/health", get(|| async { Json(json!({"status": "ok"})) }))
        .route("/mcp", post(handle_mcp_post))
        .route("/ws/node", get(mesh::handle_node_ws))
        .route("/api/events", get(handle_sse_events))
        .route("/api/jobs/{id}/kill", post(handle_kill_job))
        .route("/api/approvals/{id}/decide", post(approval::handle_decide_approval))
        .with_state(state)
}

async fn handle_kill_job(
    State(state): State<HubState>,
    Path(job_id): Path<String>,
) -> Json<Value> {
    match state.jobs.kill(&job_id).await {
        Ok(v) => Json(v),
        Err(e) => Json(json!({ "error": e.to_string() })),
    }
}

async fn handle_mcp_post(
    State(state): State<HubState>,
    headers: HeaderMap,
    Json(req): Json<JsonRpcRequest>,
) -> Result<Json<JsonRpcResponse>, StatusCode> {
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
    if auth != format!("Bearer {}", state.bearer_token) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let session_id = headers
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("default_session");

    let resp = match req.method.as_str() {
        "initialize" => JsonRpcResponse::ok(
            req.id,
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "ForgeDock", "version": "0.1.0" }
            }),
        ),
        "tools/list" => {
            let mut tools = core_tool_schemas();
            tools.extend(state.mcp_proxy.list_aggregated_tools().await);
            JsonRpcResponse::ok(req.id, json!({ "tools": tools }))
        }
        "tools/call" => dispatch_tool(&state, session_id, req.id, &req.params).await,
        _ => JsonRpcResponse::err(req.id, -32601, format!("Method not found: {}", req.method)),
    };

    Ok(Json(resp))
}

async fn dispatch_tool(
    state: &HubState,
    session_id: &str,
    id: Option<Value>,
    params: &Value,
) -> JsonRpcResponse {
    let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
    let target_node = args.get("node").and_then(|v| v.as_str()).unwrap_or("local");

    let event_id = format!("evt_{}", &Uuid::new_v4().simple().to_string()[..10]);
    let risk = state.policy.evaluate(tool_name, &args);
    let started = Instant::now();

    let _ = state.event_tx.send(ConsoleEvent::ToolStarted {
        event_id: event_id.clone(),
        session_id: session_id.to_string(),
        node_id: target_node.to_string(),
        tool: tool_name.to_string(),
        risk: format!("{:?}", risk),
    });

    if risk == RiskLevel::L2 {
        let summary = serde_json::to_string(&args).unwrap_or_default();
        if let Err(e) = state
            .approvals
            .request_or_bypass(state, session_id, target_node, tool_name, &summary)
            .await
        {
            return JsonRpcResponse::ok(
                id,
                json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            );
        }
    }

    let exec_res: anyhow::Result<String> = if target_node != "local"
        && matches!(
            tool_name,
            "fs_read" | "fs_patch" | "git_status_diff" | "shell_exec" | "job_poll" | "job_kill"
        ) {
        state
            .nodes
            .invoke_remote(target_node, session_id, tool_name, args.clone())
            .await
            .map(|v| v.as_str().map(|s| s.to_string()).unwrap_or_else(|| v.to_string()))
    } else if tool_name.starts_with("mcp__") {
        state
            .mcp_proxy
            .call_aggregated(tool_name, args.clone())
            .await
            .map(|v| v.to_string())
    } else {
        match tool_name {
            "fs_read" => fd_tools_dev::exec_fs_read(&state.workspace_root, &args).await,
            "fs_patch" => fd_tools_dev::exec_fs_patch(&state.workspace_root, &args).await,
            "git_status_diff" => fd_tools_dev::exec_git_status_diff(&state.workspace_root, &args).await,
            "shell_exec" => {
                let cmd = args["command"].as_str().unwrap_or("");
                let timeout = args.get("timeout_sec").and_then(|v| v.as_u64()).unwrap_or(15).min(60);
                let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
                    Some(sub) => match resolve_safe_path(&state.workspace_root, sub) {
                        Ok(p) => p,
                        Err(e) => return JsonRpcResponse::ok(id, json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] })),
                    },
                    None => state.workspace_root.clone(),
                };
                state.jobs.spawn_and_wait(cmd, &cwd, timeout).await.map(|v| v.to_string())
            }
            "job_poll" => {
                let jid = args["job_id"].as_str().unwrap_or("");
                let after = args.get("after_seq").and_then(|v| v.as_u64()).unwrap_or(0);
                state.jobs.poll(jid, after).await.map(|v| v.to_string())
            }
            "job_kill" => {
                let jid = args["job_id"].as_str().unwrap_or("");
                state.jobs.kill(jid).await.map(|v| v.to_string())
            }
            "artifact_read" => {
                let aid = args["artifact_id"].as_str().unwrap_or("");
                let off = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let lim = args.get("limit").and_then(|v| v.as_u64()).unwrap_or(4000) as usize;
                state.storage.read_artifact(aid, off, lim).await
            }
            "cluster_list_nodes" => Ok(state.nodes.list_nodes().await.to_string()),
            "skill_list" => state.skills.list().map(|v| serde_json::to_string_pretty(&v).unwrap()),
            "skill_load" => state.skills.load(args["name"].as_str().unwrap_or("")),
            "browser_navigate_snapshot" => {
                let url = args["url"].as_str().unwrap_or("");
                let port = args.get("debug_port").and_then(|v| v.as_u64()).unwrap_or(9222) as u16;
                fd_tools_browser::browser_navigate_and_snapshot(port, url)
                    .await
                    .map(|v| v.to_string())
            }
            _ => Err(anyhow::anyhow!("Unknown tool: {}", tool_name)),
        }
    };

    let duration_ms = started.elapsed().as_millis() as u64;
    match exec_res {
        Ok(raw) => {
            let text = state.storage.maybe_offload(session_id, "stdout", raw).await.unwrap_or_default();
            let _ = state.event_tx.send(ConsoleEvent::ToolFinished {
                event_id,
                session_id: session_id.to_string(),
                tool: tool_name.to_string(),
                ok: true,
                duration_ms,
                summary: text.chars().take(160).collect(),
            });
            JsonRpcResponse::ok(id, json!({ "content": [{ "type": "text", "text": text }] }))
        }
        Err(e) => {
            let _ = state.event_tx.send(ConsoleEvent::ToolFinished {
                event_id,
                session_id: session_id.to_string(),
                tool: tool_name.to_string(),
                ok: false,
                duration_ms,
                summary: e.to_string(),
            });
            JsonRpcResponse::ok(
                id,
                json!({ "isError": true, "content": [{ "type": "text", "text": e.to_string() }] }),
            )
        }
    }
}

async fn serve_console_html() -> Html<&'static str> {
    Html(r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8"><title>ForgeDock Runtime Console</title>
<style>
  body { margin:0; background:#0d1117; color:#c9d1d9; font-family:ui-monospace,Consolas,monospace; font-size:13px; }
  header { padding:12px 16px; border-bottom:1px solid #30363d; display:flex; justify-content:space-between; }
  #feed { padding:12px 16px; display:flex; flex-direction:column; gap:8px; }
  .row { padding:8px 12px; border-left:3px solid #30363d; background:#161b22; white-space:pre-wrap; }
  .tool_started { border-color:#58a6ff; }
  .tool_finished { border-color:#3fb950; }
  .approval_requested { border-color:#d29922; background:#2b2111; }
  .job_log { border-color:#8b949e; font-size:12px; }
  button { margin-right:8px; margin-top:6px; padding:4px 10px; cursor:pointer; border:1px solid #30363d; background:#21262d; color:#c9d1d9; }
</style>
</head>
<body>
  <header><strong>ForgeDock Runtime Console</strong><span id="st">Connecting...</span></header>
  <div id="feed"></div>
<script>
  const feed = document.getElementById('feed');
  const st = document.getElementById('st');
  const es = new EventSource('/api/events');
  es.onopen = () => st.textContent = 'Live (SSE)';
  es.onerror = () => st.textContent = 'Reconnecting...';
  async function decide(id, decision, el) {
    await fetch('/api/approvals/' + id + '/decide', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ decision })
    });
    el.querySelectorAll('button').forEach(b => b.disabled = true);
  }
  es.addEventListener('console', e => {
    const d = JSON.parse(e.data);
    const el = document.createElement('div');
    el.className = 'row ' + d.type;
    el.textContent = `[${new Date().toLocaleTimeString()}] ${d.type.toUpperCase()} ` + JSON.stringify(d);
    if (d.type === 'approval_requested') {
      const box = document.createElement('div');
      [['approved_once','批准一次'], ['approved_session','本会话放行'], ['rejected','拒绝']].forEach(([val, label]) => {
        const btn = document.createElement('button');
        btn.textContent = label;
        btn.onclick = () => decide(d.approval_id, val, el);
        box.appendChild(btn);
      });
      el.appendChild(box);
    }
    feed.prepend(el);
  });
</script>
</body>
</html>"#)
}

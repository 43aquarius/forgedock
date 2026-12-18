use anyhow::{anyhow, Result};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::StatusCode,
    response::IntoResponse,
};
use fd_protocol::MeshFrame;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::sync::{mpsc, oneshot, RwLock};
use uuid::Uuid;

use crate::HubState;

#[derive(Clone)]
pub struct ConnectedNode {
    pub id: String,
    pub os: String,
    pub arch: String,
    pub tx: mpsc::UnboundedSender<MeshFrame>,
}

#[derive(Clone, Default)]
pub struct NodeRegistry {
    nodes: Arc<RwLock<HashMap<String, ConnectedNode>>>,
    pending: Arc<RwLock<HashMap<String, oneshot::Sender<Result<Value>>>>>,
}

impl NodeRegistry {
    pub async fn list_nodes(&self) -> Value {
        let map = self.nodes.read().await;
        let mut list: Vec<Value> = vec![json!({
            "id": "local",
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "status": "online"
        })];
        for n in map.values() {
            list.push(json!({ "id": n.id, "os": n.os, "arch": n.arch, "status": "online" }));
        }
        json!(list)
    }

    pub async fn invoke_remote(
        &self,
        node_id: &str,
        session_id: &str,
        tool: &str,
        args: Value,
    ) -> Result<Value> {
        let tx = {
            let map = self.nodes.read().await;
            map.get(node_id)
                .ok_or_else(|| anyhow!("Node '{}' is offline or not registered", node_id))?
                .tx
                .clone()
        };

        let req_id = Uuid::new_v4().to_string();
        let (resp_tx, resp_rx) = oneshot::channel();
        self.pending.write().await.insert(req_id.clone(), resp_tx);

        tx.send(MeshFrame::ToolInvoke {
            req_id: req_id.clone(),
            session_id: session_id.to_string(),
            tool: tool.to_string(),
            args,
        })
        .map_err(|_| anyhow!("Failed to send frame to node '{}'", node_id))?;

        match tokio::time::timeout(Duration::from_secs(65), resp_rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(anyhow!("Node '{}' disconnected during tool execution", node_id)),
            Err(_) => {
                self.pending.write().await.remove(&req_id);
                Err(anyhow!("Remote tool call timed out on node '{}'", node_id))
            }
        }
    }

    async fn resolve_pending(&self, req_id: &str, ok: bool, content: Value) {
        if let Some(tx) = self.pending.write().await.remove(req_id) {
            let res = if ok {
                Ok(content)
            } else {
                Err(anyhow!("{}", content.as_str().unwrap_or("remote error")))
            };
            let _ = tx.send(res);
        }
    }
}

#[derive(Deserialize)]
pub struct NodeConnectQuery {
    pub node_id: String,
    pub os: String,
    pub arch: String,
    pub token: String,
}

pub async fn handle_node_ws(
    ws: WebSocketUpgrade,
    Query(q): Query<NodeConnectQuery>,
    State(state): State<HubState>,
) -> Result<impl IntoResponse, StatusCode> {
    if !fd_core::constant_time_eq(q.token.as_bytes(), state.bearer_token.as_bytes()) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(ws.on_upgrade(move |socket| serve_node_socket(socket, q, state)))
}

async fn serve_node_socket(socket: WebSocket, q: NodeConnectQuery, state: HubState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<MeshFrame>();

    state.nodes.nodes.write().await.insert(
        q.node_id.clone(),
        ConnectedNode {
            id: q.node_id.clone(),
            os: q.os.clone(),
            arch: q.arch.clone(),
            tx,
        },
    );
    tracing::info!("Node connected: {} ({}/{})", q.node_id, q.os, q.arch);

    let write_task = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            if let Ok(text) = serde_json::to_string(&frame) {
                if ws_tx.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
        }
    });

    while let Some(Ok(msg)) = ws_rx.next().await {
        if let Message::Text(text) = msg {
            if let Ok(frame) = serde_json::from_str::<MeshFrame>(&text) {
                if let MeshFrame::ToolResult { req_id, ok, content } = frame {
                    state.nodes.resolve_pending(&req_id, ok, content).await;
                }
            }
        }
    }

    write_task.abort();
    state.nodes.nodes.write().await.remove(&q.node_id);
    tracing::warn!("Node disconnected: {}", q.node_id);
}

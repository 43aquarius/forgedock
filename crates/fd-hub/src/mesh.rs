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
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{mpsc, oneshot, RwLock};
use uuid::Uuid;

use crate::HubState;

#[derive(Clone)]
pub struct ConnectedNode {
    pub id: String,
    pub os: String,
    pub arch: String,
    pub conn_id: Uuid,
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
    if !state.auth.verify_node(&q.token) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(ws.on_upgrade(move |socket| serve_node_socket(socket, q, state)))
}

async fn serve_node_socket(socket: WebSocket, q: NodeConnectQuery, state: HubState) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<MeshFrame>();
    let conn_id = Uuid::new_v4();

    state.nodes.nodes.write().await.insert(
        q.node_id.clone(),
        ConnectedNode {
            id: q.node_id.clone(),
            os: q.os.clone(),
            arch: q.arch.clone(),
            conn_id,
            tx,
        },
    );
    tracing::info!("Node connected: {} ({}/{})", q.node_id, q.os, q.arch);

    let (write_dead_tx, mut write_dead_rx) = oneshot::channel::<()>();
    let write_task = tokio::spawn(async move {
        let mut keepalive = tokio::time::interval(Duration::from_secs(25));
        keepalive.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        keepalive.tick().await;
        loop {
            tokio::select! {
                maybe_frame = rx.recv() => {
                    match maybe_frame {
                        Some(frame) => {
                            if let Ok(text) = serde_json::to_string(&frame) {
                                if ws_tx.send(Message::Text(text.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        None => break,
                    }
                }
                _ = keepalive.tick() => {
                    let ts = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0);
                    let hb = MeshFrame::Heartbeat {
                        node_id: "hub".to_string(),
                        ts,
                    };
                    if let Ok(text) = serde_json::to_string(&hb) {
                        if ws_tx.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
        }
        let _ = write_dead_tx.send(());
    });

    let mut saw_keepalive = q.os.eq_ignore_ascii_case("android");
    let read_timeout = Duration::from_secs(70);
    loop {
        let next_item = tokio::select! {
            _ = &mut write_dead_rx => {
                tracing::warn!("Node '{}' write loop ended, closing stale connection", q.node_id);
                break;
            }
            res = tokio::time::timeout(read_timeout, ws_rx.next()) => res,
        };

        match next_item {
            Ok(Some(Ok(msg))) => match msg {
                Message::Text(text) => {
                    if let Ok(frame) = serde_json::from_str::<MeshFrame>(&text) {
                        match frame {
                            MeshFrame::ToolResult { req_id, ok, content } => {
                                state.nodes.resolve_pending(&req_id, ok, content).await;
                            }
                            MeshFrame::Heartbeat { .. } => {
                                saw_keepalive = true;
                            }
                            _ => {}
                        }
                    }
                }
                Message::Ping(_) | Message::Pong(_) => {
                    saw_keepalive = true;
                }
                Message::Close(_) => break,
                _ => {}
            },
            Ok(Some(Err(e))) => {
                tracing::warn!("Node '{}' websocket error: {}", q.node_id, e);
                break;
            }
            Ok(None) => break,
            Err(_) => {
                if saw_keepalive {
                    tracing::warn!(
                        "Node '{}' idle timeout ({}s without heartbeat/ping), evicting zombie connection",
                        q.node_id,
                        read_timeout.as_secs()
                    );
                    break;
                }
            }
        }
    }

    write_task.abort();
    {
        let mut map = state.nodes.nodes.write().await;
        if map.get(&q.node_id).map(|n| n.conn_id) == Some(conn_id) {
            map.remove(&q.node_id);
            tracing::warn!("Node disconnected: {}", q.node_id);
        } else {
            tracing::info!(
                "Stale connection closed for node '{}' (already replaced by newer connection)",
                q.node_id
            );
        }
    }
}

use anyhow::{anyhow, Result};
use axum::{
    extract::{Path, State},
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::sync::{oneshot, RwLock};
use uuid::Uuid;

use crate::{events::ConsoleEvent, HubState};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalDecision {
    ApprovedOnce,
    ApprovedSession,
    ApprovedNode,
    Rejected,
}

#[derive(Debug, Deserialize)]
pub struct DecidePayload {
    pub decision: ApprovalDecision,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SetNodeTrustPayload {
    pub trusted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingApprovalInfo {
    pub approval_id: String,
    pub session_id: String,
    pub node_id: String,
    pub tool: String,
    pub args_summary: String,
    pub is_sensitive_guard: bool,
}

struct PendingEntry {
    info: PendingApprovalInfo,
    tx: oneshot::Sender<(ApprovalDecision, Option<String>)>,
}

#[derive(Clone, Default)]
pub struct ApprovalManager {
    pending: Arc<RwLock<HashMap<String, PendingEntry>>>,
    session_allowlist: Arc<RwLock<HashSet<(String, String)>>>,
    trusted_nodes: Arc<RwLock<HashSet<String>>>,
}

impl ApprovalManager {
    pub fn with_trusted_nodes<I: IntoIterator<Item = String>>(nodes: I) -> Self {
        Self {
            pending: Arc::new(RwLock::new(HashMap::new())),
            session_allowlist: Arc::new(RwLock::new(HashSet::new())),
            trusted_nodes: Arc::new(RwLock::new(nodes.into_iter().collect())),
        }
    }

    pub async fn is_node_trusted(&self, node_id: &str) -> bool {
        self.trusted_nodes.read().await.contains(node_id)
    }

    pub async fn list_trusted_nodes(&self) -> Vec<String> {
        let mut nodes: Vec<String> = self.trusted_nodes.read().await.iter().cloned().collect();
        nodes.sort();
        nodes
    }

    /// Enable or disable permanent L2 auto-approval for `node_id`.
    /// When enabled, any currently pending non-sensitive-guard L2 approvals for that node
    /// are immediately approved and returns how many were auto-approved.
    pub async fn set_node_trusted(&self, node_id: &str, trusted: bool) -> usize {
        if trusted {
            self.trusted_nodes.write().await.insert(node_id.to_string());
            let mut map = self.pending.write().await;
            let keys: Vec<String> = map
                .iter()
                .filter(|(_, e)| e.info.node_id == node_id && !e.info.is_sensitive_guard)
                .map(|(k, _)| k.clone())
                .collect();
            let mut approved = 0;
            for k in keys {
                if let Some(entry) = map.remove(&k) {
                    let _ = entry.tx.send((ApprovalDecision::ApprovedOnce, None));
                    approved += 1;
                }
            }
            approved
        } else {
            self.trusted_nodes.write().await.remove(node_id);
            0
        }
    }

    pub async fn list_pending(&self) -> Vec<PendingApprovalInfo> {
        self.pending
            .read()
            .await
            .values()
            .map(|e| e.info.clone())
            .collect()
    }

    pub async fn request_or_bypass(
        &self,
        state: &HubState,
        session_id: &str,
        node_id: &str,
        tool: &str,
        args_summary: &str,
    ) -> Result<()> {
        if self.is_node_trusted(node_id).await {
            return Ok(());
        }
        if self
            .session_allowlist
            .read()
            .await
            .contains(&(session_id.to_string(), tool.to_string()))
        {
            return Ok(());
        }

        let approval_id = format!("apr_{}", &Uuid::new_v4().simple().to_string()[..10]);
        let (tx, rx) = oneshot::channel();
        let info = PendingApprovalInfo {
            approval_id: approval_id.clone(),
            session_id: session_id.to_string(),
            node_id: node_id.to_string(),
            tool: tool.to_string(),
            args_summary: args_summary.to_string(),
            is_sensitive_guard: false,
        };
        self.pending
            .write()
            .await
            .insert(approval_id.clone(), PendingEntry { info, tx });

        let _ = state.event_tx.send(ConsoleEvent::ApprovalRequested {
            approval_id: approval_id.clone(),
            session_id: session_id.to_string(),
            node_id: node_id.to_string(),
            tool: tool.to_string(),
            args_summary: args_summary.to_string(),
        });

        let outcome = tokio::time::timeout(Duration::from_secs(120), rx).await;
        self.pending.write().await.remove(&approval_id);

        match outcome {
            Ok(Ok((ApprovalDecision::ApprovedOnce, _))) => Ok(()),
            Ok(Ok((ApprovalDecision::ApprovedSession, _))) => {
                self.session_allowlist
                    .write()
                    .await
                    .insert((session_id.to_string(), tool.to_string()));
                Ok(())
            }
            Ok(Ok((ApprovalDecision::ApprovedNode, _))) => {
                let _ = state.storage.set_node_trusted(node_id, true).await;
                self.set_node_trusted(node_id, true).await;
                Ok(())
            }
            Ok(Ok((ApprovalDecision::Rejected, note))) => Err(anyhow!(
                "[REJECTED BY HUMAN] {}",
                note.unwrap_or_else(|| "User denied this L2 operation.".into())
            )),
            Ok(Err(_)) => Err(anyhow!("[APPROVAL CANCELLED] Channel closed.")),
            Err(_) => Err(anyhow!("[APPROVAL TIMEOUT] No human response within 120s.")),
        }
    }

    /// Force a single-use human approval (never consults or populates session_allowlist or trusted_nodes).
    /// Used by the on-device SensitiveScreenGuard so payment/auth confirmations cannot be bypassed.
    pub async fn request_once(
        &self,
        state: &HubState,
        session_id: &str,
        node_id: &str,
        tool: &str,
        args_summary: &str,
    ) -> Result<()> {
        let approval_id = format!("apr_{}", &Uuid::new_v4().simple().to_string()[..10]);
        let (tx, rx) = oneshot::channel();
        let info = PendingApprovalInfo {
            approval_id: approval_id.clone(),
            session_id: session_id.to_string(),
            node_id: node_id.to_string(),
            tool: tool.to_string(),
            args_summary: args_summary.to_string(),
            is_sensitive_guard: true,
        };
        self.pending
            .write()
            .await
            .insert(approval_id.clone(), PendingEntry { info, tx });

        let _ = state.event_tx.send(ConsoleEvent::ApprovalRequested {
            approval_id: approval_id.clone(),
            session_id: session_id.to_string(),
            node_id: node_id.to_string(),
            tool: tool.to_string(),
            args_summary: args_summary.to_string(),
        });

        let outcome = tokio::time::timeout(Duration::from_secs(120), rx).await;
        self.pending.write().await.remove(&approval_id);

        match outcome {
            Ok(Ok((ApprovalDecision::ApprovedOnce, _)))
            | Ok(Ok((ApprovalDecision::ApprovedSession, _)))
            | Ok(Ok((ApprovalDecision::ApprovedNode, _))) => Ok(()),
            Ok(Ok((ApprovalDecision::Rejected, note))) => Err(anyhow!(
                "[REJECTED BY HUMAN] {}",
                note.unwrap_or_else(|| "User denied this sensitive-screen operation.".into())
            )),
            Ok(Err(_)) => Err(anyhow!("[APPROVAL CANCELLED] Channel closed.")),
            Err(_) => Err(anyhow!("[APPROVAL TIMEOUT] No human response within 120s.")),
        }
    }

    pub async fn decide(
        &self,
        approval_id: &str,
        decision: ApprovalDecision,
        note: Option<String>,
    ) -> Result<()> {
        let entry = self
            .pending
            .write()
            .await
            .remove(approval_id)
            .ok_or_else(|| anyhow!("Approval '{}' not found or already resolved", approval_id))?;
        let _ = entry.tx.send((decision, note));
        Ok(())
    }

    /// Reject all pending L2 approval prompts immediately (used by Hub emergency stop).
    pub async fn reject_all(&self, reason: &str) -> usize {
        let mut map = self.pending.write().await;
        let drained: Vec<PendingEntry> = map.drain().map(|(_, v)| v).collect();
        let count = drained.len();
        for entry in drained {
            let _ = entry
                .tx
                .send((ApprovalDecision::Rejected, Some(reason.to_string())));
        }
        count
    }
}

pub async fn handle_list_approvals(State(state): State<HubState>) -> Json<Value> {
    let pending = state.approvals.list_pending().await;
    let trusted_nodes = state.approvals.list_trusted_nodes().await;
    Json(json!({
        "pending": pending,
        "trusted_nodes": trusted_nodes
    }))
}

pub async fn handle_decide_approval(
    State(state): State<HubState>,
    Path(approval_id): Path<String>,
    Json(payload): Json<DecidePayload>,
) -> Json<Value> {
    match state
        .approvals
        .decide(&approval_id, payload.decision, payload.note)
        .await
    {
        Ok(()) => Json(json!({ "ok": true, "approval_id": approval_id })),
        Err(e) => Json(json!({ "ok": false, "error": e.to_string() })),
    }
}

pub async fn handle_list_trusted_nodes(State(state): State<HubState>) -> Json<Value> {
    let trusted_nodes = state.approvals.list_trusted_nodes().await;
    Json(json!({ "trusted_nodes": trusted_nodes }))
}

pub async fn handle_set_node_trust(
    State(state): State<HubState>,
    Path(node_id): Path<String>,
    Json(payload): Json<SetNodeTrustPayload>,
) -> Json<Value> {
    if let Err(e) = state.storage.set_node_trusted(&node_id, payload.trusted).await {
        return Json(json!({ "ok": false, "error": e.to_string() }));
    }
    let auto_approved = state
        .approvals
        .set_node_trusted(&node_id, payload.trusted)
        .await;
    let trusted_nodes = state.approvals.list_trusted_nodes().await;
    Json(json!({
        "ok": true,
        "node_id": node_id,
        "trusted": payload.trusted,
        "auto_approved": auto_approved,
        "trusted_nodes": trusted_nodes
    }))
}

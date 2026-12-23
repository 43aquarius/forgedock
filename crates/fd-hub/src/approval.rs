use anyhow::{anyhow, Result};
use axum::{extract::{Path, State}, Json};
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
    Rejected,
}

#[derive(Debug, Deserialize)]
pub struct DecidePayload {
    pub decision: ApprovalDecision,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingApprovalInfo {
    pub approval_id: String,
    pub session_id: String,
    pub node_id: String,
    pub tool: String,
    pub args_summary: String,
}

struct PendingEntry {
    info: PendingApprovalInfo,
    tx: oneshot::Sender<(ApprovalDecision, Option<String>)>,
}

#[derive(Clone, Default)]
pub struct ApprovalManager {
    pending: Arc<RwLock<HashMap<String, PendingEntry>>>,
    session_allowlist: Arc<RwLock<HashSet<(String, String)>>>,
}

impl ApprovalManager {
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
            Ok(Ok((ApprovalDecision::Rejected, note))) => Err(anyhow!(
                "[REJECTED BY HUMAN] {}",
                note.unwrap_or_else(|| "User denied this L2 operation.".into())
            )),
            Ok(Err(_)) => Err(anyhow!("[APPROVAL CANCELLED] Channel closed.")),
            Err(_) => Err(anyhow!("[APPROVAL TIMEOUT] No human response within 120s.")),
        }
    }

    /// Force a single-use human approval (never consults or populates session_allowlist).
    /// Used by the on-device SensitiveScreenGuard so payment/auth confirmations cannot be session-cached.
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
            | Ok(Ok((ApprovalDecision::ApprovedSession, _))) => Ok(()),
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
    Json(json!({ "pending": pending }))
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

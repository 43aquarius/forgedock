use axum::{
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
};
use futures::stream::Stream;
use serde::Serialize;
use std::{convert::Infallible, time::Duration};
use tokio_stream::{wrappers::BroadcastStream, StreamExt};

use crate::HubState;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ConsoleEvent {
    ToolStarted {
        event_id: String,
        session_id: String,
        node_id: String,
        tool: String,
        risk: String,
    },
    ToolFinished {
        event_id: String,
        session_id: String,
        tool: String,
        ok: bool,
        duration_ms: u64,
        summary: String,
    },
    JobLog {
        job_id: String,
        seq: u64,
        stream: String,
        text: String,
    },
    ApprovalRequested {
        approval_id: String,
        session_id: String,
        node_id: String,
        tool: String,
        args_summary: String,
    },
    EmergencyStop {
        active: bool,
        reason: String,
        killed_jobs: usize,
        rejected_approvals: usize,
    },
    AddonStatus {
        addon_id: String,
        state: String,
        detail: String,
    },
}

pub async fn handle_sse_events(
    State(state): State<HubState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = state.event_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(evt) => {
            let data = serde_json::to_string(&evt).unwrap_or_default();
            Some(Ok(Event::default().event("console").data(data)))
        }
        Err(_) => None,
    });

    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keepalive"),
    )
}

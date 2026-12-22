use anyhow::Result;
use fd_core::resolve_safe_path;
use fd_protocol::MeshFrame;
use fd_tools_dev::job::JobManager;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::{connect_async, tungstenite::Message};

pub struct RunnerConfig {
    pub hub_ws_url: String,
    pub node_id: String,
    pub token: String,
    pub workspace_root: PathBuf,
}

pub async fn run_node_loop(cfg: RunnerConfig) -> Result<()> {
    let jobs = JobManager::new(None);
    let mut backoff = Duration::from_secs(1);

    loop {
        let url = format!(
            "{}?node_id={}&os={}&arch={}&token={}",
            cfg.hub_ws_url,
            cfg.node_id,
            std::env::consts::OS,
            std::env::consts::ARCH,
            cfg.token
        );

        match connect_async(&url).await {
            Ok((ws_stream, _)) => {
                tracing::info!("Connected to Hub as node '{}'", cfg.node_id);
                backoff = Duration::from_secs(1);
                let (mut ws_tx, mut ws_rx) = ws_stream.split();
                let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Message>();
                let (write_dead_tx, mut write_dead_rx) = oneshot::channel::<()>();
                let node_id_hb = cfg.node_id.clone();

                let writer = tokio::spawn(async move {
                    let mut hb_interval = tokio::time::interval(Duration::from_secs(20));
                    hb_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                    loop {
                        tokio::select! {
                            maybe_msg = out_rx.recv() => {
                                match maybe_msg {
                                    Some(msg) => {
                                        if ws_tx.send(msg).await.is_err() {
                                            break;
                                        }
                                    }
                                    None => break,
                                }
                            }
                            _ = hb_interval.tick() => {
                                let ts = SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_secs() as i64)
                                    .unwrap_or(0);
                                let hb = MeshFrame::Heartbeat {
                                    node_id: node_id_hb.clone(),
                                    ts,
                                };
                                if let Ok(txt) = serde_json::to_string(&hb) {
                                    if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    let _ = write_dead_tx.send(());
                });

                let mut saw_hub_keepalive = false;
                loop {
                    let next_item = tokio::select! {
                        _ = &mut write_dead_rx => break,
                        item = tokio::time::timeout(Duration::from_secs(75), ws_rx.next()) => item,
                    };
                    match next_item {
                        Ok(Some(Ok(Message::Text(text)))) => {
                            if let Ok(frame) = serde_json::from_str::<MeshFrame>(&text) {
                                match frame {
                                    MeshFrame::ToolInvoke { req_id, tool, args, .. } => {
                                        let root = cfg.workspace_root.clone();
                                        let jobs_cl = jobs.clone();
                                        let tx_cl = out_tx.clone();
                                        tokio::spawn(async move {
                                            let res = execute_local_tool(&root, &jobs_cl, &tool, &args).await;
                                            let frame = match res {
                                                Ok(v) => MeshFrame::ToolResult { req_id, ok: true, content: Value::String(v) },
                                                Err(e) => MeshFrame::ToolResult { req_id, ok: false, content: Value::String(e.to_string()) },
                                            };
                                            if let Ok(txt) = serde_json::to_string(&frame) {
                                                let _ = tx_cl.send(Message::Text(txt.into()));
                                            }
                                        });
                                    }
                                    MeshFrame::Heartbeat { .. } => {
                                        saw_hub_keepalive = true;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Ok(Some(Ok(Message::Ping(payload)))) => {
                            saw_hub_keepalive = true;
                            let _ = out_tx.send(Message::Pong(payload));
                        }
                        Ok(Some(Ok(Message::Pong(_)))) => {
                            saw_hub_keepalive = true;
                        }
                        Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => break,
                        Err(_) => {
                            if saw_hub_keepalive {
                                tracing::warn!("Hub heartbeat read timeout (75s), reconnecting...");
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                writer.abort();
                tracing::warn!("Disconnected from Hub, retrying...");
            }
            Err(e) => {
                tracing::error!("Connect failed: {} (retry in {:?})", e, backoff);
            }
        }

        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

async fn execute_local_tool(root: &PathBuf, jobs: &JobManager, tool: &str, args: &Value) -> Result<String> {
    if fd_tools_desktop::is_desktop_tool(tool) {
        return fd_tools_desktop::exec_desktop_tool(tool, args).await;
    }

    match tool {
        "fs_read" => fd_tools_dev::exec_fs_read(root, args).await,
        "fs_write" => fd_tools_dev::exec_fs_write(root, args).await,
        "fs_patch" => fd_tools_dev::exec_fs_patch(root, args).await,
        "fs_delete" => fd_tools_dev::exec_fs_delete(root, args).await,
        "fs_glob" => fd_tools_dev::exec_fs_glob(root, args).await,
        "fs_grep" => fd_tools_dev::exec_fs_grep(root, args).await,
        "git_status_diff" => fd_tools_dev::exec_git_status_diff(root, args).await,
        "shell_exec" => {
            let cmd = args["command"].as_str().unwrap_or("");
            let timeout = args.get("timeout_sec").and_then(|v| v.as_u64()).unwrap_or(8).min(20);
            let cwd = match args.get("cwd").and_then(|v| v.as_str()) {
                Some(sub) => resolve_safe_path(root, sub)?,
                None => root.clone(),
            };
            jobs.spawn_and_wait(cmd, &cwd, timeout).await.map(|v| v.to_string())
        }
        "job_poll" => {
            let jid = args["job_id"].as_str().unwrap_or("");
            let after = args.get("after_seq").and_then(|v| v.as_u64()).unwrap_or(0);
            jobs.poll(jid, after).await.map(|v| v.to_string())
        }
        "job_kill" => {
            let jid = args["job_id"].as_str().unwrap_or("");
            jobs.kill(jid).await.map(|v| v.to_string())
        }
        "ops_sys_info" => fd_tools_ops::exec_ops_sys_info(args).await,
        "ops_docker_ps" => fd_tools_ops::exec_ops_docker_ps(args).await,
        "ops_docker_logs" => fd_tools_ops::exec_ops_docker_logs(args).await,
        "ops_docker_action" => fd_tools_ops::exec_ops_docker_action(args).await,
        "pc_screenshot" => fd_tools_ops::exec_pc_screenshot(root, args).await,
        "pc_clipboard" => fd_tools_ops::exec_pc_clipboard(args).await,
        "pc_open" => fd_tools_ops::exec_pc_open(args).await,
        "pc_notify" => fd_tools_ops::exec_pc_notify(args).await,
        "pc_window_list" => fd_tools_ops::exec_pc_window_list().await,
        "pc_process_kill" => fd_tools_ops::exec_pc_process_kill(args).await,
        _ => anyhow::bail!("Unsupported tool on node: {}", tool),
    }
}

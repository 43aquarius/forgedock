use anyhow::Result;
use fd_core::resolve_safe_path;
use fd_protocol::MeshFrame;
use fd_tools_dev::job::JobManager;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::{path::PathBuf, time::Duration};
use tokio::sync::mpsc;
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
                let (out_tx, mut out_rx) = mpsc::unbounded_channel::<MeshFrame>();

                let writer = tokio::spawn(async move {
                    while let Some(frame) = out_rx.recv().await {
                        if let Ok(txt) = serde_json::to_string(&frame) {
                            if ws_tx.send(Message::Text(txt.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                });

                while let Some(Ok(Message::Text(text))) = ws_rx.next().await {
                    if let Ok(MeshFrame::ToolInvoke { req_id, tool, args, .. }) =
                        serde_json::from_str::<MeshFrame>(&text)
                    {
                        let root = cfg.workspace_root.clone();
                        let jobs_cl = jobs.clone();
                        let tx_cl = out_tx.clone();
                        tokio::spawn(async move {
                            let res = execute_local_tool(&root, &jobs_cl, &tool, &args).await;
                            let frame = match res {
                                Ok(v) => MeshFrame::ToolResult { req_id, ok: true, content: Value::String(v) },
                                Err(e) => MeshFrame::ToolResult { req_id, ok: false, content: Value::String(e.to_string()) },
                            };
                            let _ = tx_cl.send(frame);
                        });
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
            let timeout = args.get("timeout_sec").and_then(|v| v.as_u64()).unwrap_or(15).min(60);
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

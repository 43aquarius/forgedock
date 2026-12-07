use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, process::Stdio, sync::Arc};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, RwLock},
};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UpstreamServerConfig {
    pub id: String,
    pub command: String,
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

struct StdioUpstream {
    _child: Child,
    stdin: Mutex<ChildStdin>,
    lines: Mutex<tokio::io::Lines<BufReader<tokio::process::ChildStdout>>>,
    next_id: Mutex<u64>,
}

impl StdioUpstream {
    async fn spawn(cfg: &UpstreamServerConfig) -> Result<Self> {
        let mut cmd = Command::new(&cfg.command);
        cmd.args(&cfg.args)
            .envs(&cfg.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        let mut child = cmd.spawn().with_context(|| format!("Failed to spawn MCP '{}'", cfg.id))?;
        let stdin = child.stdin.take().context("Missing stdin")?;
        let stdout = child.stdout.take().context("Missing stdout")?;

        let me = Self {
            _child: child,
            stdin: Mutex::new(stdin),
            lines: Mutex::new(BufReader::new(stdout).lines()),
            next_id: Mutex::new(1),
        };

        let _ = me
            .rpc(
                "initialize",
                json!({
                    "protocolVersion": "2025-03-26",
                    "capabilities": {},
                    "clientInfo": { "name": "ForgeDock-Proxy", "version": "0.1.0" }
                }),
            )
            .await?;
        Ok(me)
    }

    async fn rpc(&self, method: &str, params: Value) -> Result<Value> {
        let mut id_guard = self.next_id.lock().await;
        let id = *id_guard;
        *id_guard += 1;
        drop(id_guard);

        let req = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let mut line = serde_json::to_string(&req)?;
        line.push('\n');

        {
            let mut stdin = self.stdin.lock().await;
            stdin.write_all(line.as_bytes()).await?;
            stdin.flush().await?;
        }

        let mut lines = self.lines.lock().await;
        while let Some(resp_line) = lines.next_line().await? {
            if let Ok(v) = serde_json::from_str::<Value>(&resp_line) {
                if v.get("id").and_then(|x| x.as_u64()) == Some(id) {
                    if let Some(err) = v.get("error") {
                        return Err(anyhow!("Upstream MCP error: {}", err));
                    }
                    return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }
        Err(anyhow!("Upstream MCP closed stdout unexpectedly"))
    }
}

#[derive(Clone, Default)]
pub struct McpAggregator {
    servers: Arc<RwLock<HashMap<String, Arc<StdioUpstream>>>>,
}

impl McpAggregator {
    pub async fn mount(&self, cfg: UpstreamServerConfig) -> Result<()> {
        let client = Arc::new(StdioUpstream::spawn(&cfg).await?);
        self.servers.write().await.insert(cfg.id, client);
        Ok(())
    }

    pub async fn list_aggregated_tools(&self) -> Vec<Value> {
        let map = self.servers.read().await;
        let mut all = Vec::new();
        for (server_id, client) in map.iter() {
            if let Ok(res) = client.rpc("tools/list", json!({})).await {
                if let Some(tools) = res.get("tools").and_then(|v| v.as_array()) {
                    for t in tools {
                        let mut cloned = t.clone();
                        if let Some(name) = cloned.get("name").and_then(|v| v.as_str()) {
                            cloned["name"] = Value::String(format!("mcp__{}__{}", server_id, name));
                            all.push(cloned);
                        }
                    }
                }
            }
        }
        all
    }

    pub async fn call_aggregated(&self, full_name: &str, args: Value) -> Result<Value> {
        let rest = full_name
            .strip_prefix("mcp__")
            .ok_or_else(|| anyhow!("Not an aggregated MCP tool"))?;
        let (server_id, tool_name) = rest
            .split_once("__")
            .ok_or_else(|| anyhow!("Invalid aggregated tool name: {}", full_name))?;

        let client = self
            .servers
            .read()
            .await
            .get(server_id)
            .cloned()
            .ok_or_else(|| anyhow!("Upstream MCP '{}' not mounted", server_id))?;

        client
            .rpc("tools/call", json!({ "name": tool_name, "arguments": args }))
            .await
    }
}

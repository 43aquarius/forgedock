use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path, process::Stdio, sync::Arc};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, RwLock},
};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct UpstreamServerConfig {
    pub id: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

/// Load upstream stdio MCP server configs from a JSON file.
/// Supports both standard `{ "mcpServers": { "id": { "command", "args", "env" } } }`
/// and array `[{ "id", "command", "args", "env" }]` formats.
pub fn load_mcp_config(path: &Path) -> Result<Vec<UpstreamServerConfig>> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read MCP config file: {}", path.display()))?;
    let val: Value = serde_json::from_str(&raw)
        .with_context(|| format!("Invalid JSON in MCP config file: {}", path.display()))?;

    if let Some(obj) = val.get("mcpServers").and_then(|v| v.as_object()) {
        let mut out = Vec::with_capacity(obj.len());
        for (id, entry) in obj {
            let command = entry
                .get("command")
                .and_then(|v| v.as_str())
                .with_context(|| format!("Missing 'command' for MCP server '{}'", id))?
                .to_string();
            let args = entry
                .get("args")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            let env = entry
                .get("env")
                .and_then(|v| v.as_object())
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            out.push(UpstreamServerConfig {
                id: id.replace('-', "_"),
                command,
                args,
                env,
            });
        }
        return Ok(out);
    }

    let list: Vec<UpstreamServerConfig> = serde_json::from_value(val)
        .context("Expected either {\"mcpServers\": {...}} or an array of UpstreamServerConfig")?;
    Ok(list)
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

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn MCP '{}' ({})", cfg.id, cfg.command))?;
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
                    "clientInfo": { "name": "ForgeDock-Proxy", "version": env!("CARGO_PKG_VERSION") }
                }),
            )
            .await?;

        // Send standard MCP initialized notification
        me.notify("notifications/initialized", json!({})).await?;
        Ok(me)
    }

    async fn notify(&self, method: &str, params: Value) -> Result<()> {
        let msg = json!({ "jsonrpc": "2.0", "method": method, "params": params });
        let mut line = serde_json::to_string(&msg)?;
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin.write_all(line.as_bytes()).await?;
        stdin.flush().await?;
        Ok(())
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

    pub async fn mounted_ids(&self) -> Vec<String> {
        self.servers.read().await.keys().cloned().collect()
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
                            cloned["name"] =
                                Value::String(format!("mcp__{}__{}", server_id, name));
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

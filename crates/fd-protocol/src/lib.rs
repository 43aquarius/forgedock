use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum RiskLevel {
    L0,
    L1,
    L2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn ok(id: Option<Value>, result: Value) -> Self {
        Self { jsonrpc: "2.0".into(), id, result: Some(result), error: None }
    }
    pub fn err(id: Option<Value>, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(JsonRpcError { code, message: message.into(), data: None }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MeshFrame {
    Heartbeat { node_id: String, ts: i64 },
    ToolInvoke { req_id: String, session_id: String, tool: String, args: Value },
    ToolResult { req_id: String, ok: bool, content: Value },
    JobChunk { job_id: String, seq: u64, stream: String, data: String },
}

pub fn core_tool_schemas() -> Vec<Value> {
    vec![
        json!({
            "name": "fs_read",
            "description": "Read file content inside a registered workspace with optional line range.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string", "description": "Target node id (default: local)" },
                    "path": { "type": "string", "description": "Relative path inside workspace" },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "end_line": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "fs_patch",
            "description": "Apply an exact search-and-replace edit to a file inside the workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "path": { "type": "string" },
                    "old_text": { "type": "string" },
                    "new_text": { "type": "string" }
                },
                "required": ["path", "old_text", "new_text"]
            }
        }),
        json!({
            "name": "shell_exec",
            "description": "Execute a shell command in workspace (PowerShell on Windows, sh on Unix). Waits up to timeout_sec (default 8s, max 20s); if still running, returns a background job_id. Note: on Windows use PowerShell quoting and prefer pc_open over `start` for launching apps/URLs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "command": { "type": "string" },
                    "cwd": { "type": "string", "description": "Relative subdir inside workspace" },
                    "timeout_sec": { "type": "integer", "default": 8, "maximum": 20, "description": "Sync wait seconds before switching to background job_id (default: 8, max: 20)" }
                },
                "required": ["command"]
            }
        }),
        json!({
            "name": "job_poll",
            "description": "Poll status and incremental output of a background job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "job_id": { "type": "string" },
                    "after_seq": { "type": "integer", "default": 0 }
                },
                "required": ["job_id"]
            }
        }),
        json!({
            "name": "job_kill",
            "description": "Terminate a running background job and its entire process tree.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "job_id": { "type": "string" }
                },
                "required": ["job_id"]
            }
        }),
        json!({
            "name": "git_status_diff",
            "description": "Inspect git status and unified diff in the workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "staged": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "artifact_read",
            "description": "Read a slice of an offloaded large output artifact by id.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "artifact_id": { "type": "string" },
                    "offset": { "type": "integer", "default": 0 },
                    "limit": { "type": "integer", "default": 4000 }
                },
                "required": ["artifact_id"]
            }
        }),
        json!({
            "name": "cluster_list_nodes",
            "description": "List all connected ForgeDock nodes, their OS, status, and capabilities.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "skill_list",
            "description": "List available local skills (name and description only).",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "skill_load",
            "description": "Load full instructions and script paths for a specific skill.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" }
                },
                "required": ["name"]
            }
        }),
        json!({
            "name": "browser_navigate_snapshot",
            "description": "Navigate an attached Chrome/Edge tab via CDP and return a compact interactive DOM snapshot.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string" },
                    "debug_port": { "type": "integer", "default": 9222 },
                    "auto_launch": { "type": "boolean", "default": false, "description": "Automatically launch local Edge/Chrome with remote debugging if port is not listening" },
                    "profile_dir": { "type": "string", "description": "Optional browser user-data-dir inside workspace (default: .forgedock-browser-profile)" }
                },
                "required": ["url"]
            }
        }),
        json!({
            "name": "ops_sys_info",
            "description": "Collect host CPU, memory, disk usage, load average, uptime, and top processes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string", "description": "Target node id (default: local)" },
                    "top_processes": { "type": "integer", "default": 5, "maximum": 20 }
                }
            }
        }),
        json!({
            "name": "ops_docker_ps",
            "description": "List Docker containers on the target node.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string", "description": "Target node id (default: local)" },
                    "all": { "type": "boolean", "default": false, "description": "Include stopped containers" }
                }
            }
        }),
        json!({
            "name": "ops_docker_logs",
            "description": "Fetch recent stdout/stderr logs from a Docker container.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "container": { "type": "string", "description": "Container name or ID" },
                    "tail": { "type": "integer", "default": 100, "maximum": 1000 },
                    "timestamps": { "type": "boolean", "default": false }
                },
                "required": ["container"]
            }
        }),
        json!({
            "name": "ops_docker_action",
            "description": "Start, stop, restart, or remove a Docker container (stop/remove require L2 approval).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "container": { "type": "string" },
                    "action": { "type": "string", "enum": ["start", "stop", "restart", "remove"] },
                    "force": { "type": "boolean", "default": false }
                },
                "required": ["container", "action"]
            }
        }),
        json!({
            "name": "fs_write",
            "description": "Create or overwrite a file inside the workspace (auto-creates parent directories).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string", "description": "Target node id (default: local)" },
                    "path": { "type": "string", "description": "Relative path inside workspace" },
                    "content": { "type": "string", "description": "Full text content to write" },
                    "create_dirs": { "type": "boolean", "default": true }
                },
                "required": ["path", "content"]
            }
        }),
        json!({
            "name": "fs_delete",
            "description": "Delete a file or directory inside the workspace (requires L2 human approval).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "path": { "type": "string", "description": "Relative path inside workspace" },
                    "recursive": { "type": "boolean", "default": false }
                },
                "required": ["path"]
            }
        }),
        json!({
            "name": "fs_glob",
            "description": "Find files matching a glob pattern inside the workspace (ignores .git, node_modules, target).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "pattern": { "type": "string", "default": "**/*", "description": "Glob pattern e.g. '**/*.rs' or 'src/**/*.ts'" },
                    "path": { "type": "string", "description": "Optional relative subdirectory" },
                    "limit": { "type": "integer", "default": 200, "maximum": 1000 }
                }
            }
        }),
        json!({
            "name": "fs_grep",
            "description": "Search workspace text files using a regular expression and return compact path:line:content matches.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "pattern": { "type": "string", "description": "Regular expression pattern" },
                    "glob": { "type": "string", "description": "Optional file glob filter e.g. '**/*.rs'" },
                    "path": { "type": "string", "description": "Optional relative subdirectory" },
                    "case_insensitive": { "type": "boolean", "default": false },
                    "max_results": { "type": "integer", "default": 100, "maximum": 500 }
                },
                "required": ["pattern"]
            }
        }),
        json!({
            "name": "pc_screenshot",
            "description": "Capture the desktop screen to a PNG under .forgedock/screenshots/ and return a downscaled JPEG directly as MCP ImageContent (with change-gated frame_seq/changed/diff_score metadata).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "return_base64": { "type": "boolean", "default": true, "description": "Return compressed JPEG as MCP ImageContent (default true)" },
                    "max_edge": { "type": "integer", "default": 1280, "minimum": 320, "maximum": 4096, "description": "Max long-edge resolution in pixels" },
                    "jpeg_quality": { "type": "integer", "default": 72, "minimum": 30, "maximum": 95, "description": "JPEG quality (30..95)" }
                }
            }
        }),
        json!({
            "name": "pc_clipboard",
            "description": "Read from or write text to the OS system clipboard.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "action": { "type": "string", "enum": ["read", "write"], "default": "read" },
                    "text": { "type": "string", "description": "Text to copy when action is 'write'" }
                }
            }
        }),
        json!({
            "name": "pc_open",
            "description": "Open a URL, local file, folder, or application with the OS default handler.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "target": { "type": "string", "description": "URL, file path, folder path, or app name" },
                    "screen": { "type": "integer", "minimum": 0, "description": "Target display index (Android: 1 auto-creates VirtualDisplay)" },
                    "virtual_display": { "type": "boolean", "default": false, "description": "Launch on Android background VirtualDisplay" },
                    "mute_audio": { "type": "boolean", "default": true, "description": "Mute PLAY_AUDIO via appops when launching on Android VirtualDisplay" }
                },
                "required": ["target"]
            }
        }),
        json!({
            "name": "pc_notify",
            "description": "Display a native desktop notification toast on the target computer.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "title": { "type": "string", "default": "ForgeDock" },
                    "message": { "type": "string" }
                },
                "required": ["message"]
            }
        }),
        json!({
            "name": "pc_window_list",
            "description": "List currently open desktop application windows (PID, process name, window title).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" }
                }
            }
        }),
        json!({
            "name": "pc_process_kill",
            "description": "Terminate a running OS process by PID (requires L2 human approval).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node": { "type": "string" },
                    "pid": { "type": "integer", "description": "Process ID to terminate" },
                    "force": { "type": "boolean", "default": false }
                },
                "required": ["pid"]
            }
        })
    ]
}

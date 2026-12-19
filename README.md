<div align="center">

<img src="docs/images/hero-banner.svg" alt="ForgeDock — Full-Stack Local & Multi-Node MCP Runtime" width="100%" />

<br />

[![Release](https://img.shields.io/github/v/release/43aquarius/forgedock?style=flat-square&color=38BDF8&label=Release)](https://github.com/43aquarius/forgedock/releases/latest)
[![License](https://img.shields.io/badge/License-MIT-818CF8?style=flat-square)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.80%2B-F59E0B?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-2DD4BF?style=flat-square)](#quick-start)
[![Tools](https://img.shields.io/badge/Built--in%20Tools-41%20Native-A855F7?style=flat-square)](#built-in-tools-reference)

<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> •
  <a href="#system-architecture">Architecture</a> •
  <a href="#web-runtime-console">Console</a> •
  <a href="#connect-ai-clients">Connect AI Clients</a> •
  <a href="#multi-node-mesh">Multi-Node Mesh</a> •
  <a href="#built-in-tools-reference">41 Tools</a> •
  <a href="#faq--troubleshooting">FAQ</a>
</p>

</div>

---

## What is ForgeDock?

**ForgeDock** is a single-binary, cross-platform **MCP (Model Context Protocol) Runtime** written in Rust. It turns **ChatGPT Web**, **Gemini Web**, **Claude Desktop**, **Cursor**, or any Streamable HTTP MCP client into a full-stack local and multi-node engineering agent—with **code editing, Git, async shell jobs, native OS Accessibility-Tree desktop automation, Chrome CDP browser control, Docker operations, and human-in-the-loop (HITL) safety approvals**.

Unlike cloud-only sandboxes or API-key-hungry CLI wrappers:
- **Zero extra API token fees**: Plug directly into your existing ChatGPT or Gemini web subscription via Streamable HTTP MCP.
- **One unified binary, zero runtime dependencies**: Ships as a single self-contained Rust executable (`forgedock`) with the React Web Console, SQLite WAL engine, and embedded OS Accessibility desktop engine (`vercel-labs/agent-desktop`) compiled in.
- **Safe by default**: Every tool call is governed by **L0 / L1 / L2** risk tiers, strict workspace path isolation, and one-click Web Console approval cards for destructive actions.

---

## Key Features

| Capability | Highlights |
| :--- | :--- |
| **Code, Git & Async Shell** | Read, write, unified-diff patch, glob, regex grep, Git status/diff, and `shell_exec` with automatic 8s→async job handoff (`job_poll` / `job_kill`) and a 300s process-tree watchdog—no MCP timeouts or zombie processes. |
| **Hybrid Desktop GUI (A11y + Visual)** | Embedded `vercel-labs/agent-desktop` engine (Windows UIA / macOS AX / Linux AT-SPI) with automatic `tree_status` (`rich`/`thin`/`empty`) detection, targeted `desktop_find`, 1-turn `return_snapshot`/`return_screenshot` & `desktop_batch`, 0–1000 visual coordinate fallback (`desktop_screenshot`/`click_at`/`scroll_at`/`drag`) for Electron/Canvas apps, and clipboard-safe `desktop_input_paste` for CJK/IME. |
| **PC & Browser Automation** | Screenshots, system clipboard, app/URL launching, desktop notifications, window/process management, plus Chrome/Edge **CDP** navigation & DOM snapshots with `auto_launch` and isolated per-port profiles. |
| **Ops, Docker & Multi-Node Mesh** | Host telemetry (`ops_sys_info`), Docker container listing/logs/actions with clear daemon diagnostics, and an outbound **Reverse WebSocket Mesh** (`/ws/node`) that links NAT-behind workstations and Linux servers to a single Hub. |
| **Upstream MCP Proxy & Skills** | Mount any third-party stdio MCP server (`--mcp-config mcp.json`) behind ForgeDock's single HTTPS endpoint, and expose reusable Markdown playbooks via `skill_list` / `skill_load`. |
| **Embedded Web Runtime Console** | Built-in React UI at `/ui` with live SSE tool execution stream, one-click L2 HITL approval cards, Git diff viewer, and node health telemetry. |

---

## System Architecture

<div align="center">
  <img src="docs/images/architecture.svg" alt="ForgeDock System Architecture" width="100%" />
</div>

1. **Layer 1 — AI Clients & MCP Hosts**: Any Streamable HTTP MCP client (ChatGPT Web, Gemini Web, Cursor, Claude Desktop) connects to `/mcp` with a Bearer token.
2. **Layer 2 — ForgeDock Hub Control Plane**: Authenticates requests, evaluates L0/L1/L2 policy rules, persists audit logs and async job states in SQLite WAL, proxies upstream stdio MCP servers, and serves the live Web Console (`/ui`).
3. **Layer 3 — Execution Nodes**: Runs either in-process (`forgedock local`) for zero-latency local control or across remote workstations/servers (`forgedock node`) connected via outbound WebSocket (`wss://`).

---

## Web Runtime Console

Open `http://127.0.0.1:8765/ui` in your browser while ForgeDock is running to inspect live agent activity, review Git diffs, and approve or reject high-risk **L2** operations in real time.

<div align="center">
  <img src="docs/images/console-preview.svg" alt="ForgeDock Web Runtime Console" width="100%" />
</div>

---

## Quick Start

### 1. Download the Binary

Grab the latest unified release from [**GitHub Releases**](https://github.com/43aquarius/forgedock/releases/latest) (all 41 built-in tools + embedded desktop GUI engine included out of the box):

| Platform | Asset | Install / Run |
| :--- | :--- | :--- |
| **Windows (x64)** | `forgedock.exe` | Download directly and run in PowerShell / Terminal |
| **macOS (Apple Silicon / Universal)** | `forgedock-macos.tar.gz` | `tar -xzf forgedock-macos.tar.gz && chmod +x forgedock` |
| **Linux (x64)** | `forgedock-linux.tar.gz` | `tar -xzf forgedock-linux.tar.gz && chmod +x forgedock` |

### 2. Start ForgeDock Locally

Point `--workspace` to the project folder you want the AI to work in and set a strong `--token`:

**Windows (PowerShell):**
```powershell
.\forgedock.exe local `
  --workspace "C:\path\to\your\project" `
  --listen 127.0.0.1:8765 `
  --token "replace-with-your-secret-token"
```

**macOS / Linux:**
```bash
./forgedock local \
  --workspace ~/projects/my-app \
  --listen 127.0.0.1:8765 \
  --token "replace-with-your-secret-token"
```

Once started, ForgeDock prints its diagnostic banner with endpoints, PID, binary path, and SQLite database path:

```text
ForgeDock v0.1.12 (Local Mode · Embedded Desktop GUI)
  PID       : 18420
  Binary    : /path/to/forgedock
  Workspace : /path/to/your/project
  Database  : /path/to/your/project/.forgedock/forgedock.db
  MCP HTTP  : http://127.0.0.1:8765/mcp
  Console   : http://127.0.0.1:8765/ui
  Health    : http://127.0.0.1:8765/health
```

> **Tip**: Verify it's alive anytime with `curl http://127.0.0.1:8765/health`.

---

## Connect AI Clients

### Option A: ChatGPT Web & Gemini Web (Cloud Web AI)

Cloud web interfaces require a public HTTPS URL to reach your local ForgeDock instance. Use a zero-config tunnel such as **Cloudflare Quick Tunnel** (no account required):

```bash
cloudflared tunnel --url http://127.0.0.1:8765
```

Copy the generated `https://<random>.trycloudflare.com` URL and append `/mcp`:

- **MCP Server URL**: `https://<random>.trycloudflare.com/mcp`
- **Authentication**: `Bearer Token` → paste the exact `--token` you passed to `forgedock`

**Where to add it:**
- **ChatGPT Web**: Settings → Connectors / Apps → Developer Mode → Add Custom MCP Server ([OpenAI Docs](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt)).
- **Gemini Web**: Settings → Connected Apps → Developer Mode → Add Custom MCP Server ([Google Support](https://support.google.com/gemini/answer/17209137?hl=en&co=GENIE.Platform%3DDesktop) · [Developer Guide](https://developers.google.com/connected-apps/mcp/dev-mode)).

### Option B: Cursor, Claude Desktop & Local MCP Clients

No tunnel needed—connect directly over loopback:

```json
{
  "mcpServers": {
    "forgedock": {
      "url": "http://127.0.0.1:8765/mcp",
      "headers": {
        "Authorization": "Bearer replace-with-your-secret-token"
      }
    }
  }
}
```

---

## Multi-Node Mesh

Control multiple machines (e.g., your Windows desktop, macOS laptop, and remote Linux Docker servers) from **one** AI conversation. Remote nodes dial **outward** over WebSocket, so they work behind home routers, corporate NAT, and firewalls with zero inbound ports opened.

**1. Start the Hub (on a public VPS or LAN host):**
```bash
./forgedock hub \
  --listen 0.0.0.0:8765 \
  --token "hub-mcp-secret" \
  --node-token "mesh-shared-secret"
```

**2. Attach any workstation or server as a Node:**
```bash
./forgedock node \
  --hub "wss://hub.example.com/ws/node" \
  --node-id "prod-linux-01" \
  --token "mesh-shared-secret" \
  --workspace "/srv/app"
```

**3. Target nodes from your AI prompt:**
> *"Call `cluster_list_nodes`, check Docker logs for `api-gateway` on `prod-linux-01`, and patch the config on my local Windows node."*

---

## Upstream MCP Proxy & Skills

### Proxy Any Stdio MCP Server (`--mcp-config`)

Already use community stdio MCP servers (GitHub, Postgres, Playwright, Fetch, etc.)? ForgeDock can spawn and proxy them through your single `/mcp` endpoint:

```json
{
  "mcpServers": {
    "filesystem-extra": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-memory"]
    }
  }
}
```

Start ForgeDock with `--mcp-config mcp.json`. Proxied tools are automatically namespaced as `mcp_<server>__<tool>` and appear alongside ForgeDock's 41 native tools.

### Reusable Skills (`skills/`)

Place Markdown SOPs or domain playbooks in `<workspace>/skills/<name>/SKILL.md`. AI agents discover them via `skill_list` and load full instructions on demand via `skill_load`.

---

## Built-in Tools Reference

ForgeDock ships with **41 native tools** across 5 domains. Risk levels: **L0** (read-only), **L1** (workspace write / reversible action), **L2** (high-risk / destructive, gated by HITL approval).

<details open>
<summary><strong>1. Dev, Filesystem, Git & Async Jobs (10 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `fs_read` | L0 | Read file contents with line ranges inside the workspace jail |
| `fs_glob` | L0 | Fast glob pattern file discovery |
| `fs_grep` | L0 | Regex content search across workspace files |
| `git_status_diff` | L0 | Inspect Git branch, status, and staged/unstaged diffs |
| `fs_write` | L1 | Create or overwrite a file within the workspace |
| `fs_patch` | L1 | Apply precise search-and-replace or unified diff edits |
| `fs_delete` | L2 | Delete a file or directory inside the workspace |
| `shell_exec` | L1 | Run shell commands (8s default / 20s max sync wait, auto-transitions to async `job_id`, 300s process-tree watchdog) |
| `job_poll` | L0 | Poll stdout, stderr, and exit code of an async background job |
| `job_kill` | L1 | Terminate a running background job and its child process tree |

</details>

<details open>
<summary><strong>2. Hybrid Desktop GUI Automation — A11y + 0–1000 Visual Fallback (16 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `desktop_list_windows` | L0 | List open OS windows with IDs, titles, bounds, and focus state |
| `desktop_list_apps` | L0 | List running desktop applications |
| `desktop_snapshot` | L0 | Capture OS Accessibility Tree (`@snapshot:eN`) with automatic `tree_status` (`rich`/`thin`/`empty`) detection |
| `desktop_find` | L0 | Search elements by text, name, role, value, or native ID without dumping the full tree |
| `desktop_screenshot` | L0 | Capture a target window or display PNG with `0..1000` coordinate grid metadata |
| `desktop_focus_window` | L1 | Bring a target window to the foreground |
| `desktop_click` | L1 | Click an `@snapshot:eN` element; supports `headed`, `return_snapshot`, and `return_screenshot` |
| `desktop_type` | L1 | Type text into an `@snapshot:eN` element; supports 1-turn post-action observation |
| `desktop_press` | L1 | Send keyboard shortcuts with focused-window diagnostics, `headed`, and post-action observation |
| `desktop_click_at` | L1 | Visual fallback click at `0..1000` normalized window coordinates (Electron/Canvas/thin-tree apps) |
| `desktop_scroll_at` | L1 | Scroll at `0..1000` normalized window coordinates |
| `desktop_drag` | L1 | Drag between `@snapshot:eN` refs or `0..1000` normalized coordinates |
| `desktop_input_paste` | L1 | Clipboard-safe text entry (backs up clipboard → pastes `Ctrl/Cmd+V` → optional Enter → restores clipboard) for CJK/IME & custom inputs |
| `desktop_wait_for` | L0 | Poll accessibility tree with exponential backoff until `until_text`, `until_gone`, or `until_frame_changed` |
| `desktop_batch` | L1 | Run up to 12 deterministic actions + inline `expect_text`/`expect_gone` assertions in one turn; supports `dry_run` preview |
| `desktop_close_app` | L2 | Close a running desktop application |

</details>

<details>
<summary><strong>3. PC Control (6 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `pc_screenshot` | L0 | Capture full-screen or window screenshot as an artifact |
| `pc_window_list` | L0 | Enumerate desktop windows across monitors |
| `pc_clipboard` | L1 | Read or write the system clipboard |
| `pc_open` | L1 | Open a local file, folder, or URL with the OS default handler |
| `pc_notify` | L1 | Send a native OS desktop notification |
| `pc_process_kill` | L2 | Terminate a local OS process by PID |

</details>

<details>
<summary><strong>4. Ops & Docker (4 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `ops_sys_info` | L0 | CPU, memory, disk, OS, and host uptime telemetry |
| `ops_docker_ps` | L0 | List Docker containers with clear daemon/permission error classification |
| `ops_docker_logs` | L0 | Fetch tail logs from a Docker container |
| `ops_docker_action` | L1 / L2 | `start` / `restart` (L1) or `stop` / `remove` (L2 HITL) containers |

</details>

<details>
<summary><strong>5. Browser CDP, Cluster & Skills (5 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `browser_navigate_snapshot` | L1 | Control Chrome/Edge via CDP: navigate, extract interactive DOM, supports `auto_launch` + isolated per-port `--user-data-dir` |
| `cluster_list_nodes` | L0 | List all online local and remote mesh nodes and their capabilities |
| `artifact_read` | L0 | Read generated artifacts (screenshots, snapshots, large logs) |
| `skill_list` | L0 | List available Markdown skills in the workspace |
| `skill_load` | L0 | Load a skill's full instructions by name |

</details>

---

## Security & Governance Model

- **L0 / L1 / L2 Risk Tiers**: Read-only tools (`L0`) execute immediately; workspace mutations (`L1`) are logged with diffs; destructive or system-wide actions (`L2` such as `fs_delete`, `pc_process_kill`, `desktop_close_app`, `ops_docker_action stop/remove`) pause and wait for explicit human approval in the Web Console.
- **Workspace Path Jail**: All `fs_*` tools canonicalize paths and block directory traversal outside `--workspace`.
- **Bearer Token Auth**: All `/mcp`, `/api/*`, and `/ws/node` endpoints require constant-time Bearer authentication.
- **SQLite WAL Audit Trail**: Every tool invocation, approval decision, and job lifecycle event is persisted locally in `.forgedock/forgedock.db`.

---

## CLI Reference & Building from Source

### Common CLI Subcommands

```bash
# All-in-one local Hub + embedded Local Node
forgedock local --workspace <DIR> --listen 127.0.0.1:8765 --token <TOKEN> [--mcp-config <FILE>] [--auto-approve-l2]

# Standalone central Hub (for multi-node deployments)
forgedock hub --listen 0.0.0.0:8765 --token <MCP_TOKEN> --node-token <NODE_TOKEN>

# Remote Execution Node connecting to a Hub
forgedock node --hub wss://<HOST>/ws/node --node-id <NAME> --token <NODE_TOKEN> --workspace <DIR>
```

### Build from Source

Requires **Rust 1.80+** and **Node.js 20+** (for the embedded React Console):

```bash
git clone https://github.com/43aquarius/forgedock.git
cd forgedock

# 1. Build embedded Web Console
cd apps/console && npm ci && npm run build && cd ../..

# 2. Build unified ForgeDock binary (embedded desktop engine enabled by default)
cargo build --release -p forgedock-cli
# Output: target/release/forgedock (or forgedock.exe on Windows)
```

---

## FAQ & Troubleshooting

<details>
<summary><strong>1. Why does ChatGPT / Gemini say it cannot reach my local URL?</strong></summary>

Cloud AI platforms run on remote servers and cannot dial `127.0.0.1` directly. Expose ForgeDock over HTTPS using `cloudflared tunnel --url http://127.0.0.1:8765`, ngrok, or Tailscale Funnel, and use `https://<your-tunnel-domain>/mcp`.

</details>

<details>
<summary><strong>2. macOS Accessibility permissions for <code>desktop_*</code> tools</strong></summary>

On macOS, grant **Accessibility** permission to your terminal app (Terminal.app, iTerm2, Warp, or VS Code) under *System Settings → Privacy & Security → Accessibility*, then restart ForgeDock.

</details>

<details>
<summary><strong>3. Browser CDP connection fails while my main Chrome/Edge is open</strong></summary>

Pass `auto_launch: true` to `browser_navigate_snapshot`. ForgeDock automatically launches an isolated debugging instance with a dedicated per-port `--user-data-dir` and `--remote-allow-origins=*`, so it never collides with your daily browser profile.

</details>

<details>
<summary><strong>4. Long-running builds or tests in <code>shell_exec</code></strong></summary>

`shell_exec` waits synchronously for up to 8 seconds (configurable up to 20s) to stay safely inside MCP client request deadlines. Longer commands automatically transition into background jobs and return a `job_id`—simply ask the AI to call `job_poll`.

</details>

---

## License & Acknowledgements

- Licensed under the [**MIT License**](LICENSE).
- Native Accessibility-Tree desktop automation is powered by [**vercel-labs/agent-desktop**](https://github.com/vercel-labs/agent-desktop) (Apache-2.0).

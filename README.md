<div align="center">

<img src="docs/images/hero-banner.svg" alt="PraxLink — Cross-Device Rust MCP Runtime & Android Node" width="100%" />

<br />

[![Release](https://img.shields.io/github/v/release/43aquarius/praxlink?style=flat-square&color=38BDF8&label=Release)](https://github.com/43aquarius/praxlink/releases/latest)
[![License](https://img.shields.io/badge/License-Apache--2.0-818CF8?style=flat-square)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-1.80%2B-F59E0B?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-2DD4BF?style=flat-square)](#quick-start)
[![Tools](https://img.shields.io/badge/Built--in%20Tools-41%20Native-A855F7?style=flat-square)](#built-in-tools-reference)

<p align="center">
  <strong>English</strong> · <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="#quick-start">Quick Start</a> •
  <a href="#system-architecture">Architecture</a> •
  <a href="#android-dual-engine-node">Android Node</a> •
  <a href="#web-runtime-console">Console</a> •
  <a href="#multi-node-mesh">Multi-Node Mesh</a> •
  <a href="#security--governance-model">Security</a> •
  <a href="#built-in-tools-reference">41 Tools</a> •
  <a href="#faq--troubleshooting">FAQ</a>
</p>

</div>

---

## What is PraxLink?

**PraxLink** is a cross-device **MCP (Model Context Protocol) Runtime** written in Rust, paired with a native **Android Node APK**. It turns **ChatGPT Web**, **Gemini Web**, **Claude Desktop**, **Cursor**, or any Streamable HTTP MCP client into a full-stack local, multi-node, and mobile agent—spanning **Code/Git & async shell jobs, hybrid Accessibility + Visual desktop GUI control, stealth Shizuku + VirtualDisplay Android automation, Chrome/Edge CDP browsing, Docker ops, and zero-trust HITL governance**.

Why PraxLink?
- **Zero extra API token fees**: Reuse your existing ChatGPT Web or Gemini Web subscription over Streamable HTTP MCP to control your PCs, servers, and Android phones from a single conversation.
- **Single Rust binary + lightweight Android APK**: The `forgedock` binary bundles the Hub control plane, bilingual React Web Console (`/ui`), SQLite WAL audit log, and native desktop GUI engine (`vercel-labs/agent-desktop`). The companion `praxlink.apk` connects outbound to the same Hub with no root required.
- **Zero-trust & safe by default**: Role-scoped token isolation (`admin / mcp / node`), **L0 / L1 / L2** risk tiers, Android **SensitiveScreenGuard** with Hub-signed `ApprovedOnce` approvals, and instant **Emergency Stop (`E-STOP` / `Esc×2`)**.

---

## Key Features

| Domain | Highlights |
| :--- | :--- |
| **Code, Git & Async Shell** | Workspace-jailed file read/write/patch/glob/grep, Git status & side-by-side diffs, and `shell_exec` with automatic 8s→async `job_id` handoff (`job_poll` / `job_kill`) and a 300s process-tree watchdog. |
| **Hybrid Desktop GUI (A11y + Visual)** | Embedded `vercel-labs/agent-desktop` (Windows UIA / macOS AX / Linux AT-SPI) with `tree_status` (`rich`/`thin`/`empty`) detection, targeted `desktop_find` (with `near_text` & row context), `desktop_batch` (up to 12 actions + `dry_run`), 0–1000 visual coordinate fallback with `grid` & `crop`, `FrameChangeGate` change-gated screenshots, and clipboard-safe `desktop_input_paste` for CJK/IME. |
| **Android Dual-Engine Node** | Native `praxlink.apk` featuring **Shizuku UID 2000 stealth hardware input** (`InputManager`) + **on-demand Accessibility** (auto-OFF after 60s idle & HyperOS auto-heal), background **VirtualDisplay isolation (`screen=1`)** with per-app audio muting/restore, **SensitiveScreenGuard** interception, post-click dynamic **Settle** verification, thermal guard, Keystore AES-GCM auto-unlock, in-app self-update, and bilingual Chinese/English UI. |
| **PC Control & Browser CDP** | Change-gated screenshots, system clipboard, app/URL opener, OS notifications, window/process management, plus Chrome/Edge **CDP** navigation & DOM snapshots with `auto_launch` and isolated per-port profiles. |
| **Ops, Docker & Multi-Node Mesh** | Fleet telemetry (`ops_sys_info`), Docker ps/logs/actions with daemon diagnostics, and an outbound **Reverse WebSocket Mesh** (`/ws/node`) linking NAT-behind workstations, Linux VPSes, and Android devices to one Hub. |
| **Zero-Trust Security & Bilingual Console** | Built-in React Web Console (`/ui`) with **Chinese / English** toggle, live SSE stream, one-click L2 HITL & Android Guard approval cards, Git Diff workbench, fleet broadcast shell, role-scoped token isolation, and **Emergency Stop (`Esc×2`)**. |
| **Upstream MCP Proxy & Skills** | Mount third-party stdio MCP servers (`--mcp-config mcp.json`) behind `/mcp` (`mcp_<server>__<tool>`), and load reusable Markdown playbooks via `skill_list` / `skill_load`. |

---

## System Architecture

<div align="center">
  <img src="docs/images/architecture.svg" alt="PraxLink System Architecture" width="100%" />
</div>

1. **Layer 1 — AI Clients & MCP Hosts**: ChatGPT Web, Gemini Web, Cursor, Claude Desktop, or any Streamable HTTP MCP client connects to `/mcp` using the dedicated `mcp_token` (or shared `token`).
2. **Layer 2 — PraxLink Hub Control Plane**: Enforces role-scoped Bearer auth (`admin` / `mcp` / `node`), L0/L1/L2 policy & kill-switch checks, Android SensitiveScreenGuard `ApprovedOnce` tokens, SQLite WAL audit logging, upstream stdio MCP proxying, and serves the bilingual Web Console (`/ui`).
3. **Layer 3 — Cross-Device Execution Nodes**:
   - **Desktop / Server Nodes** (`forgedock local` or `forgedock node`): Windows, macOS, and Linux hosts executing code, shell, desktop GUI, browser CDP, and Docker tools.
   - **Android Mobile Nodes** (`praxlink.apk`): Connects outbound over `wss://.../ws/node` to run Shizuku + Accessibility + VirtualDisplay automation using the exact same `desktop_*` / `pc_*` / `ops_*` MCP tool surface.

---

## Android Dual-Engine Node

PraxLink extends the same MCP toolset to real Android smartphones via **`praxlink.apk`**—no root, no ADB cable, and zero extra PC daemon required:

- **Dual-Engine Stealth Architecture**:
  - **Shizuku Hardware Input (`UID 2000`)**: Dispatches real `InputManager` touch/swipe/key events without exposing an always-on Accessibility fingerprint.
  - **On-Demand Accessibility + Auto-Heal**: Automatically wakes Accessibility only when UI tree inspection (`desktop_snapshot` / `desktop_find` / `click_text`) or guard verification is needed, turns it OFF after 60s idle, and recovers cleanly on HyperOS/MIUI.
- **Background VirtualDisplay Isolation (`screen=1`)**:
  - Launch and operate apps on a dedicated off-screen VirtualDisplay so background automation never hijacks the phone screen you are currently using.
  - Supports multi-display Accessibility window routing (`windowsOnAllDisplays`), `ImageReader` screenshot fallback, `TRUSTED` flag graceful downgrade, and per-app audio muting with automatic restore.
- **SensitiveScreenGuard (Fail-Closed Safety)**:
  - Inspects both active page semantics and exact coordinate targets (`hitTestNode`) before taps, swipes, or text input.
  - Automatically blocks payment, transfer, password, OTP, uninstall, and destructive screens (while allowing safe escape actions like Back/Cancel), requiring explicit Hub-side **`ApprovedOnce`** sign-off to proceed.
- **Reliability & Daily Ops**:
  - Dynamic post-click **Settle** verification (`settle_ms` / `skip_settle`) detects whether a tap actually changed UI state.
  - Battery temperature thermal throttling guard, Android Keystore AES-GCM encrypted lock-screen auto-unlock, bilingual **Chinese / English** UI, and one-tap GitHub Release self-update.

- **Standalone Single-Phone Mode & On-Demand Tunnel Add-ons (~5 MiB Zero-Bloat APK)**:
  - **Zero-download local MCP server**: Built-in pure-Kotlin Streamable HTTP MCP server (`127.0.0.1:8765/mcp` with auto-generated Bearer Token) lets local **Termux** agents (Claude Code, OpenClaw, scripts) or devices over the **official Tailscale app** (`0.0.0.0` bind) control the phone directly—no Hub or public internet required.
  - **Optional on-demand cloud tunnels (not bundled by default)**: Download, start, stop, and delete **Cloudflare Tunnel** (Quick Tunnel or Named Tunnel), **ngrok**, or **Tailscale Funnel** (`tsbridge`) directly inside the app via Shizuku (`/data/local/tmp/forgedock-addons/`), keeping the default APK tiny (~5 MiB) and memory footprint minimal.
  - **3-Tab Obsidian UI & Scrollable Live Logs**: Clean segmented tabs (**Hub Mesh / Standalone / Engine**) with a docked, smooth-scrolling live activity terminal (Copy & Clear).

### Connect an Android Phone in 3 Steps

1. Install **`praxlink.apk`** from [GitHub Releases](https://github.com/43aquarius/praxlink/releases/latest).
2. *(Recommended)* Start **Shizuku** via Android Wireless Debugging and tap **Authorize Shizuku** in PraxLink.
3. Fill in your Hub WebSocket URL (`wss://<your-hub>/ws/node`), Node ID (e.g. `android-phone`), and `--node-token`, choose an engine mode (**Auto** recommended), and tap **Connect to Hub**.

> **Example AI Prompt**: *"Call `cluster_list_nodes`, open the app on `android-phone` using `desktop_batch` (`open_app` + `click_text`), verify the page with `desktop_find`, and summarize the result."*

---

## Web Runtime Console

Open `http://127.0.0.1:8765/ui` (or your Hub URL `/ui`) to monitor and govern all connected nodes in real time. The console supports **one-click Chinese / English (`中文 / EN`) switching** in the top bar.

<div align="center">
  <img src="docs/images/console-preview.svg" alt="PraxLink Web Runtime Console" width="100%" />
</div>

- **Node Topology & Ops**: Live CPU/RAM/disk/process telemetry across all desktop, server, and Android nodes; single-node or multi-node broadcast shell; desktop window listing; Docker container controls & logs; quick notifications/URL open/clipboard sync.
- **Live Stream**: Real-time SSE feed of every MCP tool invocation, duration, risk tier, background job log, and inline approval card.
- **Git Diff Workbench**: Side-by-side unstaged/staged diff viewer for any connected node.
- **Approvals & Policy + E-STOP**: Approve once, allow for session, or reject L2 / SensitiveScreenGuard requests, inspect active L0/L1/L2 rules, or trigger **Emergency Stop (`E-STOP` or press `Esc` twice)** to immediately kill running jobs, reject pending approvals, and block all mutating calls.

---

## Quick Start

### 1. Download Binaries & APK

Grab the latest release from [**GitHub Releases**](https://github.com/43aquarius/praxlink/releases/latest):

| Platform | Asset | Install / Run |
| :--- | :--- | :--- |
| **Windows (x64)** | `forgedock.exe` | Run directly in PowerShell / Terminal |
| **macOS (Apple Silicon / Intel)** | `forgedock-macos.tar.gz` | `tar -xzf forgedock-macos.tar.gz && chmod +x forgedock` |
| **Linux (x64)** | `forgedock-linux.tar.gz` | `tar -xzf forgedock-linux.tar.gz && chmod +x forgedock` |
| **Android (8.0+ / API 26+)** | `praxlink.apk` | Sideload APK onto your Android phone & connect to Hub |

### 2. Start PraxLink Locally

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

Add `--auto-split-tokens` (or explicit `--mcp-token` / `--node-token`) to isolate Admin, MCP client, and remote Node credentials automatically.

```text
PraxLink v0.1.27 (Local Mode · Embedded Desktop GUI)
  PID       : 18420
  Binary    : /path/to/forgedock
  Workspace : /path/to/your/project
  Database  : /path/to/your/project/.forgedock/forgedock.db
  MCP HTTP  : http://127.0.0.1:8765/mcp
  Console   : http://127.0.0.1:8765/ui
  Health    : http://127.0.0.1:8765/health
```

> **Tip**: Check status, version, token isolation, and kill-switch state anytime via `curl http://127.0.0.1:8765/health`.

---

## Connect AI Clients

### Option A: ChatGPT Web & Gemini Web (Cloud Web AI)

Expose your local instance over HTTPS (for example via Cloudflare Quick Tunnel):

```bash
cloudflared tunnel --url http://127.0.0.1:8765
```

Configure the MCP Server in your AI client:
- **MCP Server URL**: `https://<your-domain>/mcp`
- **Authentication**: `Bearer Token` → your `--mcp-token` (or `--token`)

- **ChatGPT Web**: Settings → Connectors / Apps → Developer Mode → Add Custom MCP Server ([OpenAI Docs](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt)).
- **Gemini Web**: Settings → Connected Apps → Developer Mode → Add Custom MCP Server ([Google Support](https://support.google.com/gemini/answer/17209137?hl=en&co=GENIE.Platform%3DDesktop) · [Developer Guide](https://developers.google.com/connected-apps/mcp/dev-mode)).

### Option B: Cursor, Claude Desktop & Local MCP Clients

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

Control your Windows/macOS workstation, cloud Linux servers, and Android smartphone from **one** AI session. Every remote node connects **outbound** over WebSocket (`/ws/node`), working seamlessly behind NAT and firewalls.

**1. Start the Hub (on a VPS or LAN host with role-scoped tokens):**
```bash
./forgedock hub \
  --listen 0.0.0.0:8765 \
  --token "hub-admin-secret" \
  --mcp-token "ai-client-mcp-secret" \
  --node-token "mesh-node-secret"
```

**2. Attach any workstation or Linux server as a Node:**
```bash
./forgedock node \
  --hub "wss://hub.example.com/ws/node" \
  --id "prod-linux-01" \
  --token "mesh-node-secret" \
  --workspace "/srv/app"
```

**3. Attach Android phones** using `praxlink.apk` with the same `wss://hub.example.com/ws/node` and `mesh-node-secret`.

---

## Upstream MCP Proxy & Skills

### Proxy Any Stdio MCP Server (`--mcp-config`)

```json
{
  "mcpServers": {
    "memory": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-memory"]
    }
  }
}
```

Launch with `--mcp-config mcp.json`. Proxied tools are namespaced as `mcp_<server>__<tool>` alongside PraxLink's 41 built-in tools.

### Reusable Skills (`--skills-dir`, default `.forgedock/skills`)

Store Markdown SOPs or domain playbooks in `.forgedock/skills/<name>/SKILL.md`. AI clients discover them via `skill_list` and load full instructions on demand via `skill_load`.

---

## Built-in Tools Reference

PraxLink ships with **41 native tools** across 5 domains. Risk levels: **L0** (read-only), **L1** (workspace/reversible mutation with audit), **L2** (high-risk / destructive, gated by HITL approval).

<details open>
<summary><strong>1. Dev, Filesystem, Git & Async Jobs (10 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `fs_read` | L0 | Read file contents with line ranges inside the workspace jail |
| `fs_glob` | L0 | Fast glob pattern file discovery |
| `fs_grep` | L0 | Regex content search across workspace files |
| `git_status_diff` | L0 | Inspect Git branch, status, and staged/unstaged diffs |
| `fs_write` | L1 | Create or overwrite a file within the workspace |
| `fs_patch` | L1 | Apply exact search-and-replace edits inside the workspace |
| `fs_delete` | L2 | Delete a file or directory inside the workspace |
| `shell_exec` | L1 / L2 | Run shell commands (8s default / 20s max sync wait → async `job_id`, 300s watchdog; risky shell patterns trigger L2 HITL) |
| `job_poll` | L0 | Poll incremental stdout/stderr and exit code of a background job |
| `job_kill` | L1 | Terminate a running background job and its child process tree |

</details>

<details open>
<summary><strong>2. Hybrid Desktop & Android GUI Automation — A11y + Visual (16 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `desktop_list_windows` | L0 | List accessible windows (desktop) or displays/windows (Android) |
| `desktop_list_apps` | L0 | List running desktop applications or installed/active Android apps |
| `desktop_snapshot` | L0 | Capture Accessibility Tree (`@snapshot:eN`) with `tree_status`, `frame_hash`, and `previous_frame` no-change dedup |
| `desktop_find` | L0 | Targeted element search by text, name, role, value, description, `native_id`, or `near_text` row anchor with context |
| `desktop_screenshot` | L0 | Capture window/display JPEG with 0–1000 metadata, `grid` overlay, `crop` zoom, `include_base64`, and change-gated `frame_seq`/`diff_score` |
| `desktop_focus_window` | L1 | Bring a desktop window or Android app/display to the foreground |
| `desktop_click` | L1 | Click an `@snapshot:eN` ref; supports `headed`, `return_snapshot`, `return_screenshot`, and Android `settle_ms` / `skip_settle` |
| `desktop_type` | L1 | Type text into an `@snapshot:eN` element with optional 1-turn post-action observation |
| `desktop_press` | L1 | Send keyboard shortcuts (`Enter`, `Ctrl+S`, `Cmd+C`) or Android system keys (`Back`, `Home`, `Recents`) |
| `desktop_click_at` | L1 | Visual fallback click at 0–1000 normalized coordinates with `settle_ms` / `grid` / `crop` options |
| `desktop_scroll_at` | L1 | Scroll at 0–1000 normalized coordinates inside a window or display |
| `desktop_drag` | L1 | Drag/swipe between `@snapshot:eN` refs or 0–1000 coordinates with custom `duration_ms` |
| `desktop_input_paste` | L1 | Clipboard-safe text entry (backup → paste → optional submit → restore) for CJK/IME & custom fields |
| `desktop_wait_for` | L0 | Poll Accessibility tree with backoff until `until_text`, `until_gone`, or `until_frame_changed` |
| `desktop_batch` | L1 | Execute up to 12 deterministic steps (`open_app`, `focus_window`, `click`, `click_text`, `click_at`, `drag`, `swipe`, `type`, `input_paste`, `press`, `scroll_at`, `wait`, `expect_text`, `expect_gone`) in one turn; supports `dry_run` |
| `desktop_close_app` | L2 | Close a running desktop or Android application |

</details>

<details open>
<summary><strong>3. PC & Device Control (6 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `pc_screenshot` | L0 | Capture full-screen JPEG directly as MCP ImageContent with change-gated `frame_seq`/`diff_score` |
| `pc_window_list` | L0 | Enumerate open desktop windows across monitors |
| `pc_clipboard` | L1 | Read or write the OS system clipboard |
| `pc_open` | L1 | Open a local file, folder, URL, or app package/URI |
| `pc_notify` | L1 | Send a native OS notification |
| `pc_process_kill` | L2 | Terminate a local OS process by PID |

</details>

<details open>
<summary><strong>4. Ops & Docker (4 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `ops_sys_info` | L0 | Host CPU, memory, disk, uptime, top processes (plus Android battery/thermal/VirtualDisplay status) |
| `ops_docker_ps` | L0 | List Docker containers with daemon/permission error diagnostics |
| `ops_docker_logs` | L0 | Fetch tail logs from a Docker container |
| `ops_docker_action` | L1 / L2 | `start` / `restart` (L1) or `stop` / `remove` (L2 HITL) containers |

</details>

<details open>
<summary><strong>5. Browser CDP, Cluster & Skills (5 tools)</strong></summary>

| Tool | Risk | Description |
| :--- | :---: | :--- |
| `browser_navigate_snapshot` | L1 | Control Chrome/Edge via CDP: navigate & extract interactive DOM with `auto_launch` + isolated per-port `--user-data-dir` |
| `cluster_list_nodes` | L0 | List all online local, remote, and Android mesh nodes |
| `artifact_read` | L0 | Read slices of offloaded large logs or artifacts by `artifact_id` |
| `skill_list` | L0 | List available Markdown skills in the workspace |
| `skill_load` | L0 | Load a skill's full instructions by name |

</details>

---

## Security & Governance Model

- **Role-Scoped Token Isolation**: Separate `--token` (Admin `/api/*` & `/ui`), `--mcp-token` (AI `/mcp`), and `--node-token` (Remote Nodes `/ws/node`), or pass `--auto-split-tokens`. Compromised remote nodes can never invoke `/mcp` or `/api/*`.
- **L0 / L1 / L2 Risk Tiers & HITL**: Read-only tools (`L0`) run immediately; reversible mutations (`L1`) are audited in real time; destructive tools (`L2`, including `fs_delete`, `pc_process_kill`, `desktop_close_app`, `ops_docker_action stop/remove`, and dangerous `shell_exec` regexes) pause for Web Console approval.
- **Android SensitiveScreenGuard**: Fail-closed inspection of sensitive Android UI pages & tap targets (`hitTestNode`). Bypass requires a single-use, Hub-issued **`ApprovedOnce`** guard token—cannot be self-approved by the AI client.
- **Emergency Stop (`E-STOP` / `Esc×2`)**: Instantly kills all running background jobs, rejects all pending approvals, and blocks every L1/L2 call until explicitly resumed.
- **Workspace Path Jail & SQLite WAL Audit**: All `fs_*` operations canonicalize paths inside `--workspace`; every invocation, approval, and job lifecycle event is logged in `.forgedock/forgedock.db`.

---

## CLI Reference & Building from Source

### CLI Subcommands

```bash
# All-in-one local Hub + embedded Local Node
forgedock local \
  --workspace <DIR> \
  --listen 127.0.0.1:8765 \
  --token <ADMIN_TOKEN> \
  [--mcp-token <MCP_TOKEN>] \
  [--node-token <NODE_TOKEN>] \
  [--auto-split-tokens] \
  [--skills-dir .forgedock/skills] \
  [--mcp-config <FILE>] \
  [--enable-desktop]

# Standalone central Hub (for multi-node & Android mesh)
forgedock hub \
  --listen 0.0.0.0:8765 \
  --token <ADMIN_TOKEN> \
  [--mcp-token <MCP_TOKEN>] \
  [--node-token <NODE_TOKEN>] \
  [--auto-split-tokens]

# Remote Execution Node connecting to a Hub
forgedock node \
  --hub wss://<HOST>/ws/node \
  --id <NODE_ID> \
  --token <NODE_TOKEN> \
  --workspace <DIR>
```

### Build from Source

Requires **Rust 1.80+**, **Node.js 20+** (for the embedded Web Console), and **JDK 17 + Android SDK 34** (optional, for the Android APK):

```bash
git clone https://github.com/43aquarius/praxlink.git
cd forgedock

# 1. Build embedded bilingual Web Console
cd apps/console && npm ci && npm run build && cd ../..

# 2. Build unified PraxLink Rust binary
cargo build --release -p forgedock-cli
# Output: target/release/forgedock (or forgedock.exe on Windows)

# 3. (Optional) Build Android Node APK
cd apps/android-node && ./gradlew assembleRelease
# Output: apps/android-node/app/build/outputs/apk/release/app-release.apk
```

---

## FAQ & Troubleshooting

<details>
<summary><strong>1. Why can't ChatGPT / Gemini Web reach my local URL?</strong></summary>

Cloud AI platforms cannot dial `127.0.0.1` directly. Expose PraxLink over HTTPS with `cloudflared tunnel --url http://127.0.0.1:8765`, ngrok, Tailscale Funnel, or a reverse proxy (Nginx/Caddy), then connect to `https://<your-domain>/mcp`.

</details>

<details>
<summary><strong>2. macOS Accessibility permissions for <code>desktop_*</code> tools</strong></summary>

Grant **Accessibility** permission to your terminal app (Terminal.app, iTerm2, Warp, or VS Code) under *System Settings → Privacy & Security → Accessibility*, then restart PraxLink.

</details>

<details>
<summary><strong>3. Android Shizuku & background keep-alive (HyperOS / MIUI)</strong></summary>

Start Shizuku via Wireless Debugging, disable battery optimization for both PraxLink and Shizuku, and enable **On-demand Accessibility** if you want UI tree inspection without leaving Accessibility permanently active. On HyperOS/MIUI, also allow Auto-start and lock the app in Recents for stable background WebSocket keep-alive.

</details>

<details>
<summary><strong>4. Browser CDP fails while my daily Chrome/Edge is open</strong></summary>

Pass `auto_launch: true` to `browser_navigate_snapshot`. PraxLink starts an isolated debugging browser using a dedicated per-port `--user-data-dir` so it never conflicts with your main browser profile.

</details>

<details>
<summary><strong>5. Long-running builds or tests in <code>shell_exec</code></strong></summary>

`shell_exec` waits synchronously up to 8 seconds (max 20s) to stay safely inside MCP client timeouts. Longer commands automatically switch to async background jobs and return a `job_id`—poll output with `job_poll` or terminate with `job_kill`.

</details>

---

## License & Acknowledgements

- Licensed under the **Apache-2.0 License** (see [`Cargo.toml`](Cargo.toml)).
- Native desktop Accessibility-Tree automation is powered by [**vercel-labs/agent-desktop**](https://github.com/vercel-labs/agent-desktop) (Apache-2.0).
- Android stealth shell/input integration uses [**Shizuku**](https://github.com/RikkaApps/Shizuku).

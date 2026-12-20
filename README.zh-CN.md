<div align="center">

<img src="docs/images/hero-banner.svg" alt="ForgeDock — 全栈本地与多节点 MCP 运行时" width="100%" />

<br />

[![Release](https://img.shields.io/github/v/release/43aquarius/forgedock?style=flat-square&color=38BDF8&label=Release)](https://github.com/43aquarius/forgedock/releases/latest)
[![License](https://img.shields.io/badge/License-MIT-818CF8?style=flat-square)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.80%2B-F59E0B?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux-2DD4BF?style=flat-square)](#快速开始)
[![Tools](https://img.shields.io/badge/Built--in%20Tools-41%20Native-A855F7?style=flat-square)](#内置-41-个工具全览)

<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <a href="#快速开始">快速开始</a> •
  <a href="#系统架构">系统架构</a> •
  <a href="#web-运行时控制台">控制台</a> •
  <a href="#接入-ai-客户端">接入 AI</a> •
  <a href="#多节点组网">多节点组网</a> •
  <a href="#内置-41-个工具全览">41 个内置工具</a> •
  <a href="#常见问题">常见问题</a>
</p>

</div>

---

## 什么是 ForgeDock？

**ForgeDock** 是一个用 Rust 编写的单二进制、跨平台 **MCP（Model Context Protocol）运行时**。它可以将 **ChatGPT 网页版**、**Gemini 网页版**、**Claude Desktop**、**Cursor** 或任何支持 Streamable HTTP 的 MCP 客户端，直接变成具备本地与多节点执行能力的**全栈工程与桌面 Agent**——内置代码读写与 Git、异步 Shell 任务、原生无障碍树（Accessibility Tree）桌面 GUI 操控、Chrome/Edge CDP 浏览器自动化、Docker 运维，以及人工审批安全闸门（HITL）。

为什么选择 ForgeDock？
- **零额外 API Token 账单**：直接复用你已有的 ChatGPT Plus/Pro 或 Gemini 网页版订阅，通过 Streamable HTTP MCP 操控本地电脑与远程服务器。
- **单一可执行文件，开箱即用**：不再拆分版本。单个 `forgedock` 二进制已完整内嵌 React Web 控制台、SQLite WAL 审计库和原生桌面 GUI 引擎（基于 `vercel-labs/agent-desktop`），无需安装 Node、Python 或额外插件。
- **默认安全可控**：所有工具按 **L0 / L1 / L2** 风险分级，严格限制在工作区路径沙箱内，高危操作自动暂停并在 Web 控制台弹出审批卡片。

---

## 核心特性

| 能力域 | 核心亮点 |
| :--- | :--- |
| **代码、Git 与异步 Shell** | 支持文件读写、精准 diff 补丁（`fs_patch`）、glob/regex 搜索、Git 状态与 diff；`shell_exec` 默认 8 秒同步等待（最高 20 秒），超时自动转后台 `job_id`（配合 `job_poll`/`job_kill`），并内置 300 秒进程树看门狗，彻底避免 MCP 超时卡死与残留进程。 |
| **混合桌面 GUI 操控（A11y + 视觉兜底）** | 深度内嵌 `vercel-labs/agent-desktop`（Windows UIA / macOS AX / Linux AT-SPI），自动检测稀疏/自绘窗口（`tree_status`），支持 `desktop_find` 定向搜索、动作后 1 轮返回快照/截图（`return_snapshot`/`return_screenshot`）、`desktop_batch` 批量连招、0–1000 归一化坐标视觉兜底（`desktop_screenshot`/`click_at`/`scroll_at`/`drag`）及剪贴板无损中文输入（`desktop_input_paste`）。 |
| **PC 控制与浏览器 CDP** | 屏幕截图、系统剪贴板、打开文件/网址、系统通知、窗口列表与进程结束；`browser_navigate_snapshot` 支持 `auto_launch` 自动拉起独立端口隔离配置目录的 Chrome/Edge 调试实例，不干扰日常主浏览器。 |
| **运维、Docker 与多节点 Mesh** | 主机资源监控（`ops_sys_info`）、Docker 容器状态/日志/启停（带清晰的守护进程/权限错误分级），以及穿透 NAT 的**反向 WebSocket 组网**（`/ws/node`），一次对话同时调度本地电脑与多台远端 Linux 服务器。 |
| **上游 MCP 代理与技能库** | 支持 `--mcp-config mcp.json` 挂载任意社区 stdio MCP 服务并统一透传；支持工作区 `skills/` Markdown 技能按需加载（`skill_list` / `skill_load`）。 |
| **内嵌 Web 运行时控制台** | 访问 `/ui` 即可查看实时 SSE 工具调用流、一键审批/拒绝 L2 高危操作、预览 Git Diff 及集群节点健康状态。 |

---

## 系统架构

<div align="center">
  <img src="docs/images/architecture.svg" alt="ForgeDock 系统架构图" width="100%" />
</div>

1. **第一层 · AI 客户端**：ChatGPT 网页版、Gemini 网页版、Cursor、Claude Desktop 等通过 `/mcp` + Bearer Token 接入。
2. **第二层 · ForgeDock Hub 控制面**：负责鉴权、L0/L1/L2 安全策略与人工审批、SQLite WAL 审计与异步任务持久化、上游 stdio MCP 代理以及内嵌 Web 控制台（`/ui`）。
3. **第三层 · 执行节点与 41 个原生工具**：`local` 模式下进程内零延迟执行；`hub + node` 模式下通过反向 WebSocket 安全调度内网/云端多台主机。

---

## Web 运行时控制台

运行 ForgeDock 后，在浏览器打开 `http://127.0.0.1:8765/ui` 即可实时观测 AI 的每一次工具调用、代码 Diff，并对高危 **L2** 操作进行一键放行或拦截。

<div align="center">
  <img src="docs/images/console-preview.svg" alt="ForgeDock Web 控制台预览" width="100%" />
</div>

---

## 快速开始

### 1. 下载单文件二进制

前往 [**GitHub Releases**](https://github.com/43aquarius/forgedock/releases/latest) 下载对应系统的统一完整版（已内置全部 41 个工具及原生桌面 GUI 引擎）：

| 操作系统 | 下载文件 | 解压 / 运行方式 |
| :--- | :--- | :--- |
| **Windows (x64)** | `forgedock.exe` | 直接下载，在 PowerShell / 终端中运行 |
| **macOS** | `forgedock-macos.tar.gz` | `tar -xzf forgedock-macos.tar.gz && chmod +x forgedock` |
| **Linux (x64)** | `forgedock-linux.tar.gz` | `tar -xzf forgedock-linux.tar.gz && chmod +x forgedock` |

### 2. 一键本地启动

指定允许 AI 操作的工作目录 `--workspace` 与自定义密钥 `--token`：

**Windows (PowerShell)：**
```powershell
.\forgedock.exe local `
  --workspace "C:\path\to\your\project" `
  --listen 127.0.0.1:8765 `
  --token "replace-with-your-secret-token"
```

**macOS / Linux：**
```bash
./forgedock local \
  --workspace ~/projects/my-app \
  --listen 127.0.0.1:8765 \
  --token "replace-with-your-secret-token"
```

启动成功后会立即打印服务地址、PID、二进制路径与数据库位置：

```text
ForgeDock v0.1.13 (Local Mode · Embedded Desktop GUI)
  PID       : 18420
  Binary    : C:\path\to\forgedock.exe
  Workspace : C:\path\to\your\project
  Database  : C:\path\to\your\project\.forgedock\forgedock.db
  MCP HTTP  : http://127.0.0.1:8765/mcp
  Console   : http://127.0.0.1:8765/ui
  Health    : http://127.0.0.1:8765/health
```

> **提示**：随时可以通过 `curl http://127.0.0.1:8765/health` 检查运行状态、版本与进程 PID。

---

## 接入 AI 客户端

### 方式 A：接入 ChatGPT 网页版 / Gemini 网页版

网页版 AI 运行在云端，需要一个公网 HTTPS 地址访问你的本地服务。推荐使用免注册的 **Cloudflare Quick Tunnel**：

```bash
cloudflared tunnel --url http://127.0.0.1:8765
```

复制生成的 `https://<随机域名>.trycloudflare.com`，在末尾加上 `/mcp` 即可填入：

- **MCP Server URL**：`https://<随机域名>.trycloudflare.com/mcp`
- **认证方式（Authentication）**：选择 `Bearer Token`，填入启动时设置的 `--token`

**配置入口：**
- **ChatGPT 网页版**：Settings → Connectors / Apps → 开启 Developer Mode → 添加 Custom MCP Server（[官方说明](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt)）。
- **Gemini 网页版**：Settings → Connected Apps → 开启 Developer Mode → 添加 Custom MCP Server（[帮助文档](https://support.google.com/gemini/answer/17209137?hl=en&co=GENIE.Platform%3DDesktop) · [开发者指南](https://developers.google.com/connected-apps/mcp/dev-mode)）。

### 方式 B：接入 Cursor / Claude Desktop 等本地客户端

无需内网穿透，直接连接本机回环地址即可：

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

## 多节点组网

在一次 AI 对话里同时控制你的 Windows 台式机、macOS 笔记本和远端 Linux 服务器。远端节点主动向 Hub 发起**反向 WebSocket 连接**，无需在被控机器上开放公网端口。

**1. 在中心服务器启动 Hub：**
```bash
./forgedock hub \
  --listen 0.0.0.0:8765 \
  --token "hub-mcp-secret" \
  --node-token "mesh-shared-secret"
```

**2. 在各台工作站/服务器上启动 Node：**
```bash
./forgedock node \
  --hub "wss://hub.example.com/ws/node" \
  --node-id "prod-linux-01" \
  --token "mesh-shared-secret" \
  --workspace "/srv/app"
```

**3. 在对话中按节点调度：**
> “先调用 `cluster_list_nodes` 查看在线主机，检查 `prod-linux-01` 上 `api-gateway` 容器的日志，然后修改我本地 Windows 工作区里的配置。”

---

## 上游 MCP 代理与技能库

### 挂载第三方 Stdio MCP（`--mcp-config`）

你可以把社区已有的 stdio MCP Server（如 GitHub、Postgres、Memory 等）配置到 `mcp.json`，由 ForgeDock 统一拉起并通过同一个 `/mcp` 入口暴露：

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

启动时加上 `--mcp-config mcp.json`，上游工具会自动以 `mcp_<server>__<tool>` 的命名空间加入工具列表。

### 可复用技能库（`skills/`）

在 `<workspace>/skills/<技能名>/SKILL.md` 中存放团队 SOP 或项目规范，AI 可通过 `skill_list` 发现并通过 `skill_load` 按需读取。

---

## 内置 41 个工具全览

风险分级说明：**L0**（只读自动执行）、**L1**（工作区写入/常规操作并记录审计）、**L2**（高危/破坏性操作，触发 Web 控制台人工审批）。

<details open>
<summary><strong>1. 代码开发、Git 与异步命令（10 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `fs_read` | L0 | 按行范围读取工作区内文件内容 |
| `fs_glob` | L0 | 按通配符高速查找工作区文件 |
| `fs_grep` | L0 | 工作区正则全文检索 |
| `git_status_diff` | L0 | 查看 Git 分支、变更状态与 Diff |
| `fs_write` | L1 | 新建或覆写工作区文件 |
| `fs_patch` | L1 | 精准查找替换或应用局部补丁 |
| `fs_delete` | L2 | 删除工作区内的文件或目录 |
| `shell_exec` | L1 | 执行命令（默认 8 秒/上限 20 秒同步等待，超时自动转后台 `job_id`，带 300 秒进程树看门狗） |
| `job_poll` | L0 | 轮询后台异步任务的输出日志与退出码 |
| `job_kill` | L1 | 终止正在运行的后台任务及其子进程树 |

</details>

<details open>
<summary><strong>2. 混合桌面 GUI 操控 — 无障碍树 + 0–1000 视觉兜底（16 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `desktop_list_windows` | L0 | 列出当前桌面窗口 ID、标题、位置与焦点状态 |
| `desktop_list_apps` | L0 | 列出正在运行的桌面应用程序 |
| `desktop_snapshot` | L0 | 抓取目标窗口无障碍树（`@snapshot:eN`），自动标注 `tree_status`（`rich`/`thin`/`empty`） |
| `desktop_find` | L0 | 按文本、名称、角色或值定向搜索控件，无需倒出整棵树 |
| `desktop_screenshot` | L0 | 截取指定窗口或显示器画面，附带 `0..1000` 归一化坐标网格元数据 |
| `desktop_focus_window` | L1 | 激活并将指定窗口置前聚焦 |
| `desktop_click` | L1 | 点击 `@snapshot:eN` 控件；支持 `headed` 及 1 轮返回 `return_snapshot`/`return_screenshot` |
| `desktop_type` | L1 | 向 `@snapshot:eN` 控件输入文本；支持动作后直接返回快照/截图 |
| `desktop_press` | L1 | 发送快捷键/按键，附带前台焦点诊断、`headed` 及动作后观测 |
| `desktop_click_at` | L1 | 按 `0..1000` 窗口归一化坐标点击，专治 Electron/Canvas/QQ 等无障碍树稀疏窗口 |
| `desktop_scroll_at` | L1 | 在 `0..1000` 窗口归一化坐标处滚动滚轮 |
| `desktop_drag` | L1 | 在 `@snapshot:eN` 引用或 `0..1000` 坐标之间拖拽 |
| `desktop_input_paste` | L1 | 剪贴板无损输入（备份剪贴板 → `Ctrl/Cmd+V` 粘贴 → 可选回车 → 还原剪贴板），解决中文输入法与自绘框输入 |
| `desktop_wait_for` | L0 | 退避轮询无障碍树，等待指定文字出现（`until_text`）、消失（`until_gone`）或窗口帧变化（`until_frame_changed`） |
| `desktop_batch` | L1 | 单轮批量执行最多 12 步操作与 `expect_text`/`expect_gone` 写后断言（不符即停）；支持 `dry_run` 干跑预览 |
| `desktop_close_app` | L2 | 关闭指定桌面应用程序 |

</details>

<details>
<summary><strong>3. PC 系统控制（6 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `pc_screenshot` | L0 | 截取全屏或指定窗口画面并保存为产物 |
| `pc_window_list` | L0 | 枚举多显示器桌面窗口信息 |
| `pc_clipboard` | L1 | 读取或写入系统剪贴板 |
| `pc_open` | L1 | 用系统默认程序打开本地文件、目录或链接 |
| `pc_notify` | L1 | 发送系统原生桌面通知 |
| `pc_process_kill` | L2 | 按 PID 结束本机进程 |

</details>

<details>
<summary><strong>4. 系统运维与 Docker（4 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `ops_sys_info` | L0 | 采集 CPU、内存、磁盘、系统版本与运行时长 |
| `ops_docker_ps` | L0 | 列出 Docker 容器，精准区分守护进程未启动/权限不足/命令异常 |
| `ops_docker_logs` | L0 | 获取指定 Docker 容器的尾部日志 |
| `ops_docker_action` | L1 / L2 | 启动/重启（L1）或停止/删除（L2 审批）Docker 容器 |

</details>

<details>
<summary><strong>5. 浏览器 CDP、集群与技能（5 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `browser_navigate_snapshot` | L1 | 通过 CDP 操控 Chrome/Edge 跳转并提取交互元素，支持 `auto_launch` 与按端口隔离配置目录 |
| `cluster_list_nodes` | L0 | 列出所有在线本地与远端节点及其能力标签 |
| `artifact_read` | L0 | 读取截图、快照和大日志等产物文件 |
| `skill_list` | L0 | 列出工作区中可用的 Markdown 技能 |
| `skill_load` | L0 | 按名称读取完整技能说明 |

</details>

---

## 安全与治理机制

- **L0 / L1 / L2 分级权限**：只读（L0）免打扰自动执行；常规修改（L1）记录完整审计；破坏性操作（L2，如删文件、杀进程、停容器、关应用）自动挂起并等待你在 Web 控制台点击确认。
- **工作区路径沙箱**：所有文件读写工具强制规范化路径，阻断越权访问 `--workspace` 之外的目录。
- **Bearer Token 鉴权**：`/mcp`、`/api/*` 与 `/ws/node` 全部启用鉴权校验。
- **SQLite WAL 审计日志**：每一次工具调用、审批决策与异步任务状态都完整持久化在 `.forgedock/forgedock.db`。

---

## 常用 CLI 参数与源码构建

### 常用子命令

```bash
# 本地一体化模式（Hub + 内嵌本地节点）
forgedock local --workspace <目录> --listen 127.0.0.1:8765 --token <密钥> [--mcp-config <文件>] [--auto-approve-l2]

# 独立 Hub 模式（多节点中心控制面）
forgedock hub --listen 0.0.0.0:8765 --token <MCP密钥> --node-token <节点密钥>

# 远端执行节点模式（反向接入 Hub）
forgedock node --hub wss://<中心地址>/ws/node --node-id <节点名> --token <节点密钥> --workspace <目录>
```

### 从源码构建

需要 **Rust 1.80+** 与 **Node.js 20+**（用于构建内嵌前端控制台）：

```bash
git clone https://github.com/43aquarius/forgedock.git
cd forgedock

# 1. 构建内嵌 Web 控制台
cd apps/console && npm ci && npm run build && cd ../..

# 2. 编译统一版 ForgeDock（默认启用内嵌桌面 GUI 引擎）
cargo build --release -p forgedock-cli
# 产物位置：target/release/forgedock（Windows 下为 forgedock.exe）
```

---

## 常见问题

<details>
<summary><strong>1. ChatGPT / Gemini 提示无法连接到 <code>127.0.0.1</code>？</strong></summary>

网页版 AI 运行在云端，无法直接访问本机回环地址。请使用 `cloudflared tunnel --url http://127.0.0.1:8765`、ngrok 或 Tailscale Funnel 映射出 HTTPS 地址，并填入 `https://<公网域名>/mcp`。

</details>

<details>
<summary><strong>2. macOS 上使用 <code>desktop_*</code> 桌面工具需要什么权限？</strong></summary>

请在「系统设置 → 隐私与安全性 → 辅助功能（Accessibility）」中勾选运行 ForgeDock 的终端应用（如 Terminal、iTerm2、VS Code），保存后重启 ForgeDock 即可。

</details>

<details>
<summary><strong>3. 本地已经打开了 Chrome / Edge，CDP 连接报错怎么办？</strong></summary>

调用 `browser_navigate_snapshot` 时传入 `auto_launch: true`。ForgeDock 会自动为调试端口分配独立的 `--user-data-dir` 并附加 `--remote-allow-origins=*`，既不冲突也不影响你正在使用的日常浏览器。

</details>

<details>
<summary><strong>4. 为什么 <code>shell_exec</code> 执行耗时命令时返回了 <code>job_id</code>？</strong></summary>

为了避免触发 MCP 客户端请求超时（`DEADLINE_EXCEEDED`），`shell_exec` 同步等待默认上限为 8 秒（最高 20 秒），超过后会自动无缝转为后台任务并返回 `job_id`，AI 调用 `job_poll` 即可拉取完整输出与退出码。

</details>

---

## 开源协议与致谢

- 本项目基于 [**MIT License**](LICENSE) 开源。
- 原生无障碍树桌面操控引擎基于 [**vercel-labs/agent-desktop**](https://github.com/vercel-labs/agent-desktop)（Apache-2.0）。

<div align="center">

<img src="docs/images/hero-banner.svg" alt="PraxLink — 跨设备 Rust MCP 运行时与 Android 节点" width="100%" />

<br />

[![Release](https://img.shields.io/github/v/release/43aquarius/praxlink?style=flat-square&color=38BDF8&label=Release)](https://github.com/43aquarius/praxlink/releases/latest)
[![License](https://img.shields.io/badge/License-Apache--2.0-818CF8?style=flat-square)](Cargo.toml)
[![Rust](https://img.shields.io/badge/Rust-1.80%2B-F59E0B?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platforms](https://img.shields.io/badge/Platforms-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android-2DD4BF?style=flat-square)](#快速开始)
[![Tools](https://img.shields.io/badge/Built--in%20Tools-41%20Native-A855F7?style=flat-square)](#内置-41-个工具全览)

<p align="center">
  <a href="README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <a href="#快速开始">快速开始</a> •
  <a href="#系统架构">系统架构</a> •
  <a href="#android-双引擎节点">Android 节点</a> •
  <a href="#web-运行时控制台">控制台</a> •
  <a href="#多节点组网">多节点组网</a> •
  <a href="#安全与治理模型">安全模型</a> •
  <a href="#内置-41-个工具全览">41 个工具</a> •
  <a href="#常见问题">常见问题</a>
</p>

</div>

---

## 什么是 PraxLink？

**PraxLink** 是一个用 Rust 编写的跨设备 **MCP（Model Context Protocol）运行时**，并配套原生 **Android 节点 APK**。它能将 **ChatGPT 网页版**、**Gemini 网页版**、**Claude Desktop**、**Cursor** 或任何支持 Streamable HTTP 的 MCP 客户端，直接变成可横跨**本地电脑、远端 Linux 服务器与 Android 手机**的全栈工程与设备操控 Agent——内置代码读写与 Git、异步 Shell、A11y + 视觉桌面 GUI、Shizuku + VirtualDisplay 手机操控、Chrome/Edge CDP 浏览器、Docker 运维以及零信任人工审批治理。

为什么选择 PraxLink？
- **零额外 API Token 账单**：直接复用已有的 ChatGPT / Gemini 网页版订阅，在一个对话里统一调度 PC、云主机和 Android 手机。
- **单二进制 + 轻量 Android APK**：单个 `forgedock` 二进制完整内嵌 Hub 控制面、中英双语 Web 控制台（`/ui`）、SQLite WAL 审计库与原生桌面 GUI 引擎（`vercel-labs/agent-desktop`）；手机端安装 `praxlink.apk` 即可免 Root 出站接入。
- **默认零信任安全可控**：三角色 Token 隔离（`admin / mcp / node`）、**L0 / L1 / L2** 分级审批、Android **敏感页面拦截（SensitiveScreenGuard）** 与 Hub 签发 `ApprovedOnce` 放行，以及一键/双按 `Esc` **全局急停（E-STOP）**。

---

## 核心特性

| 能力域 | 核心亮点 |
| :--- | :--- |
| **代码、Git 与异步 Shell** | 工作区路径沙箱内文件读写、精确替换补丁（`fs_patch`）、glob/regex 搜索、Git 状态与双栏 Diff；`shell_exec` 默认 8 秒同步等待（最高 20 秒），超时自动转后台 `job_id`（`job_poll`/`job_kill`），自带 300 秒进程树看门狗。 |
| **混合桌面 GUI（A11y + 视觉）** | 内嵌 `vercel-labs/agent-desktop`（Windows UIA / macOS AX / Linux AT-SPI），自动检测 `tree_status`（`rich`/`thin`/`empty`），支持 `desktop_find`（含 `near_text` 同行锚点上下文）、`desktop_batch`（单轮最多 12 步 + `dry_run`）、0–1000 归一化坐标与 `grid`/`crop` 网格裁剪、`FrameChangeGate` 变化门控截图及剪贴板无损中文输入（`desktop_input_paste`）。 |
| **Android 双引擎手机节点** | 原生 `praxlink.apk`：支持 **Shizuku UID 2000 硬件隐身输入** + **按需无障碍**（空闲 60 秒自动关闭、HyperOS 异常自愈）、**VirtualDisplay 后台虚拟屏隔离（`screen=1`）**（含按包静音与自动恢复）、**SensitiveScreenGuard 敏感屏拦截**、点击后动态 **Settle** 校验、电池温控保护、Keystore AES-GCM 加密自动解锁、应用内自更新与中英双语界面。 |
| **PC 控制与浏览器 CDP** | 变化门控截屏、系统剪贴板、打开文件/网址/应用、系统通知、窗口与进程管理；`browser_navigate_snapshot` 支持 `auto_launch` 拉起独立端口隔离配置目录的 Chrome/Edge 调试实例，不干扰日常浏览器。 |
| **运维、Docker 与多节点 Mesh** | 集群主机监控（`ops_sys_info`）、Docker 容器状态/日志/启停（带守护进程/权限错误分级），以及穿透 NAT/防火墙的**反向 WebSocket 组网**（`/ws/node`）。 |
| **零信任安全与双语 Web 控制台** | 内嵌 React Web 控制台（`/ui`），支持**一键中英文切换**、实时 SSE 调用流、L2 与敏感屏一键审批卡片、多节点 Git Diff 工作台、集群广播 Shell、Token 隔离状态指示与 **`E-STOP (Esc×2)` 急停开关**。 |
| **上游 MCP 代理与技能库** | 支持 `--mcp-config mcp.json` 挂载任意社区 stdio MCP 服务（自动命名空间 `mcp_<server>__<tool>`），并通过 `skill_list` / `skill_load` 按需加载工作区 Markdown 技能手册。 |

---

## 系统架构

<div align="center">
  <img src="docs/images/architecture.svg" alt="PraxLink 系统架构图" width="100%" />
</div>

1. **第一层 — AI 客户端 / MCP Host**：ChatGPT 网页版、Gemini 网页版、Cursor、Claude Desktop 等通过 Bearer `mcp_token`（或共享 `token`）接入 `/mcp`。
2. **第二层 — PraxLink Hub 控制面**：执行三角色鉴权（`admin` / `mcp` / `node`）、L0/L1/L2 风险策略与急停拦截、Android 敏感屏 `ApprovedOnce` 令牌签发、SQLite WAL 审计落盘、上游 stdio MCP 代理，并托管双语 Web 控制台（`/ui`）。
3. **第三层 — 跨设备执行节点**：
   - **桌面与服务器节点**（`forgedock local` / `forgedock node`）：运行在 Windows、macOS、Linux 上，提供代码、Shell、桌面 GUI、CDP 与 Docker 能力。
   - **Android 手机节点**（`praxlink.apk`）：通过 `wss://.../ws/node` 反向出站连接 Hub，复用同一套 `desktop_*` / `pc_*` / `ops_*` MCP 工具协议。

---

## Android 双引擎节点

通过配套的 **`praxlink.apk`**，AI 可以在**免 Root、免数据线**的前提下安全操控真实 Android 手机：

- **双引擎隐身架构**：
  - **Shizuku 硬件输入（`UID 2000`）**：通过 `InputManager` 注入真实触控/滑动/按键事件，避免常驻无障碍服务指纹。
  - **按需无障碍 + 自动自愈**：仅在读取界面树（`desktop_snapshot` / `desktop_find` / `click_text`）或敏感屏校验时按需拉起，空闲 60 秒自动关闭，并针对 HyperOS/MIUI 做断连自愈。
- **VirtualDisplay 后台虚拟屏隔离（`screen=1`）**：
  - 可将自动化任务运行在独立离屏虚拟显示器上，不抢占用户当前正在使用的手机主屏。
  - 支持多屏无障碍窗口路由（`windowsOnAllDisplays`）、`ImageReader` 截图兜底、`TRUSTED` 标志优雅降级以及虚拟屏内按包静音与退出自动恢复。
- **SensitiveScreenGuard 敏感操作安全护栏（默认 Fail-Closed）**：
  - 在点击、滑动、输入前同时检查当前页面语义与点击坐标命中节点（`hitTestNode`）。
  - 遇到支付、转账、密码、验证码、卸载、删除等高危页面自动拦截（同时放行返回/取消等安全逃生动作），必须由 Hub 人工点击 **`ApprovedOnce`（批准一次）** 签发单次令牌后才允许执行。
- **稳定性与日常运维**：
  - 点击后动态 **Settle** 校验（`settle_ms` / `skip_settle`），实时判断操作是否真正触发界面变化。
  - 电池高温熔断保护、Android Keystore AES-GCM 加密锁屏 PIN 自动解锁、内置 **中文 / 英文** 界面切换，以及 GitHub Release 一键自更新。

- **纯单台手机模式 + 按需可选穿透组件（默认 ~5 MiB 零膨胀）**：
  - **零下载本机 MCP 服务**：内置纯 Kotlin 轻量 Streamable HTTP MCP 服务（`127.0.0.1:8765/mcp`，自动生成随机 Bearer Token），无需外部 Hub 或公网即可直接对接手机本机 **Termux**（Claude Code / OpenClaw / 脚本）；开启局域网监听（`0.0.0.0`）后可零下载直连 **官方 Tailscale App**。
  - **可选公网穿透按需下载（默认不内置）**：软件内按需一键下载、启停与彻底删除 **Cloudflare Tunnel**（免账号 Quick Tunnel / Token 模式）、**ngrok**（Authtoken / 固定域名）与 **Tailscale Funnel**（`tsbridge`），经 Shizuku 落盘到 `/data/local/tmp/forgedock-addons/` 运行，默认保持极小 APK 体积与低内存占用。
  - **3 栏分段暗黑工作台 + 可翻动实时日志**：全新 **Hub 组网 / 单机穿透 / 引擎与系统** 三栏切换，底部常驻可自由翻动、一键复制/清空的实时活动终端。

### 3 步接入 Android 手机

1. 前往 [GitHub Releases](https://github.com/43aquarius/praxlink/releases/latest) 下载安装 **`praxlink.apk`**。
2. *（推荐）* 通过无线调试启动 **Shizuku**，并在 PraxLink 中点击 **授权 Shizuku**。
3. 填写 Hub WebSocket 地址（`wss://<你的域名>/ws/node`）、节点 ID（如 `android-phone`）与 `--node-token`，选择 **自动模式**，点击 **连接 Hub** 即可。

> **示例指令**：*“调用 `cluster_list_nodes`，在 `android-phone` 上用 `desktop_batch`（`open_app` + `click_text`）打开目标应用完成签到，用 `desktop_find` 核对结果并汇总。”*

---

## Web 运行时控制台

运行 PraxLink 后打开 `http://127.0.0.1:8765/ui`（或你的公网 Hub `/ui`）即可进入实时治理控制台，顶部栏支持**一键切换中文 / 英文（`中文 / EN`）**。

<div align="center">
  <img src="docs/images/console-preview.svg" alt="PraxLink Web 运行时控制台预览" width="100%" />
</div>

- **节点拓扑与运维**：实时查看所有桌面、服务器与 Android 节点的 CPU/内存/磁盘/进程监控；支持单节点或勾选多节点广播执行 Shell、查看桌面窗口、管理 Docker 容器与日志、批量推送通知/打开链接/同步剪贴板。
- **实时调用流**：基于 SSE 展示每次 MCP 工具调用、耗时、风险等级、后台任务日志与行内审批卡片。
- **Git Diff 工作台**：按节点查看工作区未暂存 / 已暂存的左右双栏代码变更。
- **审批与策略 + 全局急停**：处理 L2 与 Android 敏感屏审批（批准一次 / 本会话放行 / 拒绝）、查看当前 L0/L1/L2 零信任策略，并可点击 **`急停 (Esc×2)`** 或连按两次 `Esc` 立即终止后台任务、拒绝待审批项并冻结所有写操作。

---

## 快速开始

### 1. 下载可执行文件与 APK

前往 [**GitHub Releases**](https://github.com/43aquarius/praxlink/releases/latest) 获取最新版本：

| 平台 | 下载文件 | 安装 / 运行 |
| :--- | :--- | :--- |
| **Windows (x64)** | `forgedock.exe` | 下载后直接在 PowerShell / 终端运行 |
| **macOS (Apple Silicon / Intel)** | `forgedock-macos.tar.gz` | `tar -xzf forgedock-macos.tar.gz && chmod +x forgedock` |
| **Linux (x64)** | `forgedock-linux.tar.gz` | `tar -xzf forgedock-linux.tar.gz && chmod +x forgedock` |
| **Android (8.0+ / API 26+)** | `praxlink.apk` | 安装到手机后配置 Hub 地址与 Node Token 接入 |

### 2. 本地一键启动

**Windows（PowerShell）：**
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

加上 `--auto-split-tokens`（或分别指定 `--mcp-token` 与 `--node-token`）即可启用三角色 Token 隔离。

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

> **提示**：随时运行 `curl http://127.0.0.1:8765/health` 查看运行状态、版本号、Token 隔离与急停状态。

---

## 接入 AI 客户端

### 方式 A：ChatGPT 网页版 & Gemini 网页版

云端网页 AI 需要通过公网 HTTPS 访问，可使用 Cloudflare Quick Tunnel 快速穿透：

```bash
cloudflared tunnel --url http://127.0.0.1:8765
```

在 AI 客户端中添加自定义 MCP 服务器：
- **MCP Server URL**：`https://<你的域名>/mcp`
- **认证方式**：`Bearer Token` → 填写 `--mcp-token`（或 `--token`）

- **ChatGPT 网页版**：Settings → Connectors / Apps → Developer Mode → Add Custom MCP Server（[OpenAI 官方文档](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt)）。
- **Gemini 网页版**：设置 → 已关联的应用 → 开发者模式 → 添加自定义 MCP 服务器（[Google 帮助文档](https://support.google.com/gemini/answer/17209137?hl=en&co=GENIE.Platform%3DDesktop) · [开发者指南](https://developers.google.com/connected-apps/mcp/dev-mode)）。

### 方式 B：Cursor、Claude Desktop 等本地客户端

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

在**同一个** AI 对话中同时操控你的主力 PC、多台云端 Linux 服务器与 Android 手机。所有远端节点均通过 WebSocket **主动出站**连接 Hub（`/ws/node`），无需开放入站端口。

**1. 在云服务器或局域网主机启动 Hub（推荐三角色隔离）：**
```bash
./forgedock hub \
  --listen 0.0.0.0:8765 \
  --token "hub-admin-secret" \
  --mcp-token "ai-client-mcp-secret" \
  --node-token "mesh-node-secret"
```

**2. 在其他电脑或服务器上接入 Node：**
```bash
./forgedock node \
  --hub "wss://hub.example.com/ws/node" \
  --id "prod-linux-01" \
  --token "mesh-node-secret" \
  --workspace "/srv/app"
```

**3. 接入 Android 手机**：在 `praxlink.apk` 中填入相同的 `wss://hub.example.com/ws/node` 与 `mesh-node-secret`。

---

## 上游 MCP 代理与技能库

### 挂载第三方 stdio MCP 服务（`--mcp-config`）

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

启动时传入 `--mcp-config mcp.json`，代理工具将自动以 `mcp_<server>__<tool>` 暴露在同一个 `/mcp` 端点下。

### 可复用 Markdown 技能库（`--skills-dir`，默认 `.forgedock/skills`）

将操作手册保存为 `.forgedock/skills/<名称>/SKILL.md`，AI 可通过 `skill_list` 发现并通过 `skill_load` 按需加载。

---

## 内置 41 个工具全览

风险分级：**L0**（只读自动放行）、**L1**（可逆写入/操作 + 实时审计）、**L2**（高危/破坏性操作，触发 Web 控制台人工审批）。

<details open>
<summary><strong>1. 代码开发、文件系统、Git 与异步任务（10 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `fs_read` | L0 | 按行号读取工作区沙箱内的文件内容 |
| `fs_glob` | L0 | 按 glob 模式快速检索工作区文件 |
| `fs_grep` | L0 | 使用正则表达式搜索工作区文本内容 |
| `git_status_diff` | L0 | 查看 Git 分支、状态与暂存/未暂存 Diff |
| `fs_write` | L1 | 在工作区内新建或覆盖写入文件 |
| `fs_patch` | L1 | 精确查找替换修改工作区文件 |
| `fs_delete` | L2 | 删除工作区内的文件或目录 |
| `shell_exec` | L1 / L2 | 执行 Shell 命令（默认 8s / 最高 20s 同步等待，超时自动转后台 `job_id`；匹配高危正则时触发 L2 审批） |
| `job_poll` | L0 | 增量拉取后台任务的 stdout/stderr 与退出码 |
| `job_kill` | L1 | 终止运行中的后台任务及其子进程树 |

</details>

<details open>
<summary><strong>2. 混合桌面与 Android GUI 操控 — A11y + 视觉（16 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `desktop_list_windows` | L0 | 列出可访问的桌面窗口或 Android 显示器/窗口 |
| `desktop_list_apps` | L0 | 列出运行中的桌面应用或 Android 应用 |
| `desktop_snapshot` | L0 | 采集无障碍树（`@snapshot:eN`），含 `tree_status`、`frame_hash` 及 `previous_frame` 无变化去重 |
| `desktop_find` | L0 | 按 text/name/role/value/description/`native_id`/`near_text` 定向搜索控件并返回上下文 |
| `desktop_screenshot` | L0 | 截取窗口/屏幕 JPEG，支持 0–1000 网格叠加（`grid`）、局部放大裁剪（`crop`）、`include_base64` 与变化门控（`frame_seq`/`diff_score`） |
| `desktop_focus_window` | L1 | 将目标桌面窗口或 Android 应用/屏幕置于前台 |
| `desktop_click` | L1 | 点击 `@snapshot:eN` 控件，支持 `headed`、`return_snapshot`/`return_screenshot` 及 Android `settle_ms`/`skip_settle` |
| `desktop_type` | L1 | 向 `@snapshot:eN` 控件输入文本，支持单轮操作后立即返回观测结果 |
| `desktop_press` | L1 | 发送键盘快捷键（`Enter`/`Ctrl+S`/`Cmd+C`）或 Android 系统键（`Back`/`Home`/`Recents`） |
| `desktop_click_at` | L1 | 0–1000 归一化坐标视觉兜底点击，支持 `settle_ms`/`grid`/`crop` |
| `desktop_scroll_at` | L1 | 在窗口或屏幕指定 0–1000 坐标处滚动 |
| `desktop_drag` | L1 | 在两个控件引用或 0–1000 坐标之间拖拽/滑动，支持自定义 `duration_ms` |
| `desktop_input_paste` | L1 | 剪贴板无损中文/IME 输入（备份 → 粘贴 → 可选回车 → 还原） |
| `desktop_wait_for` | L0 | 指数退避轮询界面树，直到 `until_text` 出现、`until_gone` 消失或 `until_frame_changed` |
| `desktop_batch` | L1 | 单轮批量执行最多 12 个确定性步骤（`open_app`/`focus_window`/`click`/`click_text`/`click_at`/`drag`/`swipe`/`type`/`input_paste`/`press`/`scroll_at`/`wait`/`expect_text`/`expect_gone`），支持 `dry_run` |
| `desktop_close_app` | L2 | 关闭运行中的桌面或 Android 应用 |

</details>

<details open>
<summary><strong>3. PC 与设备控制（6 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `pc_screenshot` | L0 | 全屏截图并作为 MCP ImageContent 返回（带变化门控 `frame_seq`/`diff_score`） |
| `pc_window_list` | L0 | 枚举当前桌面所有打开的窗口 |
| `pc_clipboard` | L1 | 读取或写入操作系统剪贴板 |
| `pc_open` | L1 | 使用系统默认方式打开文件、目录、网址或应用 URI |
| `pc_notify` | L1 | 发送原生桌面/系统通知 |
| `pc_process_kill` | L2 | 按 PID 结束本地进程 |

</details>

<details open>
<summary><strong>4. 运维与 Docker（4 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `ops_sys_info` | L0 | 采集 CPU、内存、磁盘、运行时间、Top 进程（Android 端额外包含电量/温度/虚拟屏状态） |
| `ops_docker_ps` | L0 | 列出 Docker 容器并给出清晰的守护进程/权限诊断 |
| `ops_docker_logs` | L0 | 获取指定容器尾部日志 |
| `ops_docker_action` | L1 / L2 | `start`/`restart`（L1）或 `stop`/`remove`（L2 人工审批） |

</details>

<details open>
<summary><strong>5. 浏览器 CDP、集群与技能（5 个）</strong></summary>

| 工具名 | 风险 | 说明 |
| :--- | :---: | :--- |
| `browser_navigate_snapshot` | L1 | 通过 Chrome/Edge CDP 打开网页并提取交互式 DOM，支持 `auto_launch` 与按端口隔离的 `--user-data-dir` |
| `cluster_list_nodes` | L0 | 列出当前在线的本地、远端与 Android 节点 |
| `artifact_read` | L0 | 按 `artifact_id` 分段读取转存的大体积日志或产物 |
| `skill_list` | L0 | 列出工作区可用的 Markdown 技能 |
| `skill_load` | L0 | 按名称加载技能完整说明 |

</details>

---

## 安全与治理模型

- **三角色 Token 隔离**：分别使用 `--token`（管理端 `/api/*` 与 `/ui`）、`--mcp-token`（AI 接入 `/mcp`）与 `--node-token`（远端节点 `/ws/node`），或使用 `--auto-split-tokens` 自动拆分。即便远端节点凭证泄露，也无法反调 `/mcp` 或管理接口。
- **L0 / L1 / L2 风险分级审批**：只读工具自动放行，写操作实时审计，高危操作（如 `fs_delete`、`pc_process_kill`、`desktop_close_app`、`ops_docker_action stop/remove` 及高危 Shell 命令）自动暂停等待控制台人工审批。
- **Android 敏感屏护栏（SensitiveScreenGuard）**：默认 Fail-Closed 检查敏感页面与坐标命中控件（`hitTestNode`），只有经 Hub 人工点击 **`ApprovedOnce`** 签发的单次令牌才能放行，AI 客户端无法自行绕过。
- **全局急停（`E-STOP` / `Esc×2`）**：立即终止所有运行中的后台任务、拒绝所有待审批请求，并阻断后续一切 L1/L2 变更操作直至人工恢复。
- **工作区路径沙箱与 SQLite WAL 审计**：`fs_*` 全链路规范化路径防逃逸；所有调用、审批决定与任务事件均持久化到 `.forgedock/forgedock.db`。

---

## CLI 参数与源码构建

### 常用子命令

```bash
# 本地一体化模式（Hub + 内嵌本地 Node）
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

# 独立中心 Hub（多节点与 Android 组网）
forgedock hub \
  --listen 0.0.0.0:8765 \
  --token <ADMIN_TOKEN> \
  [--mcp-token <MCP_TOKEN>] \
  [--node-token <NODE_TOKEN>] \
  [--auto-split-tokens]

# 远端执行节点
forgedock node \
  --hub wss://<HOST>/ws/node \
  --id <NODE_ID> \
  --token <NODE_TOKEN> \
  --workspace <DIR>
```

### 从源码编译

需要 **Rust 1.80+**、**Node.js 20+**（用于构建内嵌双语控制台），如需构建 Android APK 还需 **JDK 17 + Android SDK 34**：

```bash
git clone https://github.com/43aquarius/praxlink.git
cd forgedock

# 1. 构建内嵌中英双语 Web 控制台
cd apps/console && npm ci && npm run build && cd ../..

# 2. 编译单二进制 PraxLink
cargo build --release -p forgedock-cli
# 产物：target/release/forgedock（Windows 为 forgedock.exe）

# 3. （可选）构建 Android 节点 APK
cd apps/android-node && ./gradlew assembleRelease
# 产物：apps/android-node/app/build/outputs/apk/release/app-release.apk
```

---

## 常见问题

<details>
<summary><strong>1. 为什么 ChatGPT / Gemini 网页版无法连接本地地址？</strong></summary>

云端 AI 平台无法直接访问 `127.0.0.1`。请使用 `cloudflared tunnel --url http://127.0.0.1:8765`、ngrok、Tailscale Funnel 或 Nginx/Caddy 反向代理提供公网 HTTPS，再填写 `https://<你的域名>/mcp`。

</details>

<details>
<summary><strong>2. macOS 使用 <code>desktop_*</code> 工具提示无权限</strong></summary>

请在 *系统设置 → 隐私与安全性 → 辅助功能* 中为你的终端应用（Terminal、iTerm2、Warp 或 VS Code）勾选授权，并重启 PraxLink。

</details>

<details>
<summary><strong>3. Android 手机 Shizuku 与后台保活（HyperOS / MIUI）</strong></summary>

通过系统无线调试启动 Shizuku，并为 PraxLink 与 Shizuku 关闭电池优化；如需按需读取控件树又不希望无障碍常驻，请勾选 **按需启用无障碍**。在 HyperOS/MIUI 上建议开启自启动并在最近任务中加锁以保持 WebSocket 长连接稳定。

</details>

<details>
<summary><strong>4. 主浏览器开着时 Chrome/Edge CDP 连接失败</strong></summary>

调用 `browser_navigate_snapshot` 时传入 `auto_launch: true`。PraxLink 会以按端口隔离的 `--user-data-dir` 自动拉起独立调试实例，不干扰日常主浏览器数据。

</details>

<details>
<summary><strong>5. <code>shell_exec</code> 运行耗时构建或测试会超时吗？</strong></summary>

不会。`shell_exec` 默认同步等待 8 秒（最高 20 秒）以避开 MCP 请求超时，超时后会自动转为后台任务并返回 `job_id`，通过 `job_poll` 增量查看输出或用 `job_kill` 终止。

</details>

---

## 开源协议与致谢

- 本项目基于 **Apache-2.0** 协议开源（见 [`Cargo.toml`](Cargo.toml)）。
- 原生桌面无障碍树自动化引擎基于 [**vercel-labs/agent-desktop**](https://github.com/vercel-labs/agent-desktop)（Apache-2.0）。
- Android 免 Root 硬件输入与特权能力依托 [**Shizuku**](https://github.com/RikkaApps/Shizuku)。

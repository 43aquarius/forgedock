# ForgeDock

**工程级多端 MCP 运行时（Rust 单二进制）** — 让 **ChatGPT 网页版**、**Gemini 网页版**、**Claude**、**Cursor** 等 AI 客户端安全地操控你的本地电脑、内网主机与云端 VPS。

[![Release](https://img.shields.io/github/v/release/43aquarius/forgedock)](https://github.com/43aquarius/forgedock/releases)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

---

## 核心特性

- **双版本发行（标准版 / 桌面全能版）**：
  - **Standard 标准版**（轻量单二进制，25 个内置工具）：适合开发工程、运维、基础 PC 控制；支持通过 `--enable-desktop` 或 `--mcp-config` 动态挂载外部 `agent-desktop` 及任意第三方 stdio MCP 服务。
  - **Full 桌面全能版**（内嵌 `vercel-labs/agent-desktop` 引擎，33 个内置工具）：零外部依赖，直接原生读取 Windows UIA / macOS AX / Linux AT-SPI 桌面无障碍树，精准点击、输入、快捷键操作任意桌面软件。
- **单二进制三模运行**：一个可执行文件同时支持 `forgedock local`（单机一体）、`forgedock hub`（公网控制面）、`forgedock node`（轻量执行节点）。
- **零端口暴露反向组网**：内网电脑 / GPU 服务器通过 WebSocket 主动连向公网 Hub，无需公网 IP 或路由器端口转发。
- **开箱直连网页版 AI**：原生支持 MCP Streamable HTTP，同时提供 **URL 密钥路径认证**（`/mcp/<token>`，适配 ChatGPT / Gemini 网页版免 OAuth 直连）与标准 `Authorization: Bearer <token>` 请求头认证。
- **零信任分级人工审批（L0 / L1 / L2）**：
  - **L0（自动放行）**：读文件、查 Git Diff、系统监控、Docker 查询、截屏、读取窗口/无障碍树等只读操作。
  - **L1（放行 + 实时审计）**：Workspace 内改代码、普通 Shell 命令、桌面点击/输入/按键、启动/重启容器等。
  - **L2（强制挂起人工审批）**：命中高危操作（如 `fs_delete`、`pc_process_kill`、`desktop_close_app`、`rm -rf`、`git push -f`、`git reset --hard`、`curl | sh`、`docker stop/remove`）时自动暂停，等待你在控制台点击 **批准一次 / 本会话放行 / 拒绝** 后才执行。
- **内置 Web Runtime Console**：单二进制内嵌 React 控制台，打开浏览器即可实时查看 SSE 事件流、多机节点拓扑与宿主机遥测、双栏 Side-by-Side Git Diff 审查工作台，以及待审批队列。
- **防上下文爆炸（16KB 自动 Offload）**：超长命令输出自动落盘 SQLite（WAL 模式）生成 `artifact_id`，仅返回头尾摘要，AI 可按需通过 `artifact_read` 分页读取。

---

## 一、下载与安装

前往 [GitHub Releases](https://github.com/43aquarius/forgedock/releases/latest) 按需选择 **Standard 标准版** 或 **Full 桌面全能版**：

### 1. Standard 标准版（轻量，25 个内置工具，支持 `--enable-desktop` / `--mcp-config` 挂载外部 MCP）

| 平台 | 文件名 | 安装方式 |
| :--- | :--- | :--- |
| **Windows (x64)** | `forgedock.exe` | 下载即可直接运行，无需解压 |
| **macOS (Apple Silicon)** | `forgedock-macos.tar.gz` | `tar -xzf forgedock-macos.tar.gz && chmod +x forgedock` |
| **Linux (x64)** | `forgedock-linux.tar.gz` | `tar -xzf forgedock-linux.tar.gz && chmod +x forgedock` |

### 2. Full 桌面全能版（内嵌 `agent-desktop` 无障碍树引擎，33 个内置工具，零外部依赖）

| 平台 | 文件名 | 安装方式 |
| :--- | :--- | :--- |
| **Windows (x64)** | `forgedock-full.exe` | 下载即可直接运行，无需解压 |
| **macOS (Apple Silicon)** | `forgedock-full-macos.tar.gz` | `tar -xzf forgedock-full-macos.tar.gz && chmod +x forgedock-full` |
| **Linux (x64)** | `forgedock-full-linux.tar.gz` | `tar -xzf forgedock-full-linux.tar.gz && chmod +x forgedock-full` |

> **怎么选？**
> - 想**直接让 AI 点击操作本机桌面软件**（微信、记事本、设置面板、任意客户端），且不想装额外工具 → 直接下载 **Full 版（`forgedock-full.exe`）**。
> - 只做**写代码 / 跑命令 / 运维 / 挂自己已有的 MCP 工具**，追求更小体积 → 下载 **Standard 版（`forgedock.exe`）**。

<details>
<summary>从源码编译（可选）</summary>

需要 Rust 1.89+ 与 Node.js 20+：

```bash
git clone https://github.com/43aquarius/forgedock.git
cd forgedock

# 1. 构建内嵌 Web Console 前端
cd apps/console && npm ci && npm run build && cd ../..

# 2a. 编译 Standard 标准版
cargo build --release -p forgedock-cli

# 2b. 编译 Full 桌面全能版（内嵌 agent-desktop）
cargo build --release -p forgedock-cli --features embedded-desktop
```

</details>

---

## 二、保姆级教程：让 ChatGPT / Gemini 网页版控制你的电脑

网页版 AI 运行在云端，整体通信链路如下：

```text
ChatGPT / Gemini 网页版 (云端)
        │  HTTPS POST /mcp/<你的密钥>
        ▼
公网 HTTPS 入口 (Cloudflare Tunnel / Tailscale Funnel / VPS 反代)
        │  转发至本机 127.0.0.1:8765
        ▼
ForgeDock (运行在你的电脑上)
  ├── 内置 MCP 工具 + 桌面 GUI 引擎（受 --workspace 目录边界与 L0/L1/L2 策略保护）
  ├── 可选外部 stdio MCP 聚合（--enable-desktop / --mcp-config）
  └── Web Runtime Console（浏览器打开 http://127.0.0.1:8765 监控与审批）
```

按下面 **5 个步骤** 操作即可跑通。

### 第 1 步：启动本机 ForgeDock

先为自己准备一串**高强度随机密钥**（建议 32 位以上字母数字，例如用 `openssl rand -hex 24` 或密码管理器生成），然后指定一个**允许 AI 读写的工作目录**（`--workspace`）。

> **安全建议**：不要把整个 `C:\` 或 `/` 设为 `--workspace`，建议只开放某个具体项目文件夹（例如 `D:\Projects` 或 `~/workspace`）。`fs_*` 工具严格限制在 `--workspace` 目录内，无法越权读写外部文件。

**Windows（PowerShell，以 Full 版为例；Standard 版将文件名换为 `.\forgedock.exe`）：**

```powershell
.\forgedock-full.exe local `
  --workspace "D:\Projects" `
  --listen 127.0.0.1:8765 `
  --token "替换为你自己的32位以上随机密钥"
```

**macOS / Linux：**

```bash
./forgedock-full local \
  --workspace "$HOME/Projects" \
  --listen 127.0.0.1:8765 \
  --token "替换为你自己的32位以上随机密钥"
```

看到如下启动横幅即表示服务已就绪：

```text
============================================================
  ForgeDock v0.1.5 [full (embedded-desktop) | local mode] is running!
  Console   : http://127.0.0.1:8765/
  Health    : http://127.0.0.1:8765/health
  MCP URL   : http://127.0.0.1:8765/mcp  (Bearer Header)
  MCP Web   : http://127.0.0.1:8765/mcp/<YOUR_TOKEN>  (Path Auth)
  Workspace : D:\Projects
  Desktop   : Built-in Accessibility Tree (8 desktop_* tools)
  Press Ctrl+C to stop.
============================================================
```

> 也可以通过环境变量 `FORGEDOCK_TOKEN` 传递密钥，避免在命令行明文输入。

---

### 第 2 步：打开本机控制台确认运行正常

在浏览器访问：

```text
http://127.0.0.1:8765
```

右上角显示绿色 **`Live (SSE)`** 即表示一切正常。控制台包含 4 个标签页：
1. **Live Stream**：实时滚屏显示 AI 调用的每一个工具、耗时、风险等级（L0/L1/L2）与后台任务日志。
2. **Node Topology & Ops**：查看已连接的所有节点（本机 `local` + 远程节点）及本机 CPU / 内存 / Top 进程实时遥测。
3. **Git Diff Workbench**：双栏 Side-by-Side 审查 AI 对工作区代码做出的修改（支持切换 Unstaged / Staged）。
4. **Approvals & Policy**：集中处理挂起的 L2 高危审批，并查看当前生效的 L0/L1/L2 策略与正则黑名单。

---

### 第 3 步：把本机端口暴露为公网 HTTPS 地址

因为 ChatGPT 和 Gemini 网页版由云端服务器发起请求，**不能直接填 `http://127.0.0.1:8765`**，需要一个公网 HTTPS 隧道。以下任选一种即可：

#### 方案 A：Cloudflare Quick Tunnel（免费、免注册域名、10 秒搞定，推荐新手）

1. 安装 `cloudflared`：
   - **Windows**：`winget install Cloudflare.cloudflared`
   - **macOS**：`brew install cloudflared`
   - **Linux**：参考 [Cloudflare 官方下载](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/downloads/)
2. **新开一个终端窗口**（保持第 1 步的 `forgedock` 不要关），运行：
   ```bash
   cloudflared tunnel --url http://127.0.0.1:8765
   ```
3. 终端会输出一个临时公网 HTTPS 地址，例如：
   ```text
   https://random-words-here.trycloudflare.com
   ```
   那么你的 **MCP 完整接入地址** 就是：
   ```text
   https://random-words-here.trycloudflare.com/mcp/替换为你自己的32位以上随机密钥
   ```
   *(注：Quick Tunnel 每次重启域名会变化；如需固定域名，可在 Cloudflare Zero Trust 免费创建 Named Tunnel。)*

#### 方案 B：Tailscale Funnel（已用 Tailscale 的用户推荐）

```bash
tailscale funnel 8765
```

会得到固定域名 `https://<你的机器名>.<你的tailnet>.ts.net`，MCP 地址即为 `https://<你的域名>/mcp/<你的密钥>`。

#### 方案 C：公网 VPS + 反向节点（长期稳定、多机控制）

见下方 [三、进阶用法：多机编排（Hub + Node）](#三进阶用法多机编排hub--node)。

---

### 第 4 步：在 AI 网页版或客户端中填入 MCP 地址

#### 1. ChatGPT 网页版（`chatgpt.com`）

> 需要支持自定义 MCP 插件的账号权限（详见 [OpenAI Help Center](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt)）。

1. 打开 `https://chatgpt.com/plugins`，点击右上角 **`+`** → 选择 **Add custom MCP server**。
2. 填写表单：
   - **Name**：`ForgeDock`
   - **Server URL**：填入第 3 步得到的完整带密钥地址：`https://<你的公网域名>/mcp/<你的密钥>`
   - **Authentication**：选择 **`No authentication`**（密钥已在 URL 路径中安全校验，无需再配置 OAuth）。
3. 勾选风险确认框 → 点击 **Create as a plugin**，等待扫描出内置工具（Standard 版 25 个，Full 版 33 个）后点击安装。
4. 新建对话，在输入框键入 `@ForgeDock` 即可直接指挥它操作你的电脑。

#### 2. Gemini 网页版（`gemini.google.com`）

> 详见 [Google Help 自定义应用指南](https://support.google.com/gemini/answer/17209137?hl=en&co=GENIE.Platform%3DDesktop) 与 [Gemini Apps Developer Mode](https://developers.google.com/connected-apps/mcp/dev-mode)。

1. 打开 Gemini 网页版，进入 **Settings → Apps** 添加自定义 MCP 应用，或直接访问开发者调试模式：`https://gemini.google.com/devmode`。
2. 点击 **`+ Create new`**，填入：
   - **Server URL**：`https://<你的公网域名>/mcp/<你的密钥>`
   - **Authentication**：选择无额外认证（由 URL 路径密钥校验）。
3. 保存并完成工具列表发现后，即可在对话中直接调用 ForgeDock 工具。

#### 3. Cursor / Claude Desktop / 支持 Bearer Header 的本地 MCP 客户端

同一台电脑上的本地客户端**无需公网隧道**，直接连本机 `http://127.0.0.1:8765/mcp` 并带上标准 Bearer 请求头即可：

```json
{
  "mcpServers": {
    "forgedock": {
      "url": "http://127.0.0.1:8765/mcp",
      "headers": {
        "Authorization": "Bearer 替换为你自己的32位以上随机密钥"
      }
    }
  }
}
```

---

### 第 5 步：测试你的第一条指令

连接成功后，在 ChatGPT / Gemini 网页版里依次尝试下面 3 条指令：

1. **只读测试（L0 自动执行）**：
   > “调用 `ops_sys_info` 查看我电脑现在的 CPU、内存占用和前 5 个进程。”
2. **桌面 GUI 测试（Full 版，L0/L1）**：
   > “调用 `desktop_list_windows` 列出我电脑上打开的窗口，再对其中一个窗口做 `desktop_snapshot`。”
3. **高危审批测试（L2 人工拦截）**：
   > “帮我执行命令 `rm -rf ./test_dir`。”
   - 此时 AI 的调用会自动**挂起等待**；
   - 切回本机浏览器 `http://127.0.0.1:8765`，在 **Live Stream** 或 **Approvals & Policy** 页点击 **拒绝（Reject）**，AI 会立刻收到 `[REJECTED BY HUMAN]` 而不会执行危险命令。

---

## 三、进阶用法：挂载外部 MCP（`--enable-desktop` 与 `--mcp-config`）

如果你使用的是 **Standard 标准版**，或者想把本机其他第三方 stdio MCP（如官方 `agent-desktop`、Playwright、SQLite、GitHub MCP 等）统一聚合到 ForgeDock 的公网 HTTPS 入口和 L0/L1/L2 审计体系中：

### 1. 一键挂载外部 `agent-desktop mcp`

确保系统 `PATH` 中已安装 `agent-desktop` 后，启动时加上 `--enable-desktop`：

```bash
./forgedock local --workspace "$HOME/Projects" --token "你的密钥" --enable-desktop
```

ForgeDock 会自动拉起 `agent-desktop mcp`，将其所有工具以 `mcp__agent_desktop__<tool>` 前缀暴露给云端 AI。

### 2. 通过 `--mcp-config` 挂载任意第三方 stdio MCP

新建 `mcp.json`（完全兼容 Claude Desktop / Cursor 标准 `mcpServers` 格式）：

```json
{
  "mcpServers": {
    "agent-desktop": {
      "command": "agent-desktop",
      "args": ["mcp"]
    },
    "filesystem-extra": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/path/to/dir"]
    }
  }
}
```

启动时传入 `--mcp-config mcp.json`：

```bash
./forgedock local --workspace "$HOME/Projects" --token "你的密钥" --mcp-config mcp.json
```

---

## 四、进阶用法：多机编排（Hub + Node）

如果你想在一个对话里**同时控制家里 Windows 电脑 + 实验室 Linux GPU + 公网 VPS**：

### 1. 在公网 VPS 启动 Hub 控制面

```bash
./forgedock hub \
  --listen 127.0.0.1:8765 \
  --token "你的高强度随机密钥"
```

配合 Caddy 自动申请 HTTPS 证书（`Caddyfile` 示例）：

```caddy
mcp.yourdomain.com {
    reverse_proxy 127.0.0.1:8765
}
```

### 2. 在每台需要被控制的电脑上启动 Node

**Windows 开发机（如需远程桌面 GUI 控制请使用 `forgedock-full.exe`）：**
```powershell
.\forgedock-full.exe node `
  --hub "wss://mcp.yourdomain.com/ws/node" `
  --id "win-pc" `
  --workspace "D:\Projects" `
  --token "你的高强度随机密钥"
```

**内网 Linux / GPU 服务器：**
```bash
./forgedock node \
  --hub "wss://mcp.yourdomain.com/ws/node" \
  --id "gpu-box" \
  --workspace "/home/user/code" \
  --token "你的高强度随机密钥"
```

### 3. 在 AI 对话中跨机调度

- 问 AI：“调用 `cluster_list_nodes` 看看有哪些机器在线。”
- 问 AI：“帮我查一下 `gpu-box` 上的系统负载和 Docker 容器状态，然后把结果写到 `win-pc` 的 `report.md` 里。”

---

## 五、进阶用法：本地 Skills 与浏览器接管（CDP）

### 1. 渐进式 Skills 加载

在启动目录创建 `.forgedock/skills/<skill-name>/SKILL.md`（可通过 `--skills-dir` 自定义路径），AI 会先通过 `skill_list` 低成本浏览摘要，再按需 `skill_load` 读取完整说明。

### 2. 原生 CDP 接管已登录浏览器

带 `--remote-debugging-port=9222` 启动 Chrome / Edge，即可让 AI 调用 `browser_navigate_snapshot` 复用已登录会话并提取精简交互 DOM 快照。

---

## 六、内置工具一览（Standard 25 个 / Full 33 个）

| 分类 | 工具名 | 说明 | 支持跨机 `node` | 默认风险等级 |
| :--- | :--- | :--- | :---: | :--- |
| **开发工程** | `fs_read` | 按行读取 Workspace 内文件 | 是 | L0 |
| | `fs_write` | 新建或覆写 Workspace 内文件（自动建父目录） | 是 | L1 |
| | `fs_patch` | 精确 Search-and-Replace 局部替换 | 是 | L1 |
| | `fs_delete` | 删除 Workspace 内文件或目录 | 是 | **L2** |
| | `fs_glob` | 按通配符快速查找工作区文件（自动忽略 `.git`/`node_modules`/`target`） | 是 | L0 |
| | `fs_grep` | 正则全仓搜代码（返回紧凑 `path:line:content`） | 是 | L0 |
| | `git_status_diff` | 查看 Git 状态与 Unified Diff（支持 `staged`） | 是 | L0 |
| | `shell_exec` | 执行命令（超时自动转后台并返回 `job_id`） | 是 | L1 / **L2**（命中高危正则） |
| | `job_poll` | 增量拉取后台任务状态与日志 | 是 | L0 |
| | `job_kill` | 强制终止后台任务并清理整棵进程树 | 是 | L1 |
| **桌面 GUI 控制** *(Full 版内置)* | `desktop_snapshot` | 读取目标窗口 OS 无障碍树并返回 `@snapshot:eN` 交互控件索引 | 是 | L0 |
| | `desktop_click` | 按 `@snapshot:eN` 精准点击桌面控件 | 是 | L1 |
| | `desktop_type` | 向指定桌面输入框输入文本 | 是 | L1 |
| | `desktop_press` | 发送键盘按键或组合快捷键（如 `Enter`、`Ctrl+S`、`Cmd+C`） | 是 | L1 |
| | `desktop_list_windows` | 列出无障碍引擎可见的所有桌面窗口及 ID | 是 | L0 |
| | `desktop_list_apps` | 列出运行中的桌面应用 | 是 | L0 |
| | `desktop_focus_window` | 将指定桌面窗口置顶激活 | 是 | L1 |
| | `desktop_close_app` | 关闭运行中的桌面应用程序 | 是 | **L2** |
| **电脑基础控制** | `pc_screenshot` | 截取当前桌面屏幕保存为 PNG（可选返回 base64） | 是 | L0 |
| | `pc_clipboard` | 读取（L0）或写入（L1）系统剪贴板 | 是 | L0 / L1 |
| | `pc_open` | 调用系统默认程序打开网页 URL、文件、目录或应用 | 是 | L1 |
| | `pc_notify` | 在目标电脑弹出原生桌面系统通知 | 是 | L1 |
| | `pc_window_list` | 列出当前打开的桌面应用窗口（PID、进程名、标题） | 是 | L0 |
| | `pc_process_kill` | 按 PID 结束运行中的系统进程 | 是 | **L2** |
| **运维监控** | `ops_sys_info` | 采集 CPU、内存、磁盘、负载与 Top 进程 | 是 | L0 |
| | `ops_docker_ps` | 列出运行中或全部 Docker 容器 | 是 | L0 |
| | `ops_docker_logs` | 拉取指定容器最新日志 | 是 | L0 |
| | `ops_docker_action` | 启停/重启/删除容器（`start`/`restart` L1，`stop`/`remove` L2） | 是 | L1 / **L2** |
| **集群与扩展** | `cluster_list_nodes` | 列出所有在线节点及 OS/架构信息 | — | L0 |
| | `artifact_read` | 分页读取超过 16KB 被自动 Offload 的输出产物 | — | L0 |
| | `skill_list` | 列出本地可用 Skills 摘要 | — | L0 |
| | `skill_load` | 按需加载指定 Skill 的完整 `SKILL.md` | — | L0 |
| | `browser_navigate_snapshot` | 通过 CDP 控制本地浏览器并提取精简交互快照 | — | L1 |

---

## 七、命令行参数速查

```bash
# 1. 单机一体模式（本机同时作为 Hub + 执行节点）
forgedock local \
  --workspace <工作目录，默认当前目录> \
  --listen <监听地址，默认 127.0.0.1:8765> \
  --token <访问密钥，也可设环境变量 FORGEDOCK_TOKEN> \
  --skills-dir <Skills目录，默认 .forgedock/skills> \
  --mcp-config <可选：外部 stdio MCP 配置文件路径> \
  --enable-desktop # 可选：挂载外部 agent-desktop mcp

# 2. 公网控制面模式（部署在 VPS）
forgedock hub \
  --listen <监听地址，默认 0.0.0.0:8765> \
  --token <访问密钥，必填> \
  --skills-dir <Skills目录，默认 .forgedock/skills> \
  --mcp-config <可选：外部 stdio MCP 配置文件路径> \
  --enable-desktop # 可选：挂载外部 agent-desktop mcp

# 3. 远程执行节点模式（部署在被控电脑/内网服务器）
forgedock node \
  --hub <Hub WebSocket 地址，如 wss://mcp.example.com/ws/node> \
  --id <节点唯一名称，如 win-pc> \
  --workspace <允许访问的工作目录> \
  --token <与 Hub 一致的密钥>
```

---

## 八、常见问题排查（FAQ）

1. **网页版连接报 `401 Unauthorized`**
   - 检查 URL 末尾的密钥是否与启动 `--token` 完全一致（不要多空格，也不要漏掉 `/mcp/` 前缀，正确格式为 `https://你的域名/mcp/你的密钥`）。
2. **网页版提示无法连接到服务器 / 超时**
   - 确认 `forgedock` 和 `cloudflared`（或反代）都在运行中；
   - 在浏览器直接打开 `https://你的域名/health`，正常应返回 `{"flavor":"full","status":"ok","version":"0.1.5"}`（或 `"standard"`）。
3. **macOS 上使用 Full 版 `desktop_*` 工具无响应**
   - 首次使用时需在 **系统设置 → 隐私与安全性 → 辅助功能（Accessibility）** 中勾选授权运行终端或 `forgedock-full`。
4. **调用 `ops_docker_*` 提示连接 Docker 失败**
   - 需确保目标机器已启动 Docker Desktop（Windows/macOS）或 `dockerd` 服务（Linux），且当前用户有权限访问 Docker Socket。
5. **安全提醒**
   - 切勿将包含 `/mcp/<token>` 的完整 URL 分享给他人或截图外泄；
   - 如怀疑密钥泄露，立刻停止 `forgedock` 并更换新的 `--token` 重启即可。

---

## 许可证

本项目基于 [Apache-2.0](LICENSE) 许可证开源。内置桌面 GUI 引擎基于 [vercel-labs/agent-desktop](https://github.com/vercel-labs/agent-desktop)（Apache-2.0）。

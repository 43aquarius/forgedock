import React, { createContext, useContext, useEffect, useState } from 'react';

export type Lang = 'zh' | 'en';

const STORAGE_KEY = 'forgedock_console_lang';

const MESSAGES = {
  zh: {
    pageTitle: 'ForgeDock 运行时控制台',
    brandSub: '运行时控制台 v{version}',
    tabTopology: '节点拓扑与运维 ({count})',
    tabStream: '实时调用流 ({count})',
    tabDiff: 'Git Diff 工作台',
    tabApprovals: '审批与策略',
    langSwitchLabel: 'EN',
    langSwitchTitle: 'Switch to English',
    estopBtn: '急停 (Esc×2)',
    estopBtnTitle: '紧急停止：立即终止所有运行中任务、拒绝待审批项并阻断全部写操作（快捷键：连按两次 Esc）',
    resumeHubBtn: '恢复运行',
    resumeHubTitle: '恢复写操作工具执行',
    estopBannerTitle: '全局急停已激活',
    estopBannerBody: '所有变更类（L1/L2）工具调用均已被阻断。',
    estopBannerReason: '原因：{reason}',
    resumeOpsBtn: '恢复运行',
    estopReasonBtn: '控制台急停按钮触发',
    estopReasonShortcut: '连按两次 Esc 快捷键触发',
    tokenIsolated: 'Token 隔离：已开启',
    tokenIsolatedTitle: '角色隔离 Token 已生效：远端节点无法访问 /mcp 或 /api/*',
    tokenSingle: '单 Token 模式',
    tokenSingleTitle: '单 Token 模式：远端节点共享 Hub Token。建议使用 --node-token 或 --auto-split-tokens 隔离。',
    sseLive: '实时连接 (SSE)',
    sseReconnecting: '重连中...',
    activeBgJobs: '运行中的后台任务：',
    killBtn: '终止',
    filterAll: '全部',
    filterTools: '工具',
    filterApprovals: '审批',
    filterJobs: '任务',
    allNodes: '全部节点',
    nodePrefix: '节点：{id}',
    clearBtn: '清空',
    streamEmpty: '等待 MCP 工具调用、任务日志或审批请求...',
    approveOnce: '批准一次',
    approveSession: '本会话放行',
    reject: '拒绝',
    approveOnceFull: '批准一次 (Approve Once)',
    approveSessionFull: '本会话放行 (Allow Session)',
    rejectFull: '拒绝 (Reject)',

    // TopologyView
    meshTitle: 'Mesh 节点拓扑（{count} 台在线）',
    badgeActive: '当前查看：{id}',
    badgeChecked: '已勾选：{count}',
    selectAll: '全选',
    remoteOnly: '仅远端',
    refreshing: '刷新中...',
    refreshFleet: '刷新集群',
    includeBroadcastTitle: '纳入多设备广播目标',
    roleHub: '中枢',
    roleRunner: '节点',
    badgeInspecting: '查看中',
    uptimeLabel: '运行：{val}',
    cpuShort: 'CPU {val}%',
    ramShort: '内存 {val}%',
    telemetryErrShort: '监控异常：{msg}',
    collectingTelemetry: '正在采集监控数据...',
    subTabTelemetry: '监控与进程',
    subTabShell: '远端终端与广播',
    subTabWindows: '桌面窗口',
    subTabDocker: 'Docker 容器',
    subTabActions: '快捷操作',
    inspectingLabel: '正在查看：',
    broadcastTargetsLabel: ' · 广播目标：{list}',
    cpuUsageLabel: 'CPU 使用率（{cores} 核）',
    loadAvgLabel: '负载均值：{val}',
    memoryLabel: '内存',
    hostUptimeLabel: '主机与运行时长（{node}）',
    disksTitle: '磁盘',
    diskFreeSub: '可用 {avail} GB / 共 {total} GB（已用 {pct}%）',
    topProcessesTitle: '{node} 进程占用排行',
    thPid: 'PID',
    thName: '名称',
    thCpu: 'CPU %',
    thMem: '内存 (MB)',
    thAction: '操作',
    confirmKill: '确认终止',
    cancelBtn: '取消',
    loadingTelemetry: '正在加载 {node} 的监控数据...',
    shellPlaceholder: '输入命令（例如 hostname、whoami、git status -sb）...',
    runOnNode: '在 {node} 运行',
    broadcastCount: '广播执行 ({count})',
    statusOk: '成功',
    statusError: '失败',
    winFilterPlaceholder: '按窗口标题、进程名或 PID 筛选...',
    loading: '加载中...',
    refreshWindows: '刷新窗口',
    noMatchingWindows: '{node} 上没有匹配的窗口。',
    thProcess: '进程',
    thWindowTitle: '窗口标题',
    failedListWindows: '获取窗口列表失败',
    dockerTitle: '{node} 上的 Docker 容器',
    refreshDocker: '刷新容器',
    dockerUnavailable: '当前节点不可用 Docker',
    noDockerContainers: '{node} 上未发现 Docker 容器。',
    thImage: '镜像',
    thState: '状态',
    thStatus: '详情',
    thActions: '操作',
    dockerStart: '启动',
    dockerRestart: '重启',
    dockerStop: '停止',
    dockerLogs: '日志',
    logsTitle: '日志：{name}',
    closeBtn: '关闭',
    cardNotifyTitle: '桌面通知 (pc_notify)',
    notifyTitlePlaceholder: '标题',
    notifyMsgPlaceholder: '输入通知内容...',
    sendToNode: '发送到 {node}',
    cardOpenTitle: '打开链接 / 文件 / 应用 (pc_open)',
    openTargetPlaceholder: '网址、本地路径或应用名',
    openOnNode: '在 {node} 打开',
    cardClipTitle: '剪贴板同步 (pc_clipboard)',
    clipPlaceholder: '输入要写入剪贴板的文本...',
    readNode: '读取 {node}',
    writeNode: '写入 {node}',
    syncToCount: '同步到 {count} 台',
    unknownError: '未知错误',

    // DiffViewer
    workingTreeUnstaged: '工作区（未暂存）',
    stagedChanges: '已暂存变更',
    refreshDiff: '刷新 Diff',
    workspaceClean: '节点 {node} 工作区干净 — 暂无{scope}变更。',
    scopeStaged: '已暂存',
    scopeUnstaged: '未暂存',
    diffOldCol: '旧行',
    diffBeforeCol: '变更前 ({node}:{path})',
    diffNewCol: '新行',
    diffAfterCol: '变更后',

    // ApprovalPolicyView
    pendingApprovalsTitle: '待处理 L2 人工审批（{count}）',
    noPendingApprovals: '暂无待处理的高危审批。L2 高危命令及敏感屏拦截会在此暂停等待确认。',
    l2Badge: '需要 L2 审批',
    nodeMeta: '节点：{id}',
    sessionMeta: '会话：{id}',
    activePolicyTitle: '当前零信任策略规则',
    tierL0: 'L0 — 自动放行（只读）',
    tierL1: 'L1 — 放行并实时审计',
    tierL2: 'L2 — 强制人工审批 (HITL)',
    shellRegexLabel: '高危 Shell 正则规则：',

    // Duration
    uptimeDHM: '{d}天 {h}时 {m}分',
    uptimeHM: '{h}时 {m}分',
    // Per-device L2 trust & new UI controls
    approveNodeBtn: '信任此设备 (自动放行 L2)',
    approveNodeShort: '信任设备',
    sensitiveGuardBadge: '敏感屏护栏 · 仅限单次',
    approveAllBtn: '全部批准 L2',
    rejectAllBtn: '全部拒绝',
    trustedDevicesTitle: '设备 L2 自动放行白名单',
    trustedDevicesHint: '开启后，AI 对该设备执行的常规 L2 操作（高危终端命令、删除文件、结束进程、停止容器等）将直接自动放行并持久化保存；支付/密码等敏感屏护栏仍保留单次人工确认。',
    trustOnLabel: 'L2 自动放行',
    trustOffLabel: 'L2 需审批',
    trustToggleTitle: '切换该设备的 L2 自动放行状态',
    offlineTag: '离线',
    kpiOnlineNodes: '在线设备',
    kpiTrustedNodes: 'L2 免批设备',
    kpiPendingL2: '待处理审批',
    kpiClusterLoad: '集群平均负载',
    subTabScreen: '屏幕预览',
    captureScreen: '抓取画面',
    capturingScreen: '截屏中...',
    screenGridLabel: '叠加坐标网格',
    screenVirtualLabel: '后台虚拟屏',
    screenQualityFast: '极速 (480px)',
    screenQualityStd: '清晰 (960px)',
    screenEmptyHint: '点击「抓取画面」实时预览该设备的低带宽压缩画面（按需拉取，不占用常驻内存与带宽）。',
    screenMeta: '耗时 {ms}ms · {size}',
    streamSearchPlaceholder: '按工具名、节点或内容搜索...',
    statCalls: '调用 {count}',
    statSuccess: '成功率 {pct}%',
    statAvgMs: '均耗 {ms}ms',
    shellPresetsLabel: '快捷命令：',

  },
  en: {
    pageTitle: 'ForgeDock Runtime Console',
    brandSub: 'Runtime Console v{version}',
    tabTopology: 'Node Topology & Ops ({count})',
    tabStream: 'Live Stream ({count})',
    tabDiff: 'Git Diff Workbench',
    tabApprovals: 'Approvals & Policy',
    langSwitchLabel: '中文',
    langSwitchTitle: '切换为简体中文',
    estopBtn: 'E-STOP (Esc×2)',
    estopBtnTitle: 'Emergency Stop: kill all running jobs, reject pending L2 approvals, and block all mutations (Shortcut: Esc Esc)',
    resumeHubBtn: 'RESUME HUB',
    resumeHubTitle: 'Resume mutating tool execution',
    estopBannerTitle: 'EMERGENCY STOP ACTIVE',
    estopBannerBody: 'All mutating (L1/L2) tool calls are blocked.',
    estopBannerReason: 'Reason: {reason}',
    resumeOpsBtn: 'Resume Operations',
    estopReasonBtn: 'Console emergency stop button',
    estopReasonShortcut: 'Double-Esc shortcut triggered',
    tokenIsolated: 'Token Isolation: ON',
    tokenIsolatedTitle: 'Role-scoped tokens active: remote nodes cannot access /mcp or /api/*',
    tokenSingle: 'Single-Token',
    tokenSingleTitle: 'Single-token mode: remote nodes share the Hub token. Use --node-token or --auto-split-tokens to isolate.',
    sseLive: 'Live (SSE)',
    sseReconnecting: 'Reconnecting...',
    activeBgJobs: 'Active Background Jobs:',
    killBtn: 'Kill',
    filterAll: 'ALL',
    filterTools: 'TOOLS',
    filterApprovals: 'APPROVALS',
    filterJobs: 'JOBS',
    allNodes: 'All Nodes',
    nodePrefix: 'Node: {id}',
    clearBtn: 'Clear',
    streamEmpty: 'Waiting for MCP tool calls, job logs, or approval requests...',
    approveOnce: 'Approve Once',
    approveSession: 'Allow Session',
    reject: 'Reject',
    approveOnceFull: 'Approve Once',
    approveSessionFull: 'Allow Session',
    rejectFull: 'Reject',

    // TopologyView
    meshTitle: 'Mesh Node Topology ({count} online)',
    badgeActive: 'Active: {id}',
    badgeChecked: 'Checked: {count}',
    selectAll: 'Select All',
    remoteOnly: 'Remote Only',
    refreshing: 'Refreshing...',
    refreshFleet: 'Refresh Fleet',
    includeBroadcastTitle: 'Include in multi-device broadcast',
    roleHub: 'HUB',
    roleRunner: 'RUNNER',
    badgeInspecting: 'INSPECTING',
    uptimeLabel: 'Uptime: {val}',
    cpuShort: 'CPU {val}%',
    ramShort: 'RAM {val}%',
    telemetryErrShort: 'Telemetry error: {msg}',
    collectingTelemetry: 'Collecting telemetry...',
    subTabTelemetry: 'Telemetry & Processes',
    subTabShell: 'Remote Shell & Broadcast',
    subTabWindows: 'Desktop Windows',
    subTabDocker: 'Docker Containers',
    subTabActions: 'Quick Actions',
    inspectingLabel: 'Inspecting: ',
    broadcastTargetsLabel: ' · Broadcast targets: {list}',
    cpuUsageLabel: 'CPU Usage ({cores} cores)',
    loadAvgLabel: 'Load avg: {val}',
    memoryLabel: 'Memory',
    hostUptimeLabel: 'Host & Uptime ({node})',
    disksTitle: 'Disks',
    diskFreeSub: 'Free {avail} GB / {total} GB ({pct}%)',
    topProcessesTitle: 'Top Processes on {node}',
    thPid: 'PID',
    thName: 'Name',
    thCpu: 'CPU %',
    thMem: 'Memory (MB)',
    thAction: 'Action',
    confirmKill: 'Confirm Kill',
    cancelBtn: 'Cancel',
    loadingTelemetry: 'Loading telemetry for {node}...',
    shellPlaceholder: 'Enter command (e.g. hostname, whoami, git status -sb)...',
    runOnNode: 'Run on {node}',
    broadcastCount: 'Broadcast ({count})',
    statusOk: 'OK',
    statusError: 'ERROR',
    winFilterPlaceholder: 'Filter by title, process, or PID...',
    loading: 'Loading...',
    refreshWindows: 'Refresh Windows',
    noMatchingWindows: 'No matching windows on {node}.',
    thProcess: 'Process',
    thWindowTitle: 'Window Title',
    failedListWindows: 'Failed to list windows',
    dockerTitle: 'Docker Containers on {node}',
    refreshDocker: 'Refresh Docker',
    dockerUnavailable: 'Docker unavailable on this node',
    noDockerContainers: 'No Docker containers found on {node}.',
    thImage: 'Image',
    thState: 'State',
    thStatus: 'Status',
    thActions: 'Actions',
    dockerStart: 'Start',
    dockerRestart: 'Restart',
    dockerStop: 'Stop',
    dockerLogs: 'Logs',
    logsTitle: 'Logs: {name}',
    closeBtn: 'Close',
    cardNotifyTitle: 'Desktop Notification (pc_notify)',
    notifyTitlePlaceholder: 'Title',
    notifyMsgPlaceholder: 'Message...',
    sendToNode: 'Send to {node}',
    cardOpenTitle: 'Open URL / File / App (pc_open)',
    openTargetPlaceholder: 'URL, local path, or app name',
    openOnNode: 'Open on {node}',
    cardClipTitle: 'Clipboard Sync (pc_clipboard)',
    clipPlaceholder: 'Text to write to clipboard...',
    readNode: 'Read {node}',
    writeNode: 'Write {node}',
    syncToCount: 'Sync to {count}',
    unknownError: 'Unknown error',

    // DiffViewer
    workingTreeUnstaged: 'Working Tree (Unstaged)',
    stagedChanges: 'Staged Changes',
    refreshDiff: 'Refresh Diff',
    workspaceClean: 'Workspace on {node} is clean — no {scope} diffs.',
    scopeStaged: 'staged',
    scopeUnstaged: 'unstaged',
    diffOldCol: 'Old',
    diffBeforeCol: 'Before ({node}:{path})',
    diffNewCol: 'New',
    diffAfterCol: 'After',

    // ApprovalPolicyView
    pendingApprovalsTitle: 'Pending L2 Human Approvals ({count})',
    noPendingApprovals: 'No pending L2 approvals. High-risk commands and sensitive screen guards pause here.',
    l2Badge: 'L2 APPROVAL REQUIRED',
    nodeMeta: 'node: {id}',
    sessionMeta: 'session: {id}',
    activePolicyTitle: 'Active Zero-Trust Policy Rules',
    tierL0: 'L0 — Auto Allow (Read-Only)',
    tierL1: 'L1 — Allow + Real-Time Audit',
    tierL2: 'L2 — Mandatory HITL Approval',
    shellRegexLabel: 'High-risk shell regex patterns:',

    // Duration
    uptimeDHM: '{d}d {h}h {m}m',
    uptimeHM: '{h}h {m}m',
    // Per-device L2 trust & new UI controls
    approveNodeBtn: 'Trust Device (Auto-Allow L2)',
    approveNodeShort: 'Trust Device',
    sensitiveGuardBadge: 'SENSITIVE GUARD · ONCE ONLY',
    approveAllBtn: 'Approve All L2',
    rejectAllBtn: 'Reject All',
    trustedDevicesTitle: 'Per-Device L2 Auto-Approve Trust',
    trustedDevicesHint: 'Trusted devices automatically allow routine L2 operations (risky shell commands, file deletion, process kill, container stop) and persist across Hub restarts. Payment/password SensitiveScreenGuard prompts still require one-time approval.',
    trustOnLabel: 'L2 Auto-Allow',
    trustOffLabel: 'L2 Manual',
    trustToggleTitle: 'Toggle L2 auto-approve for this device',
    offlineTag: 'offline',
    kpiOnlineNodes: 'Online Nodes',
    kpiTrustedNodes: 'L2 Trusted',
    kpiPendingL2: 'Pending L2',
    kpiClusterLoad: 'Cluster Avg Load',
    subTabScreen: 'Screen Preview',
    captureScreen: 'Capture Frame',
    capturingScreen: 'Capturing...',
    screenGridLabel: '0..1000 Grid',
    screenVirtualLabel: 'Virtual Display',
    screenQualityFast: 'Fast (480px)',
    screenQualityStd: 'Sharp (960px)',
    screenEmptyHint: 'Click "Capture Frame" to fetch an on-demand compressed JPEG preview of this node (zero idle bandwidth or RAM).',
    screenMeta: '{ms}ms · {size}',
    streamSearchPlaceholder: 'Search tool, node, or summary...',
    statCalls: '{count} calls',
    statSuccess: '{pct}% ok',
    statAvgMs: 'avg {ms}ms',
    shellPresetsLabel: 'Presets:',

  },
} as const;

export type MessageKey = keyof typeof MESSAGES.zh;

interface I18nContextValue {
  lang: Lang;
  setLang: (lang: Lang) => void;
  toggleLang: () => void;
  t: (key: MessageKey, vars?: Record<string, string | number>) => string;
}

function detectInitialLang(): Lang {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === 'zh' || saved === 'en') return saved;
  } catch {
    // ignore storage access errors
  }
  if (typeof navigator !== 'undefined' && navigator.language) {
    return navigator.language.toLowerCase().startsWith('zh') ? 'zh' : 'en';
  }
  return 'zh';
}

const I18nContext = createContext<I18nContextValue | null>(null);

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [lang, setLangState] = useState<Lang>(detectInitialLang);

  const setLang = (next: Lang) => {
    setLangState(next);
    try {
      localStorage.setItem(STORAGE_KEY, next);
    } catch {
      // ignore
    }
  };

  const toggleLang = () => setLang(lang === 'zh' ? 'en' : 'zh');

  useEffect(() => {
    document.documentElement.lang = lang === 'zh' ? 'zh-CN' : 'en';
    document.title = MESSAGES[lang].pageTitle;
  }, [lang]);

  const t = (key: MessageKey, vars?: Record<string, string | number>): string => {
    let text: string = MESSAGES[lang][key] ?? MESSAGES.en[key] ?? key;
    if (vars) {
      for (const [k, v] of Object.entries(vars)) {
        text = text.replace(new RegExp(`\\{${k}\\}`, 'g'), String(v));
      }
    }
    return text;
  };

  return (
    <I18nContext.Provider value={{ lang, setLang, toggleLang, t }}>
      {children}
    </I18nContext.Provider>
  );
};

export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext);
  if (!ctx) throw new Error('useI18n must be used within I18nProvider');
  return ctx;
}

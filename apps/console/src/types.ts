export type ApprovalDecision = 'approved_once' | 'approved_session' | 'approved_node' | 'rejected';

export interface ConsoleEvent {
  type: 'tool_started' | 'tool_finished' | 'approval_requested' | 'job_log' | 'emergency_stop' | string;
  active?: boolean;
  reason?: string;
  killed_jobs?: number;
  rejected_approvals?: number;
  ts?: string;
  event_id?: string;
  session_id?: string;
  node_id?: string;
  tool?: string;
  risk?: string;
  ok?: boolean;
  duration_ms?: number;
  summary?: string;
  approval_id?: string;
  args_summary?: string;
  job_id?: string;
  seq?: number;
  stream?: string;
  text?: string;
}

export interface NodeInfo {
  id: string;
  os: string;
  arch: string;
  status: string;
}

export interface SysInfo {
  hostname: string;
  os_name: string;
  os_version: string;
  arch: string;
  uptime_sec: number;
  cpu: {
    cores: number;
    global_usage_pct: number;
    load_avg: [number, number, number];
  };
  memory: {
    total_mb: number;
    used_mb: number;
    available_mb: number;
    usage_pct: number;
    swap_total_mb: number;
    swap_used_mb: number;
  };
  disks: Array<{
    name: string;
    mount_point: string;
    fs: string;
    total_gb: number;
    available_gb: number;
    usage_pct: number;
  }>;
  top_processes: Array<{
    pid: number;
    name: string;
    cpu_pct: number;
    mem_mb: number;
  }>;
  error?: string;
}

export interface NodeInvokeResult {
  node: string;
  ok: boolean;
  result?: unknown;
  error?: string;
  duration_ms: number;
}

export interface WindowEntry {
  pid?: number;
  process?: string;
  title?: string;
}

export interface DockerContainer {
  id?: string;
  name?: string;
  image?: string;
  state?: string;
  status?: string;
}

export interface PendingApproval {
  approval_id: string;
  session_id: string;
  node_id: string;
  tool: string;
  args_summary: string;
  is_sensitive_guard?: boolean;
}

export interface PolicySummary {
  l0_auto_allow: string[];
  l1_audited: string[];
  l2_hitl_approval: {
    tools: string[];
    shell_regex_patterns: string[];
  };
}

export interface JobInfo {
  job_id: string;
  command: string;
  status: string;
  exit_code: number | null;
  log_lines: number;
}

import React, { useEffect, useState } from 'react';
import { ApprovalPolicyView } from './components/ApprovalPolicyView';
import { DiffViewer } from './components/DiffViewer';
import { TopologyView } from './components/TopologyView';
import type { ConsoleEvent, JobInfo, NodeInfo, PendingApproval } from './types';

type Tab = 'stream' | 'topology' | 'diff' | 'approvals';

export const App: React.FC = () => {
  const [tab, setTab] = useState<Tab>('topology');
  const [connected, setConnected] = useState(false);
  const [events, setEvents] = useState<ConsoleEvent[]>([]);
  const [filter, setFilter] = useState<string>('all');
  const [nodeFilter, setNodeFilter] = useState<string>('all');
  const [nodes, setNodes] = useState<NodeInfo[]>([]);
  const [pending, setPending] = useState<PendingApproval[]>([]);
  const [jobs, setJobs] = useState<JobInfo[]>([]);
  const [tokenIsolation, setTokenIsolation] = useState<boolean | null>(null);
  const [nodeIsolated, setNodeIsolated] = useState<boolean | null>(null);
  const [emergencyStopped, setEmergencyStopped] = useState<boolean>(false);
  const [emergencyReason, setEmergencyReason] = useState<string>('');

  const refreshNodes = async () => {
    try {
      const res = await fetch('/api/nodes').then((r) => r.json());
      if (Array.isArray(res)) setNodes(res);
    } catch {
      // ignore
    }
  };

  const refreshPending = async () => {
    try {
      const res = await fetch('/api/approvals').then((r) => r.json());
      if (Array.isArray(res.pending)) setPending(res.pending);
    } catch {
      // ignore
    }
  };

  const refreshJobs = async () => {
    try {
      const res = await fetch('/api/jobs').then((r) => r.json());
      if (Array.isArray(res)) setJobs(res);
    } catch {
      // ignore
    }
  };

  const refreshHealth = async () => {
    try {
      const res = await fetch('/health').then((r) => r.json());
      if (typeof res?.token_isolation === 'boolean') setTokenIsolation(res.token_isolation);
      if (typeof res?.node_isolated === 'boolean') setNodeIsolated(res.node_isolated);
      if (typeof res?.emergency_stopped === 'boolean') setEmergencyStopped(res.emergency_stopped);
      if (typeof res?.emergency_stop_reason === 'string') setEmergencyReason(res.emergency_stop_reason);
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    refreshHealth();
    refreshNodes();
    refreshPending();
    refreshJobs();

    const es = new EventSource('/api/events');
    es.onopen = () => setConnected(true);
    es.onerror = () => setConnected(false);
    es.addEventListener('console', (e: MessageEvent) => {
      try {
        const d: ConsoleEvent = JSON.parse(e.data);
        d.ts = new Date().toLocaleTimeString();
        setEvents((prev) => [d, ...prev].slice(0, 300));
        if (d.type === 'approval_requested') {
          refreshPending();
        }
        if (d.type === 'job_log' || d.type === 'tool_finished') {
          refreshJobs();
        }
        if (d.type === 'emergency_stop') {
          setEmergencyStopped(Boolean(d.active));
          setEmergencyReason(d.reason || '');
          refreshJobs();
          refreshPending();
        }
      } catch {
        // ignore malformed event
      }
    });

    return () => es.close();
  }, []);

  const handleDecide = async (
    id: string,
    decision: 'approved_once' | 'approved_session' | 'rejected'
  ) => {
    await fetch(`/api/approvals/${id}/decide`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ decision }),
    });
    await refreshPending();
  };

  const handleKillJob = async (jobId: string) => {
    await fetch(`/api/jobs/${jobId}/kill`, { method: 'POST' });
    await refreshJobs();
  };

  const handleEmergencyStop = async (reason = 'Console emergency stop') => {
    const res = await fetch('/api/emergency-stop', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ reason }),
    }).then((r) => r.json());
    if (res?.active) {
      setEmergencyStopped(true);
      setEmergencyReason(res.reason || reason);
      refreshJobs();
      refreshPending();
    }
  };

  const handleResumeHub = async () => {
    await fetch('/api/emergency-stop/reset', { method: 'POST' });
    setEmergencyStopped(false);
    setEmergencyReason('');
  };

  useEffect(() => {
    let lastEsc = 0;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape') return;
      const now = Date.now();
      if (now - lastEsc < 600) {
        lastEsc = 0;
        if (!emergencyStopped) {
          void handleEmergencyStop('Double-Esc shortcut triggered');
        }
      } else {
        lastEsc = now;
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [emergencyStopped]);

  const filteredEvents = events.filter((ev) => {
    if (nodeFilter !== 'all' && ev.node_id && ev.node_id !== nodeFilter) {
      return false;
    }
    if (filter === 'all') return true;
    if (filter === 'tools') return ev.type === 'tool_started' || ev.type === 'tool_finished';
    if (filter === 'approvals') return ev.type === 'approval_requested';
    if (filter === 'jobs') return ev.type === 'job_log';
    return true;
  });

  const runningJobs = jobs.filter((j) => j.status === 'running');

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <span className="brand-dot" />
          <strong>ForgeDock</strong>
          <span className="brand-sub">Runtime Console v0.1.17</span>
        </div>

        <nav className="nav-tabs">
          <button
            className={`nav-tab ${tab === 'topology' ? 'active' : ''}`}
            onClick={() => setTab('topology')}
          >
            Node Topology & Ops ({nodes.length || 1})
          </button>
          <button
            className={`nav-tab ${tab === 'stream' ? 'active' : ''}`}
            onClick={() => setTab('stream')}
          >
            Live Stream ({events.length})
          </button>
          <button
            className={`nav-tab ${tab === 'diff' ? 'active' : ''}`}
            onClick={() => setTab('diff')}
          >
            Git Diff Workbench
          </button>
          <button
            className={`nav-tab ${tab === 'approvals' ? 'active' : ''}`}
            onClick={() => setTab('approvals')}
          >
            Approvals & Policy
            {pending.length > 0 && <span className="pill-alert">{pending.length}</span>}
          </button>
        </nav>

        <div className="conn-status">
          {emergencyStopped ? (
            <button
              className="estop-btn resumed"
              onClick={handleResumeHub}
              title="Resume mutating tool execution"
            >
              RESUME HUB
            </button>
          ) : (
            <button
              className="estop-btn"
              onClick={() => handleEmergencyStop('Console emergency stop button')}
              title="Emergency Stop: kill all running jobs, reject pending L2 approvals, and block all mutations (Shortcut: Esc Esc)"
            >
              E-STOP (Esc×2)
            </button>
          )}
          {tokenIsolation !== null && (
            <span
              className={`auth-badge ${nodeIsolated ? 'isolated' : 'legacy'}`}
              title={
                nodeIsolated
                  ? 'Role-scoped tokens active: remote nodes cannot access /mcp or /api/*'
                  : 'Single-token mode: remote nodes share the Hub token. Use --node-token or --auto-split-tokens to isolate.'
              }
            >
              {nodeIsolated ? 'Token Isolation: ON' : 'Single-Token'}
            </span>
          )}
          <span className={`status-dot ${connected ? 'online' : 'offline'}`} />
          <span>{connected ? 'Live (SSE)' : 'Reconnecting...'}</span>
        </div>
      </header>

      {emergencyStopped && (
        <div className="estop-banner">
          <span>
            <strong>EMERGENCY STOP ACTIVE</strong> — All mutating (L1/L2) tool calls are blocked.
            {emergencyReason ? ` Reason: ${emergencyReason}` : ''}
          </span>
          <button className="btn-xs estop-resume-btn" onClick={handleResumeHub}>
            Resume Operations
          </button>
        </div>
      )}

      {runningJobs.length > 0 && (
        <div className="jobs-banner">
          <span>Active Background Jobs:</span>
          {runningJobs.map((j) => (
            <span key={j.job_id} className="job-chip">
              <code>{j.job_id}</code> {j.command.slice(0, 40)}
              <button className="btn-xs btn-danger" onClick={() => handleKillJob(j.job_id)}>
                Kill
              </button>
            </span>
          ))}
        </div>
      )}

      <main className="main-content">
        {tab === 'stream' && (
          <div className="panel">
            <div className="panel-toolbar">
              <div className="toolbar-left">
                {(['all', 'tools', 'approvals', 'jobs'] as const).map((f) => (
                  <button
                    key={f}
                    className={`btn ${filter === f ? 'btn-primary' : ''}`}
                    onClick={() => setFilter(f)}
                  >
                    {f.toUpperCase()}
                  </button>
                ))}
                <select
                  className="select-input"
                  value={nodeFilter}
                  onChange={(e) => setNodeFilter(e.target.value)}
                >
                  <option value="all">All Nodes</option>
                  {nodes.map((n) => (
                    <option key={n.id} value={n.id}>
                      Node: {n.id}
                    </option>
                  ))}
                </select>
              </div>
              <button className="btn" onClick={() => setEvents([])}>
                Clear
              </button>
            </div>

            {filteredEvents.length === 0 ? (
              <div className="empty-box">
                Waiting for MCP tool calls, job logs, or approval requests...
              </div>
            ) : (
              <div className="event-feed">
                {filteredEvents.map((ev, idx) => (
                  <div key={idx} className={`event-row event-${ev.type}`}>
                    <div className="event-meta">
                      <span className="event-time">[{ev.ts}]</span>
                      <span className="event-type">{ev.type.toUpperCase()}</span>
                      {ev.node_id && <span className="badge">{ev.node_id}</span>}
                      {ev.risk && <span className="badge">{ev.risk}</span>}
                      {ev.tool && <strong>{ev.tool}</strong>}
                      {ev.duration_ms !== undefined && (
                        <span className="muted">{ev.duration_ms}ms</span>
                      )}
                    </div>
                    {ev.summary && <div className="event-body">{ev.summary}</div>}
                    {ev.text && (
                      <div className="event-body">
                        [{ev.stream}] {ev.text}
                      </div>
                    )}
                    {ev.type === 'approval_requested' && ev.approval_id && (
                      <div className="approval-inline">
                        <div className="event-body">{ev.args_summary}</div>
                        <div className="approval-actions">
                          <button
                            className="btn btn-success"
                            onClick={() => handleDecide(ev.approval_id!, 'approved_once')}
                          >
                            批准一次
                          </button>
                          <button
                            className="btn btn-primary"
                            onClick={() => handleDecide(ev.approval_id!, 'approved_session')}
                          >
                            本会话放行
                          </button>
                          <button
                            className="btn btn-danger"
                            onClick={() => handleDecide(ev.approval_id!, 'rejected')}
                          >
                            拒绝
                          </button>
                        </div>
                      </div>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {tab === 'topology' && <TopologyView onNodesChange={setNodes} />}
        {tab === 'diff' && <DiffViewer nodes={nodes} />}
        {tab === 'approvals' && (
          <ApprovalPolicyView pendingApprovals={pending} onDecide={handleDecide} />
        )}
      </main>
    </div>
  );
};

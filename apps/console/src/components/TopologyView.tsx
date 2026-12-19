import React, { useEffect, useState } from 'react';
import type {
  DockerContainer,
  NodeInfo,
  NodeInvokeResult,
  SysInfo,
  WindowEntry,
} from '../types';

type SubTab = 'telemetry' | 'shell' | 'windows' | 'docker' | 'actions';

interface TopologyViewProps {
  onNodesChange?: (nodes: NodeInfo[]) => void;
}

function formatUptime(sec: number): string {
  const d = Math.floor(sec / 86400);
  const h = Math.floor((sec % 86400) / 3600);
  const m = Math.floor((sec % 3600) / 60);
  return d > 0 ? `${d}d ${h}h ${m}m` : `${h}h ${m}m`;
}

function formatInvokeOutput(res: NodeInvokeResult): string {
  if (!res.ok) return res.error || 'Unknown error';
  const r = res.result;
  if (typeof r === 'string') return r;
  if (r && typeof r === 'object') {
    const obj = r as Record<string, unknown>;
    if (typeof obj.output === 'string') {
      const code =
        obj.exit_code !== undefined ? `exit_code=${obj.exit_code} status=${obj.status}\n` : '';
      return `${code}${obj.output}`;
    }
    return JSON.stringify(r, null, 2);
  }
  return String(r ?? '');
}

export const TopologyView: React.FC<TopologyViewProps> = ({ onNodesChange }) => {
  const [nodes, setNodes] = useState<NodeInfo[]>([]);
  const [fleetSysInfo, setFleetSysInfo] = useState<Record<string, SysInfo>>({});
  const [activeNode, setActiveNode] = useState<string>('local');
  const [checkedNodes, setCheckedNodes] = useState<string[]>(['local']);
  const [subTab, setSubTab] = useState<SubTab>('telemetry');
  const [loading, setLoading] = useState(false);

  const [shellCmd, setShellCmd] = useState('');
  const [shellRunning, setShellRunning] = useState(false);
  const [shellResults, setShellResults] = useState<NodeInvokeResult[]>([]);

  const [windows, setWindows] = useState<WindowEntry[]>([]);
  const [winFilter, setWinFilter] = useState('');
  const [winLoading, setWinLoading] = useState(false);
  const [winError, setWinError] = useState<string | null>(null);

  const [containers, setContainers] = useState<DockerContainer[]>([]);
  const [dockerLoading, setDockerLoading] = useState(false);
  const [dockerError, setDockerError] = useState<string | null>(null);
  const [dockerLogs, setDockerLogs] = useState<{ name: string; text: string } | null>(null);

  const [notifyTitle, setNotifyTitle] = useState('ForgeDock');
  const [notifyMsg, setNotifyMsg] = useState('');
  const [openTarget, setOpenTarget] = useState('');
  const [clipText, setClipText] = useState('');
  const [actionRunning, setActionRunning] = useState(false);
  const [actionResults, setActionResults] = useState<NodeInvokeResult[]>([]);

  const [confirmKillPid, setConfirmKillPid] = useState<number | null>(null);

  const loadFleet = async () => {
    setLoading(true);
    try {
      const [nRes, fRes] = await Promise.all([
        fetch('/api/nodes').then((r) => r.json()),
        fetch('/api/fleet/sysinfo?top_processes=8').then((r) => r.json()),
      ]);
      if (Array.isArray(nRes)) {
        setNodes(nRes);
        onNodesChange?.(nRes);
        const ids = nRes.map((n: NodeInfo) => n.id);
        setActiveNode((prev) => (ids.includes(prev) ? prev : ids[0] || 'local'));
        setCheckedNodes((prev) => {
          const valid = prev.filter((id) => ids.includes(id));
          return valid.length > 0 ? valid : ids.slice(0, 1);
        });
      }
      if (fRes && typeof fRes === 'object') {
        setFleetSysInfo(fRes as Record<string, SysInfo>);
      }
    } catch {
      // ignore transient network errors
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadFleet();
    const timer = setInterval(loadFleet, 12000);
    return () => clearInterval(timer);
  }, []);

  const invokeNode = async (
    nodeId: string,
    tool: string,
    args: Record<string, unknown> = {}
  ): Promise<NodeInvokeResult> => {
    const res = await fetch(`/api/nodes/${encodeURIComponent(nodeId)}/invoke`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ tool, args }),
    });
    return res.json();
  };

  const broadcastInvoke = async (
    targetNodes: string[],
    tool: string,
    args: Record<string, unknown> = {}
  ): Promise<NodeInvokeResult[]> => {
    const res = await fetch('/api/nodes/broadcast', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ nodes: targetNodes, tool, args }),
    });
    const data = await res.json();
    return Array.isArray(data.results) ? data.results : [];
  };

  const loadWindows = async (nodeId: string) => {
    setWinLoading(true);
    setWinError(null);
    try {
      const res = await invokeNode(nodeId, 'pc_window_list', {});
      if (!res.ok) {
        setWinError(res.error || 'Failed to list windows');
        setWindows([]);
      } else if (Array.isArray(res.result)) {
        setWindows(res.result as WindowEntry[]);
      } else if (
        res.result &&
        typeof res.result === 'object' &&
        Array.isArray((res.result as { windows?: unknown }).windows)
      ) {
        setWindows((res.result as { windows: WindowEntry[] }).windows);
      } else {
        setWindows([]);
      }
    } catch (e) {
      setWinError(String(e));
    } finally {
      setWinLoading(false);
    }
  };

  const loadDocker = async (nodeId: string) => {
    setDockerLoading(true);
    setDockerError(null);
    setDockerLogs(null);
    try {
      const res = await invokeNode(nodeId, 'ops_docker_ps', { all: true });
      if (!res.ok) {
        setDockerError(res.error || 'Docker unavailable on this node');
        setContainers([]);
      } else if (Array.isArray(res.result)) {
        setContainers(res.result as DockerContainer[]);
      } else {
        setContainers([]);
      }
    } catch (e) {
      setDockerError(String(e));
    } finally {
      setDockerLoading(false);
    }
  };

  useEffect(() => {
    setConfirmKillPid(null);
    if (subTab === 'windows') loadWindows(activeNode);
    if (subTab === 'docker') loadDocker(activeNode);
  }, [activeNode, subTab]);

  const toggleChecked = (id: string, e: React.MouseEvent) => {
    e.stopPropagation();
    setCheckedNodes((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
    );
  };

  const handleRunShell = async (broadcast: boolean) => {
    const cmd = shellCmd.trim();
    if (!cmd) return;
    const targets = broadcast
      ? checkedNodes.length > 0
        ? checkedNodes
        : [activeNode]
      : [activeNode];
    setShellRunning(true);
    try {
      const results =
        targets.length === 1
          ? [await invokeNode(targets[0], 'shell_exec', { command: cmd, timeout_sec: 15 })]
          : await broadcastInvoke(targets, 'shell_exec', { command: cmd, timeout_sec: 15 });
      setShellResults(results);
    } finally {
      setShellRunning(false);
    }
  };

  const handleKillProcess = async (pid: number) => {
    await invokeNode(activeNode, 'pc_process_kill', { pid });
    setConfirmKillPid(null);
    loadFleet();
  };

  const handleDockerAction = async (container: string, action: string) => {
    setDockerLoading(true);
    await invokeNode(activeNode, 'ops_docker_action', { container, action });
    await loadDocker(activeNode);
  };

  const handleDockerLogs = async (container: string) => {
    const res = await invokeNode(activeNode, 'ops_docker_logs', { container, tail: 80 });
    setDockerLogs({ name: container, text: formatInvokeOutput(res) });
  };

  const runQuickAction = async (
    broadcast: boolean,
    tool: string,
    args: Record<string, unknown>
  ) => {
    const targets = broadcast
      ? checkedNodes.length > 0
        ? checkedNodes
        : [activeNode]
      : [activeNode];
    setActionRunning(true);
    try {
      const results =
        targets.length === 1
          ? [await invokeNode(targets[0], tool, args)]
          : await broadcastInvoke(targets, tool, args);
      setActionResults(results);
    } finally {
      setActionRunning(false);
    }
  };

  const activeSys = fleetSysInfo[activeNode];
  const filteredWindows = windows.filter((w) => {
    if (!winFilter.trim()) return true;
    const q = winFilter.toLowerCase();
    return (
      (w.title || '').toLowerCase().includes(q) ||
      (w.process || '').toLowerCase().includes(q) ||
      String(w.pid || '').includes(q)
    );
  });

  return (
    <div className="panel">
      <div className="panel-toolbar">
        <div className="toolbar-left">
          <h3>Mesh Node Topology ({nodes.length} online)</h3>
          <span className="badge">Active: {activeNode}</span>
          <span className="badge">Checked: {checkedNodes.length}</span>
        </div>
        <div className="toolbar-left">
          <button
            className="btn"
            onClick={() => setCheckedNodes(nodes.map((n) => n.id))}
            disabled={nodes.length === 0}
          >
            Select All
          </button>
          <button
            className="btn"
            onClick={() =>
              setCheckedNodes(nodes.filter((n) => n.id !== 'local').map((n) => n.id))
            }
            disabled={nodes.length <= 1}
          >
            Remote Only
          </button>
          <button className="btn" onClick={() => setCheckedNodes([])}>
            Clear
          </button>
          <button className="btn btn-primary" onClick={loadFleet} disabled={loading}>
            {loading ? 'Refreshing...' : 'Refresh Fleet'}
          </button>
        </div>
      </div>

      <div className="node-grid">
        {nodes.map((n) => {
          const info = fleetSysInfo[n.id];
          const isActive = activeNode === n.id;
          const isChecked = checkedNodes.includes(n.id);
          return (
            <div
              key={n.id}
              onClick={() => setActiveNode(n.id)}
              className={`node-card node-clickable ${n.id === 'local' ? 'node-hub' : ''} ${
                isActive ? 'node-selected' : ''
              }`}
            >
              <div className="node-card-header">
                <input
                  type="checkbox"
                  checked={isChecked}
                  onChange={() => {}}
                  onClick={(e) => toggleChecked(n.id, e)}
                  title="Include in multi-device broadcast"
                />
                <span className="status-dot online" />
                <strong>{n.id}</strong>
                <span className="badge">{n.id === 'local' ? 'HUB' : 'RUNNER'}</span>
                {isActive && <span className="badge badge-active">INSPECTING</span>}
              </div>

              <div className="node-meta">
                <span>
                  {n.os}/{n.arch}
                  {info?.hostname ? ` · ${info.hostname}` : ''}
                </span>
                {info?.uptime_sec !== undefined && (
                  <span>Uptime: {formatUptime(info.uptime_sec)}</span>
                )}
              </div>

              {info?.cpu && info?.memory ? (
                <div className="mini-metrics">
                  <div className="mini-metric-row">
                    <span>CPU {info.cpu.global_usage_pct.toFixed(0)}%</span>
                    <div className="progress-bar mini-bar">
                      <div
                        className="progress-fill"
                        style={{ width: `${Math.min(100, info.cpu.global_usage_pct)}%` }}
                      />
                    </div>
                  </div>
                  <div className="mini-metric-row">
                    <span>RAM {info.memory.usage_pct.toFixed(0)}%</span>
                    <div className="progress-bar mini-bar">
                      <div
                        className="progress-fill"
                        style={{ width: `${Math.min(100, info.memory.usage_pct)}%` }}
                      />
                    </div>
                  </div>
                </div>
              ) : info?.error ? (
                <div className="muted" style={{ marginTop: 6 }}>
                  Telemetry error: {info.error.slice(0, 60)}
                </div>
              ) : (
                <div className="muted" style={{ marginTop: 6 }}>
                  Collecting telemetry...
                </div>
              )}
            </div>
          );
        })}
      </div>

      <div className="control-deck">
        <div className="panel-toolbar">
          <div className="toolbar-left">
            {(
              [
                ['telemetry', 'Telemetry & Processes'],
                ['shell', 'Remote Shell & Broadcast'],
                ['windows', 'Desktop Windows'],
                ['docker', 'Docker Containers'],
                ['actions', 'Quick Actions'],
              ] as Array<[SubTab, string]>
            ).map(([key, label]) => (
              <button
                key={key}
                className={`btn ${subTab === key ? 'btn-primary' : ''}`}
                onClick={() => setSubTab(key)}
              >
                {label}
              </button>
            ))}
          </div>
          <span className="muted">
            Inspecting: <strong>{activeNode}</strong>
            {checkedNodes.length > 1 ? ` · Broadcast targets: ${checkedNodes.join(', ')}` : ''}
          </span>
        </div>

        {subTab === 'telemetry' && (
          <div className="telemetry-section">
            {activeSys?.error && <div className="alert-error">{activeSys.error}</div>}
            {activeSys?.cpu && activeSys?.memory ? (
              <>
                <div className="metric-grid">
                  <div className="metric-card">
                    <div className="metric-label">CPU Usage ({activeSys.cpu.cores} cores)</div>
                    <div className="metric-value">
                      {activeSys.cpu.global_usage_pct.toFixed(1)}%
                    </div>
                    <div className="progress-bar">
                      <div
                        className="progress-fill"
                        style={{ width: `${Math.min(100, activeSys.cpu.global_usage_pct)}%` }}
                      />
                    </div>
                    <div className="metric-sub">
                      Load avg: {activeSys.cpu.load_avg.join(' / ')}
                    </div>
                  </div>

                  <div className="metric-card">
                    <div className="metric-label">Memory</div>
                    <div className="metric-value">{activeSys.memory.usage_pct.toFixed(1)}%</div>
                    <div className="progress-bar">
                      <div
                        className="progress-fill"
                        style={{ width: `${Math.min(100, activeSys.memory.usage_pct)}%` }}
                      />
                    </div>
                    <div className="metric-sub">
                      {activeSys.memory.used_mb} MB / {activeSys.memory.total_mb} MB
                    </div>
                  </div>

                  <div className="metric-card">
                    <div className="metric-label">Host & Uptime ({activeNode})</div>
                    <div className="metric-value">{formatUptime(activeSys.uptime_sec)}</div>
                    <div className="metric-sub">
                      {activeSys.hostname} · {activeSys.os_name} {activeSys.os_version} (
                      {activeSys.arch})
                    </div>
                  </div>
                </div>

                {activeSys.disks && activeSys.disks.length > 0 && (
                  <div>
                    <h4>Disks</h4>
                    <div className="metric-grid">
                      {activeSys.disks.slice(0, 6).map((d, i) => (
                        <div key={i} className="metric-card">
                          <div className="metric-label">
                            {d.mount_point} ({d.fs})
                          </div>
                          <div className="metric-sub">
                            Free {d.available_gb.toFixed(1)} GB / {d.total_gb.toFixed(1)} GB (
                            {d.usage_pct.toFixed(0)}%)
                          </div>
                          <div className="progress-bar" style={{ marginTop: 6 }}>
                            <div
                              className="progress-fill"
                              style={{ width: `${Math.min(100, d.usage_pct)}%` }}
                            />
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}

                {activeSys.top_processes && activeSys.top_processes.length > 0 && (
                  <div className="proc-table-wrap">
                    <h4>Top Processes on {activeNode}</h4>
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>PID</th>
                          <th>Name</th>
                          <th>CPU %</th>
                          <th>Memory (MB)</th>
                          <th>Action</th>
                        </tr>
                      </thead>
                      <tbody>
                        {activeSys.top_processes.map((p) => (
                          <tr key={p.pid}>
                            <td>{p.pid}</td>
                            <td>{p.name}</td>
                            <td>{p.cpu_pct.toFixed(1)}%</td>
                            <td>{p.mem_mb} MB</td>
                            <td>
                              {confirmKillPid === p.pid ? (
                                <span className="toolbar-left">
                                  <button
                                    className="btn-xs btn-danger"
                                    onClick={() => handleKillProcess(p.pid)}
                                  >
                                    Confirm Kill
                                  </button>
                                  <button
                                    className="btn-xs"
                                    onClick={() => setConfirmKillPid(null)}
                                  >
                                    Cancel
                                  </button>
                                </span>
                              ) : (
                                <button
                                  className="btn-xs btn-danger"
                                  onClick={() => setConfirmKillPid(p.pid)}
                                >
                                  Kill
                                </button>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </>
            ) : (
              <div className="empty-box">Loading telemetry for {activeNode}...</div>
            )}
          </div>
        )}

        {subTab === 'shell' && (
          <div className="telemetry-section">
            <div className="action-row">
              <input
                className="text-input"
                placeholder="Enter command (e.g. hostname, whoami, git status -sb)..."
                value={shellCmd}
                onChange={(e) => setShellCmd(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && !shellRunning) handleRunShell(false);
                }}
              />
              <button
                className="btn btn-primary"
                disabled={shellRunning || !shellCmd.trim()}
                onClick={() => handleRunShell(false)}
              >
                Run on {activeNode}
              </button>
              <button
                className="btn btn-success"
                disabled={shellRunning || !shellCmd.trim() || checkedNodes.length === 0}
                onClick={() => handleRunShell(true)}
              >
                Broadcast ({checkedNodes.length})
              </button>
            </div>

            {shellResults.length > 0 && (
              <div className="result-grid">
                {shellResults.map((r, idx) => (
                  <div
                    key={`${r.node}-${idx}`}
                    className={`result-card ${r.ok ? 'result-ok' : 'result-err'}`}
                  >
                    <div className="node-card-header">
                      <span className={`status-dot ${r.ok ? 'online' : 'offline'}`} />
                      <strong>{r.node}</strong>
                      <span className="badge">{r.ok ? 'OK' : 'ERROR'}</span>
                      <span className="muted">{r.duration_ms}ms</span>
                    </div>
                    <pre className="cmd-output">{formatInvokeOutput(r)}</pre>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {subTab === 'windows' && (
          <div className="telemetry-section">
            <div className="action-row">
              <input
                className="text-input"
                placeholder={`Filter open windows on ${activeNode}...`}
                value={winFilter}
                onChange={(e) => setWinFilter(e.target.value)}
              />
              <button className="btn" onClick={() => loadWindows(activeNode)} disabled={winLoading}>
                {winLoading ? 'Loading...' : 'Refresh Windows'}
              </button>
            </div>
            {winError && <div className="alert-error">{winError}</div>}
            {filteredWindows.length === 0 ? (
              <div className="empty-box">No matching windows on {activeNode}.</div>
            ) : (
              <table className="data-table">
                <thead>
                  <tr>
                    <th>PID</th>
                    <th>Process</th>
                    <th>Window Title</th>
                  </tr>
                </thead>
                <tbody>
                  {filteredWindows.map((w, i) => (
                    <tr key={`${w.pid}-${i}`}>
                      <td>{w.pid ?? '-'}</td>
                      <td>{w.process ?? '-'}</td>
                      <td>{w.title ?? '-'}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        )}

        {subTab === 'docker' && (
          <div className="telemetry-section">
            <div className="panel-toolbar">
              <h4>Docker Containers on {activeNode}</h4>
              <button
                className="btn"
                onClick={() => loadDocker(activeNode)}
                disabled={dockerLoading}
              >
                {dockerLoading ? 'Loading...' : 'Refresh Docker'}
              </button>
            </div>
            {dockerError && <div className="alert-error">{dockerError}</div>}
            {containers.length === 0 && !dockerError ? (
              <div className="empty-box">No Docker containers found on {activeNode}.</div>
            ) : containers.length > 0 ? (
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Name</th>
                    <th>Image</th>
                    <th>State</th>
                    <th>Status</th>
                    <th>Actions</th>
                  </tr>
                </thead>
                <tbody>
                  {containers.map((c, idx) => {
                    const cid = c.name || c.id || String(idx);
                    return (
                      <tr key={cid}>
                        <td>{c.name || c.id}</td>
                        <td>{c.image}</td>
                        <td>
                          <span className="badge">{c.state}</span>
                        </td>
                        <td>{c.status}</td>
                        <td className="toolbar-left">
                          <button
                            className="btn-xs btn-success"
                            onClick={() => handleDockerAction(cid, 'start')}
                          >
                            Start
                          </button>
                          <button
                            className="btn-xs btn-primary"
                            onClick={() => handleDockerAction(cid, 'restart')}
                          >
                            Restart
                          </button>
                          <button
                            className="btn-xs btn-danger"
                            onClick={() => handleDockerAction(cid, 'stop')}
                          >
                            Stop
                          </button>
                          <button className="btn-xs" onClick={() => handleDockerLogs(cid)}>
                            Logs
                          </button>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            ) : null}

            {dockerLogs && (
              <div className="result-card">
                <div className="panel-toolbar">
                  <strong>Logs: {dockerLogs.name}</strong>
                  <button className="btn-xs" onClick={() => setDockerLogs(null)}>
                    Close
                  </button>
                </div>
                <pre className="cmd-output">{dockerLogs.text}</pre>
              </div>
            )}
          </div>
        )}

        {subTab === 'actions' && (
          <div className="telemetry-section">
            <div className="policy-grid">
              <div className="policy-card">
                <h4>Desktop Notification (pc_notify)</h4>
                <div className="stack-form">
                  <input
                    className="text-input"
                    placeholder="Title"
                    value={notifyTitle}
                    onChange={(e) => setNotifyTitle(e.target.value)}
                  />
                  <input
                    className="text-input"
                    placeholder="Message..."
                    value={notifyMsg}
                    onChange={(e) => setNotifyMsg(e.target.value)}
                  />
                  <div className="toolbar-left">
                    <button
                      className="btn btn-primary"
                      disabled={actionRunning || !notifyMsg.trim()}
                      onClick={() =>
                        runQuickAction(false, 'pc_notify', {
                          title: notifyTitle || 'ForgeDock',
                          message: notifyMsg,
                        })
                      }
                    >
                      Send to {activeNode}
                    </button>
                    <button
                      className="btn btn-success"
                      disabled={actionRunning || !notifyMsg.trim() || checkedNodes.length === 0}
                      onClick={() =>
                        runQuickAction(true, 'pc_notify', {
                          title: notifyTitle || 'ForgeDock',
                          message: notifyMsg,
                        })
                      }
                    >
                      Broadcast ({checkedNodes.length})
                    </button>
                  </div>
                </div>
              </div>

              <div className="policy-card">
                <h4>Open URL / File / App (pc_open)</h4>
                <div className="stack-form">
                  <input
                    className="text-input"
                    placeholder="https://... or path/app"
                    value={openTarget}
                    onChange={(e) => setOpenTarget(e.target.value)}
                  />
                  <div className="toolbar-left">
                    <button
                      className="btn btn-primary"
                      disabled={actionRunning || !openTarget.trim()}
                      onClick={() => runQuickAction(false, 'pc_open', { target: openTarget })}
                    >
                      Open on {activeNode}
                    </button>
                    <button
                      className="btn btn-success"
                      disabled={actionRunning || !openTarget.trim() || checkedNodes.length === 0}
                      onClick={() => runQuickAction(true, 'pc_open', { target: openTarget })}
                    >
                      Broadcast ({checkedNodes.length})
                    </button>
                  </div>
                </div>
              </div>

              <div className="policy-card">
                <h4>Clipboard Sync (pc_clipboard)</h4>
                <div className="stack-form">
                  <input
                    className="text-input"
                    placeholder="Text to write to clipboard..."
                    value={clipText}
                    onChange={(e) => setClipText(e.target.value)}
                  />
                  <div className="toolbar-left">
                    <button
                      className="btn"
                      disabled={actionRunning}
                      onClick={() => runQuickAction(false, 'pc_clipboard', { action: 'read' })}
                    >
                      Read {activeNode}
                    </button>
                    <button
                      className="btn btn-primary"
                      disabled={actionRunning || !clipText}
                      onClick={() =>
                        runQuickAction(false, 'pc_clipboard', { action: 'write', text: clipText })
                      }
                    >
                      Write {activeNode}
                    </button>
                    <button
                      className="btn btn-success"
                      disabled={actionRunning || !clipText || checkedNodes.length === 0}
                      onClick={() =>
                        runQuickAction(true, 'pc_clipboard', { action: 'write', text: clipText })
                      }
                    >
                      Sync to {checkedNodes.length}
                    </button>
                  </div>
                </div>
              </div>
            </div>

            {actionResults.length > 0 && (
              <div className="result-grid">
                {actionResults.map((r, idx) => (
                  <div
                    key={`${r.node}-${idx}`}
                    className={`result-card ${r.ok ? 'result-ok' : 'result-err'}`}
                  >
                    <div className="node-card-header">
                      <span className={`status-dot ${r.ok ? 'online' : 'offline'}`} />
                      <strong>{r.node}</strong>
                      <span className="badge">{r.ok ? 'OK' : 'ERROR'}</span>
                      <span className="muted">{r.duration_ms}ms</span>
                    </div>
                    <pre className="cmd-output">{formatInvokeOutput(r)}</pre>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};

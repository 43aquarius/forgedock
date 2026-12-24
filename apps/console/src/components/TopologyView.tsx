import React, { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type {
  DockerContainer,
  NodeInfo,
  NodeInvokeResult,
  SysInfo,
  WindowEntry,
} from '../types';

type SubTab = 'telemetry' | 'screen' | 'shell' | 'windows' | 'docker' | 'actions';

interface TopologyViewProps {
  onNodesChange?: (nodes: NodeInfo[]) => void;
  trustedNodes: string[];
  pendingCount: number;
  onToggleNodeTrust: (nodeId: string, trusted: boolean) => Promise<void>;
  onOpenApprovals: () => void;
}

const SHELL_PRESETS = ['uptime', 'df -h', 'free -h', 'git status -sb', 'whoami'];

export const TopologyView: React.FC<TopologyViewProps> = ({
  onNodesChange,
  trustedNodes,
  pendingCount,
  onToggleNodeTrust,
  onOpenApprovals,
}) => {
  const { t } = useI18n();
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
  const [busyTrustNode, setBusyTrustNode] = useState<string | null>(null);
  const [screenImg, setScreenImg] = useState<string | null>(null);
  const [screenMeta, setScreenMeta] = useState<{ ms: number; kb: number } | null>(null);
  const [screenErr, setScreenErr] = useState<string | null>(null);
  const [screenLoading, setScreenLoading] = useState(false);
  const [screenGrid, setScreenGrid] = useState(false);
  const [screenSharp, setScreenSharp] = useState(false);
  const [screenVirtual, setScreenVirtual] = useState(false);

  const captureScreen = async (nodeId: string) => {
    setScreenLoading(true);
    setScreenErr(null);
    try {
      const nodeObj = nodes.find((x) => x.id === nodeId);
      const isAndroid = (nodeObj?.os || '').toLowerCase() === 'android';
      const args: Record<string, unknown> = {
        max_edge: screenSharp ? 960 : 480,
        jpeg_quality: screenSharp ? 68 : 45,
        grid: screenGrid,
        include_base64: true,
      };
      if (isAndroid && screenVirtual) {
        args.virtual_display = true;
      }
      const res = await invokeNode(nodeId, 'desktop_screenshot', args);
      if (!res.ok) {
        setScreenErr(res.error || t('unknownError'));
        return;
      }
      let payload: unknown = res.result;
      if (typeof payload === 'string') {
        try {
          payload = JSON.parse(payload);
        } catch {
          // leave as string
        }
      }
      const b64 =
        payload && typeof payload === 'object'
          ? ((payload as Record<string, unknown>).image_base64 as string | undefined)
          : undefined;
      if (!b64) {
        setScreenErr(t('unknownError'));
        return;
      }
      const src = b64.startsWith('data:') ? b64 : `data:image/jpeg;base64,${b64}`;
      setScreenImg(src);
      setScreenMeta({
        ms: res.duration_ms,
        kb: Math.max(1, Math.round((b64.length * 3) / 4 / 1024)),
      });
    } catch (e) {
      setScreenErr(String(e));
    } finally {
      setScreenLoading(false);
    }
  };

  const formatUptime = (sec: number): string => {
    const d = Math.floor(sec / 86400);
    const h = Math.floor((sec % 86400) / 3600);
    const m = Math.floor((sec % 3600) / 60);
    return d > 0 ? t('uptimeDHM', { d, h, m }) : t('uptimeHM', { h, m });
  };

  const formatInvokeOutput = (res: NodeInvokeResult): string => {
    if (!res.ok) return res.error || t('unknownError');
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
  };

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
        setWinError(res.error || t('failedListWindows'));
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
        setDockerError(res.error || t('dockerUnavailable'));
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

  useEffect(() => {
    setScreenImg(null);
    setScreenMeta(null);
    setScreenErr(null);
  }, [activeNode]);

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

  const trustedSet = new Set(trustedNodes);
  const activeNodeObj = nodes.find((n) => n.id === activeNode);
  const isActiveAndroid = (activeNodeObj?.os || '').toLowerCase() === 'android';

  const validMetrics = nodes
    .map((n) => fleetSysInfo[n.id])
    .filter((i): i is SysInfo => Boolean(i && i.cpu && i.memory));
  const avgCpu = validMetrics.length
    ? validMetrics.reduce((a, b) => a + b.cpu.global_usage_pct, 0) / validMetrics.length
    : null;
  const avgRam = validMetrics.length
    ? validMetrics.reduce((a, b) => a + b.memory.usage_pct, 0) / validMetrics.length
    : null;

  const barTone = (pct: number) =>
    pct >= 85 ? 'bar-danger' : pct >= 65 ? 'bar-warn' : 'bar-ok';

  return (
    <div className="panel">
      <div className="kpi-grid">
        <div className="kpi-card">
          <span className="kpi-label">{t('kpiOnlineNodes')}</span>
          <strong className="kpi-value tabular">{nodes.length}</strong>
        </div>
        <div className="kpi-card kpi-trust" onClick={onOpenApprovals} role="button" tabIndex={0}>
          <span className="kpi-label">{t('kpiTrustedNodes')}</span>
          <strong className="kpi-value tabular">{trustedNodes.length}</strong>
        </div>
        <div
          className={`kpi-card ${pendingCount > 0 ? 'kpi-warn' : ''}`}
          onClick={onOpenApprovals}
          role="button"
          tabIndex={0}
        >
          <span className="kpi-label">{t('kpiPendingL2')}</span>
          <strong className="kpi-value tabular">{pendingCount}</strong>
        </div>
        <div className="kpi-card">
          <span className="kpi-label">{t('kpiClusterLoad')}</span>
          <strong className="kpi-value kpi-value-sm tabular">
            {avgCpu !== null && avgRam !== null
              ? `CPU ${avgCpu.toFixed(0)}% · RAM ${avgRam.toFixed(0)}%`
              : '—'}
          </strong>
        </div>
      </div>
      <div className="panel-toolbar">
        <div className="toolbar-left">
          <h3>{t('meshTitle', { count: nodes.length })}</h3>
          <span className="badge">{t('badgeActive', { id: activeNode })}</span>
          <span className="badge">{t('badgeChecked', { count: checkedNodes.length })}</span>
        </div>
        <div className="toolbar-left">
          <button
            className="btn"
            onClick={() => setCheckedNodes(nodes.map((n) => n.id))}
            disabled={nodes.length === 0}
          >
            {t('selectAll')}
          </button>
          <button
            className="btn"
            onClick={() =>
              setCheckedNodes(nodes.filter((n) => n.id !== 'local').map((n) => n.id))
            }
            disabled={nodes.length <= 1}
          >
            {t('remoteOnly')}
          </button>
          <button className="btn" onClick={() => setCheckedNodes([])}>
            {t('clearBtn')}
          </button>
          <button className="btn btn-primary" onClick={loadFleet} disabled={loading}>
            {loading ? t('refreshing') : t('refreshFleet')}
          </button>
        </div>
      </div>

      <div className="node-grid">
        {nodes.map((n) => {
          const info = fleetSysInfo[n.id];
          const isActive = activeNode === n.id;
          const isChecked = checkedNodes.includes(n.id);
          const isTrusted = trustedSet.has(n.id);
          return (
            <div
              key={n.id}
              onClick={() => setActiveNode(n.id)}
              className={`node-card node-clickable ${n.id === 'local' ? 'node-hub' : ''} ${
                isActive ? 'node-selected' : ''
              } ${isTrusted ? 'node-trusted' : ''}`}
            >
              <div className="node-card-header">
                <div className="node-card-title-group">
                  <input
                    type="checkbox"
                    checked={isChecked}
                    onChange={() => {}}
                    onClick={(e) => toggleChecked(n.id, e)}
                    title={t('includeBroadcastTitle')}
                  />
                  <span className="status-dot online" />
                  <strong className="node-id-text">{n.id}</strong>
                  <span className="badge">{n.id === 'local' ? t('roleHub') : t('roleRunner')}</span>
                </div>
                <button
                  type="button"
                  className={`trust-chip ${isTrusted ? 'on' : ''}`}
                  disabled={busyTrustNode === n.id}
                  title={t('trustToggleTitle')}
                  onClick={async (e) => {
                    e.stopPropagation();
                    setBusyTrustNode(n.id);
                    try {
                      await onToggleNodeTrust(n.id, !isTrusted);
                    } finally {
                      setBusyTrustNode(null);
                    }
                  }}
                >
                  <span className="trust-chip-dot" />
                  {isTrusted ? t('trustOnLabel') : t('trustOffLabel')}
                </button>
              </div>

              <div className="node-meta">
                <span>
                  {n.os}/{n.arch}
                  {info?.hostname ? ` · ${info.hostname}` : ''}
                </span>
                {info?.uptime_sec !== undefined && (
                  <span>{t('uptimeLabel', { val: formatUptime(info.uptime_sec) })}</span>
                )}
              </div>

              {info?.cpu && info?.memory ? (
                <div className="mini-metrics">
                  <div className="mini-metric-row">
                    <span>{t('cpuShort', { val: info.cpu.global_usage_pct.toFixed(0) })}</span>
                    <div className="progress-bar mini-bar">
                      <div
                        className={`progress-fill ${barTone(info.cpu.global_usage_pct)}`}
                        style={{ width: `${Math.min(100, info.cpu.global_usage_pct)}%` }}
                      />
                    </div>
                  </div>
                  <div className="mini-metric-row">
                    <span>{t('ramShort', { val: info.memory.usage_pct.toFixed(0) })}</span>
                    <div className="progress-bar mini-bar">
                      <div
                        className={`progress-fill ${barTone(info.memory.usage_pct)}`}
                        style={{ width: `${Math.min(100, info.memory.usage_pct)}%` }}
                      />
                    </div>
                  </div>
                </div>
              ) : info?.error ? (
                <div className="muted" style={{ marginTop: 6 }}>
                  {t('telemetryErrShort', { msg: info.error.slice(0, 60) })}
                </div>
              ) : (
                <div className="muted" style={{ marginTop: 6 }}>
                  {t('collectingTelemetry')}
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
                ['telemetry', t('subTabTelemetry')],
                ['screen', t('subTabScreen')],
                ['shell', t('subTabShell')],
                ['windows', t('subTabWindows')],
                ['docker', t('subTabDocker')],
                ['actions', t('subTabActions')],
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
            {t('inspectingLabel')}
            <strong>{activeNode}</strong>
            {checkedNodes.length > 1
              ? t('broadcastTargetsLabel', { list: checkedNodes.join(', ') })
              : ''}
          </span>
        </div>

        {subTab === 'telemetry' && (
          <div className="telemetry-section">
            {activeSys?.error && <div className="alert-error">{activeSys.error}</div>}
            {activeSys?.cpu && activeSys?.memory ? (
              <>
                <div className="metric-grid">
                  <div className="metric-card">
                    <div className="metric-label">
                      {t('cpuUsageLabel', { cores: activeSys.cpu.cores })}
                    </div>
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
                      {t('loadAvgLabel', { val: activeSys.cpu.load_avg.join(' / ') })}
                    </div>
                  </div>

                  <div className="metric-card">
                    <div className="metric-label">{t('memoryLabel')}</div>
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
                    <div className="metric-label">
                      {t('hostUptimeLabel', { node: activeNode })}
                    </div>
                    <div className="metric-value">{formatUptime(activeSys.uptime_sec)}</div>
                    <div className="metric-sub">
                      {activeSys.hostname} · {activeSys.os_name} {activeSys.os_version} (
                      {activeSys.arch})
                    </div>
                  </div>
                </div>

                {activeSys.disks && activeSys.disks.length > 0 && (
                  <div>
                    <h4>{t('disksTitle')}</h4>
                    <div className="metric-grid">
                      {activeSys.disks.slice(0, 6).map((d, i) => (
                        <div key={i} className="metric-card">
                          <div className="metric-label">
                            {d.mount_point} ({d.fs})
                          </div>
                          <div className="metric-sub">
                            {t('diskFreeSub', {
                              avail: d.available_gb.toFixed(1),
                              total: d.total_gb.toFixed(1),
                              pct: d.usage_pct.toFixed(0),
                            })}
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
                    <h4>{t('topProcessesTitle', { node: activeNode })}</h4>
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>{t('thPid')}</th>
                          <th>{t('thName')}</th>
                          <th>{t('thCpu')}</th>
                          <th>{t('thMem')}</th>
                          <th>{t('thAction')}</th>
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
                                    {t('confirmKill')}
                                  </button>
                                  <button
                                    className="btn-xs"
                                    onClick={() => setConfirmKillPid(null)}
                                  >
                                    {t('cancelBtn')}
                                  </button>
                                </span>
                              ) : (
                                <button
                                  className="btn-xs btn-danger"
                                  onClick={() => setConfirmKillPid(p.pid)}
                                >
                                  {t('killBtn')}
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
              <div className="empty-box">{t('loadingTelemetry', { node: activeNode })}</div>
            )}
          </div>
        )}

        {subTab === 'screen' && (
          <div className="telemetry-section">
            <div className="panel-toolbar">
              <div className="toolbar-left">
                <button
                  className="btn btn-primary"
                  disabled={screenLoading}
                  onClick={() => captureScreen(activeNode)}
                >
                  {screenLoading ? t('capturingScreen') : t('captureScreen')}
                </button>
                <label className="check-pill">
                  <input
                    type="checkbox"
                    checked={screenGrid}
                    onChange={(e) => setScreenGrid(e.target.checked)}
                  />
                  <span>{t('screenGridLabel')}</span>
                </label>
                <button
                  type="button"
                  className={`btn ${screenSharp ? 'btn-primary' : ''}`}
                  onClick={() => setScreenSharp((v) => !v)}
                >
                  {screenSharp ? t('screenQualityStd') : t('screenQualityFast')}
                </button>
                {isActiveAndroid && (
                  <label className="check-pill">
                    <input
                      type="checkbox"
                      checked={screenVirtual}
                      onChange={(e) => setScreenVirtual(e.target.checked)}
                    />
                    <span>{t('screenVirtualLabel')}</span>
                  </label>
                )}
              </div>
              {screenMeta && (
                <span className="stat-pill tabular">
                  {t('screenMeta', { ms: screenMeta.ms, size: `${screenMeta.kb} KB` })}
                </span>
              )}
            </div>
            {screenErr && <div className="alert-error">{screenErr}</div>}
            {screenImg ? (
              <div className="screen-frame">
                <img src={screenImg} alt={activeNode} className="screen-img" />
              </div>
            ) : (
              <div className="empty-box">{t('screenEmptyHint')}</div>
            )}
          </div>
        )}

        {subTab === 'shell' && (
          <div className="telemetry-section">
            <div className="preset-row">
              <span className="muted">{t('shellPresetsLabel')}</span>
              {SHELL_PRESETS.map((cmd) => (
                <button
                  key={cmd}
                  type="button"
                  className="preset-chip"
                  onClick={() => setShellCmd(cmd)}
                >
                  {cmd}
                </button>
              ))}
            </div>
                        <div className="action-row">
              <input
                className="text-input"
                placeholder={t('shellPlaceholder')}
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
                {t('runOnNode', { node: activeNode })}
              </button>
              <button
                className="btn btn-success"
                disabled={shellRunning || !shellCmd.trim() || checkedNodes.length === 0}
                onClick={() => handleRunShell(true)}
              >
                {t('broadcastCount', { count: checkedNodes.length })}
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
                      <span className="badge">{r.ok ? t('statusOk') : t('statusError')}</span>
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
                placeholder={t('winFilterPlaceholder')}
                value={winFilter}
                onChange={(e) => setWinFilter(e.target.value)}
              />
              <button className="btn" onClick={() => loadWindows(activeNode)} disabled={winLoading}>
                {winLoading ? t('loading') : t('refreshWindows')}
              </button>
            </div>
            {winError && <div className="alert-error">{winError}</div>}
            {filteredWindows.length === 0 ? (
              <div className="empty-box">{t('noMatchingWindows', { node: activeNode })}</div>
            ) : (
              <table className="data-table">
                <thead>
                  <tr>
                    <th>{t('thPid')}</th>
                    <th>{t('thProcess')}</th>
                    <th>{t('thWindowTitle')}</th>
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
              <h4>{t('dockerTitle', { node: activeNode })}</h4>
              <button
                className="btn"
                onClick={() => loadDocker(activeNode)}
                disabled={dockerLoading}
              >
                {dockerLoading ? t('loading') : t('refreshDocker')}
              </button>
            </div>
            {dockerError && <div className="alert-error">{dockerError}</div>}
            {containers.length === 0 && !dockerError ? (
              <div className="empty-box">{t('noDockerContainers', { node: activeNode })}</div>
            ) : containers.length > 0 ? (
              <table className="data-table">
                <thead>
                  <tr>
                    <th>{t('thName')}</th>
                    <th>{t('thImage')}</th>
                    <th>{t('thState')}</th>
                    <th>{t('thStatus')}</th>
                    <th>{t('thActions')}</th>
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
                            {t('dockerStart')}
                          </button>
                          <button
                            className="btn-xs btn-primary"
                            onClick={() => handleDockerAction(cid, 'restart')}
                          >
                            {t('dockerRestart')}
                          </button>
                          <button
                            className="btn-xs btn-danger"
                            onClick={() => handleDockerAction(cid, 'stop')}
                          >
                            {t('dockerStop')}
                          </button>
                          <button className="btn-xs" onClick={() => handleDockerLogs(cid)}>
                            {t('dockerLogs')}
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
                  <strong>{t('logsTitle', { name: dockerLogs.name })}</strong>
                  <button className="btn-xs" onClick={() => setDockerLogs(null)}>
                    {t('closeBtn')}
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
                <h4>{t('cardNotifyTitle')}</h4>
                <div className="stack-form">
                  <input
                    className="text-input"
                    placeholder={t('notifyTitlePlaceholder')}
                    value={notifyTitle}
                    onChange={(e) => setNotifyTitle(e.target.value)}
                  />
                  <input
                    className="text-input"
                    placeholder={t('notifyMsgPlaceholder')}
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
                      {t('sendToNode', { node: activeNode })}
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
                      {t('broadcastCount', { count: checkedNodes.length })}
                    </button>
                  </div>
                </div>
              </div>

              <div className="policy-card">
                <h4>{t('cardOpenTitle')}</h4>
                <div className="stack-form">
                  <input
                    className="text-input"
                    placeholder={t('openTargetPlaceholder')}
                    value={openTarget}
                    onChange={(e) => setOpenTarget(e.target.value)}
                  />
                  <div className="toolbar-left">
                    <button
                      className="btn btn-primary"
                      disabled={actionRunning || !openTarget.trim()}
                      onClick={() => runQuickAction(false, 'pc_open', { target: openTarget })}
                    >
                      {t('openOnNode', { node: activeNode })}
                    </button>
                    <button
                      className="btn btn-success"
                      disabled={actionRunning || !openTarget.trim() || checkedNodes.length === 0}
                      onClick={() => runQuickAction(true, 'pc_open', { target: openTarget })}
                    >
                      {t('broadcastCount', { count: checkedNodes.length })}
                    </button>
                  </div>
                </div>
              </div>

              <div className="policy-card">
                <h4>{t('cardClipTitle')}</h4>
                <div className="stack-form">
                  <input
                    className="text-input"
                    placeholder={t('clipPlaceholder')}
                    value={clipText}
                    onChange={(e) => setClipText(e.target.value)}
                  />
                  <div className="toolbar-left">
                    <button
                      className="btn"
                      disabled={actionRunning}
                      onClick={() => runQuickAction(false, 'pc_clipboard', { action: 'read' })}
                    >
                      {t('readNode', { node: activeNode })}
                    </button>
                    <button
                      className="btn btn-primary"
                      disabled={actionRunning || !clipText}
                      onClick={() =>
                        runQuickAction(false, 'pc_clipboard', { action: 'write', text: clipText })
                      }
                    >
                      {t('writeNode', { node: activeNode })}
                    </button>
                    <button
                      className="btn btn-success"
                      disabled={actionRunning || !clipText || checkedNodes.length === 0}
                      onClick={() =>
                        runQuickAction(true, 'pc_clipboard', { action: 'write', text: clipText })
                      }
                    >
                      {t('syncToCount', { count: checkedNodes.length })}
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
                      <span className="badge">{r.ok ? t('statusOk') : t('statusError')}</span>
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

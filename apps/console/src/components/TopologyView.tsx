import React, { useEffect, useState } from 'react';
import type { NodeInfo, SysInfo } from '../types';

export const TopologyView: React.FC = () => {
  const [nodes, setNodes] = useState<NodeInfo[]>([]);
  const [sysInfo, setSysInfo] = useState<SysInfo | null>(null);
  const [loading, setLoading] = useState(false);

  const loadData = async () => {
    setLoading(true);
    try {
      const [nRes, sRes] = await Promise.all([
        fetch('/api/nodes').then((r) => r.json()),
        fetch('/api/sysinfo').then((r) => r.json()),
      ]);
      if (Array.isArray(nRes)) setNodes(nRes);
      if (sRes && sRes.cpu) setSysInfo(sRes);
    } catch {
      // ignore transient network errors
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadData();
    const timer = setInterval(loadData, 10000);
    return () => clearInterval(timer);
  }, []);

  const formatUptime = (sec: number) => {
    const h = Math.floor(sec / 3600);
    const m = Math.floor((sec % 3600) / 60);
    return `${h}h ${m}m`;
  };

  return (
    <div className="panel">
      <div className="panel-toolbar">
        <h3>Mesh Node Topology ({nodes.length} online)</h3>
        <button className="btn" onClick={loadData} disabled={loading}>
          {loading ? 'Refreshing...' : 'Refresh'}
        </button>
      </div>

      <div className="node-grid">
        {nodes.map((n) => (
          <div key={n.id} className={`node-card ${n.id === 'local' ? 'node-hub' : ''}`}>
            <div className="node-card-header">
              <span className="status-dot online" />
              <strong>{n.id}</strong>
              <span className="badge">{n.id === 'local' ? 'HUB / LOCAL' : 'RUNNER'}</span>
            </div>
            <div className="node-meta">
              <span>OS: {n.os}</span>
              <span>Arch: {n.arch}</span>
              <span>Status: {n.status}</span>
            </div>
          </div>
        ))}
      </div>

      {sysInfo && (
        <div className="telemetry-section">
          <h3>Local Hub Telemetry — {sysInfo.hostname}</h3>
          <div className="metric-grid">
            <div className="metric-card">
              <div className="metric-label">CPU Usage ({sysInfo.cpu.cores} cores)</div>
              <div className="metric-value">{sysInfo.cpu.global_usage_pct.toFixed(1)}%</div>
              <div className="progress-bar">
                <div
                  className="progress-fill"
                  style={{ width: `${Math.min(100, sysInfo.cpu.global_usage_pct)}%` }}
                />
              </div>
              <div className="metric-sub">
                Load avg: {sysInfo.cpu.load_avg.join(' / ')}
              </div>
            </div>

            <div className="metric-card">
              <div className="metric-label">Memory</div>
              <div className="metric-value">{sysInfo.memory.usage_pct.toFixed(1)}%</div>
              <div className="progress-bar">
                <div
                  className="progress-fill"
                  style={{ width: `${Math.min(100, sysInfo.memory.usage_pct)}%` }}
                />
              </div>
              <div className="metric-sub">
                {sysInfo.memory.used_mb} MB / {sysInfo.memory.total_mb} MB
              </div>
            </div>

            <div className="metric-card">
              <div className="metric-label">Host & Uptime</div>
              <div className="metric-value">{formatUptime(sysInfo.uptime_sec)}</div>
              <div className="metric-sub">
                {sysInfo.os_name} {sysInfo.os_version} ({sysInfo.arch})
              </div>
            </div>
          </div>

          {sysInfo.top_processes.length > 0 && (
            <div className="proc-table-wrap">
              <h4>Top Processes (by Memory)</h4>
              <table className="data-table">
                <thead>
                  <tr>
                    <th>PID</th>
                    <th>Name</th>
                    <th>CPU %</th>
                    <th>Memory (MB)</th>
                  </tr>
                </thead>
                <tbody>
                  {sysInfo.top_processes.map((p) => (
                    <tr key={p.pid}>
                      <td>{p.pid}</td>
                      <td>{p.name}</td>
                      <td>{p.cpu_pct.toFixed(1)}%</td>
                      <td>{p.mem_mb} MB</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}
    </div>
  );
};

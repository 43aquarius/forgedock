import React, { useCallback, useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { AddonItem, AddonSnapshot } from '../types';

interface TunnelsViewProps {
  refreshSignal: number;
}

export const TunnelsView: React.FC<TunnelsViewProps> = ({ refreshSignal }) => {
  const { t } = useI18n();
  const [snap, setSnap] = useState<AddonSnapshot | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string>('');
  const [savedToast, setSavedToast] = useState<string>('');
  const [copiedKey, setCopiedKey] = useState<string>('');
  const [openLogs, setOpenLogs] = useState<Record<string, boolean>>({});

  // Form states
  const [tsHostname, setTsHostname] = useState('');
  const [tsAuthkey, setTsAuthkey] = useState('');
  const [tsFunnel, setTsFunnel] = useState(false);
  const [cfToken, setCfToken] = useState('');
  const [ngrokToken, setNgrokToken] = useState('');
  const [ngrokDomain, setNgrokDomain] = useState('');
  const [configHydrated, setConfigHydrated] = useState(false);

  const fetchAddons = useCallback(async () => {
    try {
      const res = await fetch('/api/addons');
      if (!res.ok) return;
      const data: AddonSnapshot = await res.json();
      setSnap(data);
      if (!configHydrated && data.config) {
        setTsHostname(data.config.ts_hostname || '');
        setTsFunnel(Boolean(data.config.ts_funnel_enabled));
        setNgrokDomain(data.config.ngrok_domain || '');
        setConfigHydrated(true);
      }
    } catch {
      // ignore transient network errors
    }
  }, [configHydrated]);

  useEffect(() => {
    void fetchAddons();
  }, [fetchAddons, refreshSignal]);

  // Poll while any addon is downloading or starting
  useEffect(() => {
    const active = snap?.addons.some(
      (a) =>
        a.status.state === 'downloading' ||
        a.status.state === 'starting' ||
        a.status.state === 'auth_required'
    );
    if (!active) return;
    const timer = window.setInterval(() => {
      void fetchAddons();
    }, 1500);
    return () => window.clearInterval(timer);
  }, [snap, fetchAddons]);

  const callAction = async (
    id: string,
    action: 'install' | 'start' | 'stop' | 'uninstall' | 'config',
    body?: Record<string, unknown>
  ) => {
    setBusyId(`${id}:${action}`);
    setErrorMsg('');
    try {
      const res = await fetch(`/api/addons/${encodeURIComponent(id)}/${action}`, {
        method: 'POST',
        headers: body ? { 'Content-Type': 'application/json' } : undefined,
        body: body ? JSON.stringify(body) : undefined,
      });
      const data = await res.json().catch(() => ({}));
      if (!res.ok) {
        setErrorMsg(data?.error || `HTTP ${res.status}`);
      } else if (data?.addons) {
        setSnap(data as AddonSnapshot);
        if (action === 'config') {
          setSavedToast(id);
          window.setTimeout(() => setSavedToast(''), 2200);
        }
      }
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusyId(null);
    }
  };

  const handleSaveConfig = async (id: AddonItem['id']) => {
    if (id === 'tsbridge') {
      const patch: Record<string, unknown> = {
        ts_hostname: tsHostname,
        ts_funnel_enabled: tsFunnel,
      };
      if (tsAuthkey.trim()) patch.ts_authkey = tsAuthkey.trim();
      await callAction(id, 'config', patch);
      setTsAuthkey('');
    } else if (id === 'cloudflared') {
      await callAction(id, 'config', { cf_tunnel_token: cfToken.trim() });
      setCfToken('');
    } else if (id === 'ngrok') {
      const patch: Record<string, unknown> = { ngrok_domain: ngrokDomain.trim() };
      if (ngrokToken.trim()) patch.ngrok_authtoken = ngrokToken.trim();
      await callAction(id, 'config', patch);
      setNgrokToken('');
    }
  };

  const handleCopy = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(''), 1600);
    } catch {
      // ignore clipboard denial
    }
  };

  const renderStatusBadge = (item: AddonItem) => {
    const st = item.status;
    switch (st.state) {
      case 'not_installed':
        return <span className="badge">{t('addonStateNotInstalled')}</span>;
      case 'downloading':
        return (
          <span className="badge risk-l1">
            {t('addonStateDownloading', { pct: st.percent })}
          </span>
        );
      case 'installed':
        return <span className="badge">{t('addonStateInstalled')}</span>;
      case 'starting':
        return <span className="badge risk-l1">{t('addonStateStarting')}</span>;
      case 'auth_required':
        return <span className="badge risk-l2">{t('addonStateAuthRequired')}</span>;
      case 'running':
        return <span className="badge badge-online">{t('addonStateRunning')}</span>;
      case 'error':
        return <span className="badge risk-l2">{t('addonStateError')}</span>;
    }
  };

  const getDesc = (id: AddonItem['id']) => {
    if (id === 'tsbridge') return t('addonTsDesc');
    if (id === 'cloudflared') return t('addonCfDesc');
    return t('addonNgrokDesc');
  };

  return (
    <div className="panel">
      <div className="panel-toolbar">
        <div className="toolbar-left">
          <div>
            <h2 style={{ margin: 0, fontSize: '15px' }}>{t('tunnelsTitle')}</h2>
            <div className="muted" style={{ fontSize: '12px', marginTop: '4px' }}>
              {t('tunnelsSubtitle')}
            </div>
            {snap && (
              <div className="muted tabular" style={{ fontSize: '11px', marginTop: '4px' }}>
                {t('tunnelsDirLabel', {
                  dir: snap.addons_dir,
                  port: snap.local_port,
                  platform: snap.platform,
                })}
              </div>
            )}
          </div>
        </div>
        <div className="toolbar-right">
          <button className="btn" onClick={() => void fetchAddons()}>
            {t('tunnelsRefresh')}
          </button>
        </div>
      </div>

      {errorMsg && (
        <div className="estop-banner" style={{ marginBottom: '12px' }}>
          <span>{errorMsg}</span>
          <button className="btn-xs" onClick={() => setErrorMsg('')}>
            ×
          </button>
        </div>
      )}

      <div className="tunnels-grid">
        {(snap?.addons || []).map((item) => {
          const st = item.status;
          const isDownloading = st.state === 'downloading';
          const isStarting = st.state === 'starting';
          const isRunning = st.state === 'running' || st.state === 'auth_required';
          const isInstalled = item.source !== 'none';
          const isBusy = busyId !== null && busyId.startsWith(`${item.id}:`);

          return (
            <div key={item.id} className="card tunnel-card">
              <div className="tunnel-card-head">
                <div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                    <strong>{item.display_name}</strong>
                    {renderStatusBadge(item)}
                    <span className="muted" style={{ fontSize: '11px' }}>
                      {item.approx_size}
                    </span>
                    {item.source === 'managed' && (
                      <span className="badge">{t('addonSourceManaged')}</span>
                    )}
                    {item.source === 'system' && (
                      <span className="badge badge-online">{t('addonSourceSystem')}</span>
                    )}
                  </div>
                  <p className="muted" style={{ margin: '6px 0 0', fontSize: '12px', lineHeight: 1.45 }}>
                    {getDesc(item.id)}
                  </p>
                </div>
              </div>

              {isDownloading && st.state === 'downloading' && (
                <div className="tunnel-progress">
                  <div
                    className="tunnel-progress-bar"
                    style={{ width: `${Math.max(4, st.percent)}%` }}
                  />
                </div>
              )}

              {st.state === 'error' && (
                <div className="tunnel-alert tunnel-alert-err">{st.message}</div>
              )}

              {st.state === 'auth_required' && (
                <div className="tunnel-alert tunnel-alert-warn">
                  <a
                    href={st.login_url}
                    target="_blank"
                    rel="noreferrer"
                    className="btn btn-primary"
                    style={{ textDecoration: 'none' }}
                  >
                    {t('addonOpenLoginBtn')}
                  </a>
                  <code className="tunnel-url-code">{st.login_url}</code>
                </div>
              )}

              {st.state === 'running' && (
                <div className="tunnel-urls">
                  {item.public_url ? (
                    <>
                      <div className="tunnel-url-row">
                        <span className="muted">{t('addonPublicUrlLabel')}</span>
                        <code className="tunnel-url-code">{item.public_url}</code>
                        <button
                          className="btn-xs"
                          onClick={() => void handleCopy(`${item.id}:pub`, item.public_url!)}
                        >
                          {copiedKey === `${item.id}:pub` ? t('addonCopiedBtn') : t('addonCopyBtn')}
                        </button>
                      </div>
                      {item.mcp_url && (
                        <div className="tunnel-url-row">
                          <span className="muted">{t('addonMcpUrlLabel')}</span>
                          <code className="tunnel-url-code">{item.mcp_url}</code>
                          <button
                            className="btn-xs"
                            onClick={() => void handleCopy(`${item.id}:mcp`, item.mcp_url!)}
                          >
                            {copiedKey === `${item.id}:mcp` ? t('addonCopiedBtn') : t('addonCopyBtn')}
                          </button>
                        </div>
                      )}
                      {item.mcp_path_url && (
                        <div className="tunnel-url-row">
                          <span className="muted">{t('addonMcpPathUrlLabel')}</span>
                          <code className="tunnel-url-code">{item.mcp_path_url}</code>
                          <button
                            className="btn-xs"
                            onClick={() => void handleCopy(`${item.id}:mcpp`, item.mcp_path_url!)}
                          >
                            {copiedKey === `${item.id}:mcpp` ? t('addonCopiedBtn') : t('addonCopyBtn')}
                          </button>
                        </div>
                      )}
                    </>
                  ) : (
                    <div className="tunnel-url-row">
                      <span className="muted">{t('addonPublicUrlLabel')}</span>
                      <code className="tunnel-url-code">{st.public_url}</code>
                    </div>
                  )}
                </div>
              )}

              {/* Per-addon configuration form */}
              <div className="tunnel-form">
                {item.id === 'tsbridge' && (
                  <>
                    <label className="tunnel-field">
                      <span>{t('addonTsHostnameLabel')}</span>
                      <input
                        type="text"
                        value={tsHostname}
                        onChange={(e) => setTsHostname(e.target.value)}
                        placeholder="praxlink-desktop"
                      />
                    </label>
                    <label className="tunnel-field">
                      <span>{t('addonTsAuthkeyLabel')}</span>
                      <input
                        type="password"
                        value={tsAuthkey}
                        onChange={(e) => setTsAuthkey(e.target.value)}
                        placeholder={
                          snap?.config.has_ts_authkey
                            ? t('addonSecretConfigured')
                            : 'tskey-auth-...'
                        }
                      />
                    </label>
                    <label className="tunnel-check">
                      <input
                        type="checkbox"
                        checked={tsFunnel}
                        onChange={(e) => setTsFunnel(e.target.checked)}
                      />
                      <span>{t('addonTsFunnelLabel')}</span>
                    </label>
                  </>
                )}

                {item.id === 'cloudflared' && (
                  <label className="tunnel-field">
                    <span>{t('addonCfTokenLabel')}</span>
                    <input
                      type="password"
                      value={cfToken}
                      onChange={(e) => setCfToken(e.target.value)}
                      placeholder={
                        snap?.config.has_cf_tunnel_token
                          ? t('addonSecretConfigured')
                          : 'eyJhIjoi...'
                      }
                    />
                  </label>
                )}

                {item.id === 'ngrok' && (
                  <>
                    <label className="tunnel-field">
                      <span>{t('addonNgrokTokenLabel')}</span>
                      <input
                        type="password"
                        value={ngrokToken}
                        onChange={(e) => setNgrokToken(e.target.value)}
                        placeholder={
                          snap?.config.has_ngrok_authtoken
                            ? t('addonSecretConfigured')
                            : '2abc...'
                        }
                      />
                    </label>
                    <label className="tunnel-field">
                      <span>{t('addonNgrokDomainLabel')}</span>
                      <input
                        type="text"
                        value={ngrokDomain}
                        onChange={(e) => setNgrokDomain(e.target.value)}
                        placeholder="your-name.ngrok-free.app"
                      />
                    </label>
                  </>
                )}
              </div>

              <div className="tunnel-actions">
                {!isInstalled && (
                  <button
                    className="btn btn-primary"
                    disabled={isDownloading || isBusy}
                    onClick={() => void callAction(item.id, 'install')}
                  >
                    {t('addonInstallBtn')}
                  </button>
                )}

                {isInstalled && !isRunning && (
                  <button
                    className="btn btn-success"
                    disabled={isStarting || isDownloading || isBusy}
                    onClick={() => void callAction(item.id, 'start')}
                  >
                    {isStarting ? t('addonStateStarting') : t('addonStartBtn')}
                  </button>
                )}

                {isRunning && (
                  <button
                    className="btn btn-danger"
                    disabled={isBusy}
                    onClick={() => void callAction(item.id, 'stop')}
                  >
                    {t('addonStopBtn')}
                  </button>
                )}

                <button
                  className="btn"
                  disabled={isBusy}
                  onClick={() => void handleSaveConfig(item.id)}
                >
                  {savedToast === item.id ? t('addonConfigSaved') : t('addonSaveConfigBtn')}
                </button>

                {item.source === 'managed' && !isDownloading && (
                  <button
                    className="btn btn-danger"
                    disabled={isBusy}
                    onClick={() => void callAction(item.id, 'uninstall')}
                  >
                    {t('addonUninstallBtn')}
                  </button>
                )}
              </div>

              {item.recent_logs.length > 0 && (
                <div className="tunnel-logs-wrap">
                  <button
                    className="btn-xs"
                    onClick={() =>
                      setOpenLogs((prev) => ({ ...prev, [item.id]: !prev[item.id] }))
                    }
                  >
                    {t('addonLogsTitle', { count: item.recent_logs.length })}
                  </button>
                  {openLogs[item.id] && (
                    <pre className="tunnel-logs">{item.recent_logs.join('\n')}</pre>
                  )}
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
};

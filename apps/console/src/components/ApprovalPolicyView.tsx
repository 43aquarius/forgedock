import React, { useEffect, useMemo, useState } from 'react';
import { useI18n } from '../i18n';
import type { ApprovalDecision, NodeInfo, PendingApproval, PolicySummary } from '../types';

interface Props {
  nodes: NodeInfo[];
  trustedNodes: string[];
  pendingApprovals: PendingApproval[];
  onDecide: (id: string, decision: ApprovalDecision) => Promise<void>;
  onDecideAll: (decision: 'approved_once' | 'rejected') => Promise<void>;
  onToggleNodeTrust: (nodeId: string, trusted: boolean) => Promise<void>;
}

export const ApprovalPolicyView: React.FC<Props> = ({
  nodes,
  trustedNodes,
  pendingApprovals,
  onDecide,
  onDecideAll,
  onToggleNodeTrust,
}) => {
  const { t } = useI18n();
  const [policy, setPolicy] = useState<PolicySummary | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [busyNode, setBusyNode] = useState<string | null>(null);
  const [bulkBusy, setBulkBusy] = useState(false);

  useEffect(() => {
    fetch('/api/policy')
      .then((r) => r.json())
      .then((d) => setPolicy(d))
      .catch(() => {});
  }, []);

  const trustedSet = useMemo(() => new Set(trustedNodes), [trustedNodes]);

  const allDeviceRows = useMemo(() => {
    const map = new Map<string, { id: string; os?: string; arch?: string; online: boolean }>();
    for (const n of nodes) {
      map.set(n.id, { id: n.id, os: n.os, arch: n.arch, online: true });
    }
    for (const id of trustedNodes) {
      if (!map.has(id)) {
        map.set(id, { id, online: false });
      }
    }
    return Array.from(map.values()).sort((a, b) => {
      if (a.id === 'local') return -1;
      if (b.id === 'local') return 1;
      return a.id.localeCompare(b.id);
    });
  }, [nodes, trustedNodes]);

  const handleClick = async (id: string, decision: ApprovalDecision) => {
    setBusyId(id);
    try {
      await onDecide(id, decision);
    } finally {
      setBusyId(null);
    }
  };

  const handleBulk = async (decision: 'approved_once' | 'rejected') => {
    setBulkBusy(true);
    try {
      await onDecideAll(decision);
    } finally {
      setBulkBusy(false);
    }
  };

  const handleTrustToggle = async (nodeId: string, nextVal: boolean) => {
    setBusyNode(nodeId);
    try {
      await onToggleNodeTrust(nodeId, nextVal);
    } finally {
      setBusyNode(null);
    }
  };

  const hasNonGuardPending = pendingApprovals.some((a) => !a.is_sensitive_guard);

  return (
    <div className="panel">
      {/* Pending L2 Queue */}
      <section className="section-card">
        <div className="section-head">
          <h3>{t('pendingApprovalsTitle', { count: pendingApprovals.length })}</h3>
          {pendingApprovals.length > 1 && (
            <div className="toolbar-left">
              {hasNonGuardPending && (
                <button
                  className="btn btn-success"
                  disabled={bulkBusy}
                  onClick={() => handleBulk('approved_once')}
                >
                  {t('approveAllBtn')}
                </button>
              )}
              <button
                className="btn btn-danger"
                disabled={bulkBusy}
                onClick={() => handleBulk('rejected')}
              >
                {t('rejectAllBtn')}
              </button>
            </div>
          )}
        </div>

        {pendingApprovals.length === 0 ? (
          <div className="empty-box">{t('noPendingApprovals')}</div>
        ) : (
          <div className="approval-list">
            {pendingApprovals.map((a) => {
              const isGuard =
                Boolean(a.is_sensitive_guard) || a.args_summary.startsWith('[SENSITIVE GUARD:');
              return (
                <div
                  key={a.approval_id}
                  className={`approval-card ${isGuard ? 'guard-card' : ''}`}
                >
                  <div className="approval-head">
                    <span className={`badge ${isGuard ? 'badge-guard' : 'badge-warn'}`}>
                      {isGuard ? t('sensitiveGuardBadge') : t('l2Badge')}
                    </span>
                    <strong>{a.tool}</strong>
                    <span className="badge">{t('nodeMeta', { id: a.node_id })}</span>
                    <span className="muted">{t('sessionMeta', { id: a.session_id })}</span>
                  </div>
                  <pre className="approval-args">{a.args_summary}</pre>
                  <div className="approval-actions">
                    <button
                      className="btn btn-success"
                      disabled={busyId === a.approval_id}
                      onClick={() => handleClick(a.approval_id, 'approved_once')}
                    >
                      {t('approveOnceFull')}
                    </button>
                    {!isGuard && (
                      <>
                        <button
                          className="btn btn-primary"
                          disabled={busyId === a.approval_id}
                          onClick={() => handleClick(a.approval_id, 'approved_session')}
                        >
                          {t('approveSessionFull')}
                        </button>
                        <button
                          className="btn btn-trust"
                          disabled={busyId === a.approval_id}
                          onClick={() => handleClick(a.approval_id, 'approved_node')}
                        >
                          {t('approveNodeBtn')}
                        </button>
                      </>
                    )}
                    <button
                      className="btn btn-danger"
                      disabled={busyId === a.approval_id}
                      onClick={() => handleClick(a.approval_id, 'rejected')}
                    >
                      {t('rejectFull')}
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Per-Device L2 Auto-Approve Trust Matrix */}
      <section className="section-card">
        <div className="section-head">
          <div>
            <h3>{t('trustedDevicesTitle')}</h3>
            <p className="section-desc">{t('trustedDevicesHint')}</p>
          </div>
        </div>
        <div className="trust-grid">
          {allDeviceRows.map((d) => {
            const trusted = trustedSet.has(d.id);
            const busy = busyNode === d.id;
            return (
              <div key={d.id} className={`trust-card ${trusted ? 'is-trusted' : ''}`}>
                <div className="trust-card-info">
                  <div className="trust-card-title">
                    <span className={`status-dot ${d.online ? 'online' : 'offline'}`} />
                    <strong>{d.id}</strong>
                    {d.os && (
                      <span className="badge">
                        {d.os}/{d.arch}
                      </span>
                    )}
                    {!d.online && <span className="badge">{t('offlineTag')}</span>}
                  </div>
                  <span className={`trust-state-label ${trusted ? 'on' : 'off'}`}>
                    {trusted ? t('trustOnLabel') : t('trustOffLabel')}
                  </span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={trusted}
                  disabled={busy}
                  className={`switch-pill ${trusted ? 'on' : ''}`}
                  title={t('trustToggleTitle')}
                  onClick={() => handleTrustToggle(d.id, !trusted)}
                >
                  <span className="switch-thumb" />
                </button>
              </div>
            );
          })}
        </div>
      </section>

      {/* Active Policy Summary */}
      {policy && (
        <section className="section-card policy-section">
          <h3>{t('activePolicyTitle')}</h3>
          <div className="policy-grid">
            <div className="policy-card">
              <div className="policy-tier tier-l0">{t('tierL0')}</div>
              <div className="tag-list">
                {policy.l0_auto_allow.map((tool) => (
                  <span key={tool} className="tag">
                    {tool}
                  </span>
                ))}
              </div>
            </div>

            <div className="policy-card">
              <div className="policy-tier tier-l1">{t('tierL1')}</div>
              <div className="tag-list">
                {policy.l1_audited.map((tool) => (
                  <span key={tool} className="tag">
                    {tool}
                  </span>
                ))}
              </div>
            </div>

            <div className="policy-card policy-card-wide">
              <div className="policy-tier tier-l2">{t('tierL2')}</div>
              <div className="tag-list" style={{ marginBottom: 10 }}>
                {policy.l2_hitl_approval.tools.map((tool) => (
                  <span key={tool} className="tag tag-danger">
                    {tool}
                  </span>
                ))}
              </div>
              <div className="muted" style={{ marginBottom: 6 }}>
                {t('shellRegexLabel')}
              </div>
              <ul className="regex-list">
                {policy.l2_hitl_approval.shell_regex_patterns.map((p) => (
                  <li key={p}>
                    <code>{p}</code>
                  </li>
                ))}
              </ul>
            </div>
          </div>
        </section>
      )}
    </div>
  );
};

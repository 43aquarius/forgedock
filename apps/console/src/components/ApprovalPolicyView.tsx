import React, { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { PendingApproval, PolicySummary } from '../types';

interface Props {
  pendingApprovals: PendingApproval[];
  onDecide: (id: string, decision: 'approved_once' | 'approved_session' | 'rejected') => Promise<void>;
}

export const ApprovalPolicyView: React.FC<Props> = ({ pendingApprovals, onDecide }) => {
  const { t } = useI18n();
  const [policy, setPolicy] = useState<PolicySummary | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);

  useEffect(() => {
    fetch('/api/policy')
      .then((r) => r.json())
      .then((d) => setPolicy(d))
      .catch(() => {});
  }, []);

  const handleClick = async (
    id: string,
    decision: 'approved_once' | 'approved_session' | 'rejected'
  ) => {
    setBusyId(id);
    try {
      await onDecide(id, decision);
    } finally {
      setBusyId(null);
    }
  };

  return (
    <div className="panel">
      <h3>{t('pendingApprovalsTitle', { count: pendingApprovals.length })}</h3>
      {pendingApprovals.length === 0 ? (
        <div className="empty-box">{t('noPendingApprovals')}</div>
      ) : (
        <div className="approval-list">
          {pendingApprovals.map((a) => (
            <div key={a.approval_id} className="approval-card">
              <div className="approval-head">
                <span className="badge badge-warn">{t('l2Badge')}</span>
                <strong>{a.tool}</strong>
                <span className="muted">{t('nodeMeta', { id: a.node_id })}</span>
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
                <button
                  className="btn btn-primary"
                  disabled={busyId === a.approval_id}
                  onClick={() => handleClick(a.approval_id, 'approved_session')}
                >
                  {t('approveSessionFull')}
                </button>
                <button
                  className="btn btn-danger"
                  disabled={busyId === a.approval_id}
                  onClick={() => handleClick(a.approval_id, 'rejected')}
                >
                  {t('rejectFull')}
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {policy && (
        <div className="policy-section">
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
        </div>
      )}
    </div>
  );
};

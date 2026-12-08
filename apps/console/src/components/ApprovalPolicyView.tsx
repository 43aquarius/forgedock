import React, { useEffect, useState } from 'react';
import type { PendingApproval, PolicySummary } from '../types';

interface Props {
  pendingApprovals: PendingApproval[];
  onDecide: (id: string, decision: 'approved_once' | 'approved_session' | 'rejected') => Promise<void>;
}

export const ApprovalPolicyView: React.FC<Props> = ({ pendingApprovals, onDecide }) => {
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
      <h3>Pending L2 Human Approvals ({pendingApprovals.length})</h3>
      {pendingApprovals.length === 0 ? (
        <div className="empty-box">No pending L2 approvals. High-risk commands will pause here.</div>
      ) : (
        <div className="approval-list">
          {pendingApprovals.map((a) => (
            <div key={a.approval_id} className="approval-card">
              <div className="approval-head">
                <span className="badge badge-warn">L2 APPROVAL REQUIRED</span>
                <strong>{a.tool}</strong>
                <span className="muted">node: {a.node_id}</span>
                <span className="muted">session: {a.session_id}</span>
              </div>
              <pre className="approval-args">{a.args_summary}</pre>
              <div className="approval-actions">
                <button
                  className="btn btn-success"
                  disabled={busyId === a.approval_id}
                  onClick={() => handleClick(a.approval_id, 'approved_once')}
                >
                  批准一次 (Approve Once)
                </button>
                <button
                  className="btn btn-primary"
                  disabled={busyId === a.approval_id}
                  onClick={() => handleClick(a.approval_id, 'approved_session')}
                >
                  本会话放行 (Allow Session)
                </button>
                <button
                  className="btn btn-danger"
                  disabled={busyId === a.approval_id}
                  onClick={() => handleClick(a.approval_id, 'rejected')}
                >
                  拒绝 (Reject)
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {policy && (
        <div className="policy-section">
          <h3>Active Zero-Trust Policy Rules</h3>
          <div className="policy-grid">
            <div className="policy-card">
              <div className="policy-tier tier-l0">L0 — Auto Allow (Read-Only)</div>
              <div className="tag-list">
                {policy.l0_auto_allow.map((t) => (
                  <span key={t} className="tag">
                    {t}
                  </span>
                ))}
              </div>
            </div>

            <div className="policy-card">
              <div className="policy-tier tier-l1">L1 — Allow + Real-Time Audit</div>
              <div className="tag-list">
                {policy.l1_audited.map((t) => (
                  <span key={t} className="tag">
                    {t}
                  </span>
                ))}
              </div>
            </div>

            <div className="policy-card policy-card-wide">
              <div className="policy-tier tier-l2">L2 — Mandatory HITL Approval</div>
              <div className="tag-list" style={{ marginBottom: 10 }}>
                {policy.l2_hitl_approval.tools.map((t) => (
                  <span key={t} className="tag tag-danger">
                    {t}
                  </span>
                ))}
              </div>
              <div className="muted" style={{ marginBottom: 6 }}>
                High-risk shell regex patterns:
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

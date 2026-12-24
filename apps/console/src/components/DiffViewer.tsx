import React, { useEffect, useState } from 'react';
import { useI18n } from '../i18n';
import type { NodeInfo } from '../types';

interface DiffRow {
  leftNum: number | null;
  leftText: string;
  leftType: 'ctx' | 'del' | 'empty' | 'hunk';
  rightNum: number | null;
  rightText: string;
  rightType: 'ctx' | 'add' | 'empty' | 'hunk';
}

interface DiffFile {
  path: string;
  rows: DiffRow[];
  adds: number;
  dels: number;
}

function parseUnifiedDiff(raw: string): DiffFile[] {
  const files: DiffFile[] = [];
  const sections = raw.split(/^diff --git /m).slice(1);

  for (const sec of sections) {
    const lines = sec.split('\n');
    const header = lines[0] || '';
    const m = header.match(/b\/(.+)$/);
    const path = m ? m[1] : header.trim();

    const rows: DiffRow[] = [];
    let leftLine = 0;
    let rightLine = 0;
    let adds = 0;
    let dels = 0;

    let i = 1;
    while (i < lines.length) {
      const line = lines[i];
      if (line.startsWith('@@')) {
        const hm = line.match(/@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/);
        if (hm) {
          leftLine = parseInt(hm[1], 10);
          rightLine = parseInt(hm[2], 10);
        }
        rows.push({
          leftNum: null,
          leftText: line,
          leftType: 'hunk',
          rightNum: null,
          rightText: line,
          rightType: 'hunk',
        });
        i++;
      } else if (
        line.startsWith('index ') ||
        line.startsWith('--- ') ||
        line.startsWith('+++ ') ||
        line.startsWith('new file') ||
        line.startsWith('deleted file')
      ) {
        i++;
      } else if (line.startsWith('-') || line.startsWith('+')) {
        const delBuf: Array<{ num: number; text: string }> = [];
        const addBuf: Array<{ num: number; text: string }> = [];
        while (i < lines.length && lines[i].startsWith('-')) {
          delBuf.push({ num: leftLine++, text: lines[i].slice(1) });
          dels++;
          i++;
        }
        while (i < lines.length && lines[i].startsWith('+')) {
          addBuf.push({ num: rightLine++, text: lines[i].slice(1) });
          adds++;
          i++;
        }
        const maxLen = Math.max(delBuf.length, addBuf.length);
        for (let k = 0; k < maxLen; k++) {
          const d = delBuf[k];
          const a = addBuf[k];
          rows.push({
            leftNum: d ? d.num : null,
            leftText: d ? d.text : '',
            leftType: d ? 'del' : 'empty',
            rightNum: a ? a.num : null,
            rightText: a ? a.text : '',
            rightType: a ? 'add' : 'empty',
          });
        }
      } else if (line.startsWith(' ')) {
        rows.push({
          leftNum: leftLine++,
          leftText: line.slice(1),
          leftType: 'ctx',
          rightNum: rightLine++,
          rightText: line.slice(1),
          rightType: 'ctx',
        });
        i++;
      } else {
        i++;
      }
    }

    files.push({ path, rows, adds, dels });
  }
  return files;
}

interface DiffViewerProps {
  nodes: NodeInfo[];
}

export const DiffViewer: React.FC<DiffViewerProps> = ({ nodes }) => {
  const { t } = useI18n();
  const [selectedNode, setSelectedNode] = useState<string>('local');
  const [staged, setStaged] = useState(false);
  const [rawDiff, setRawDiff] = useState('');
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedFile, setSelectedFile] = useState<string | null>(null);

  const fetchDiff = async (nodeId: string, isStaged: boolean) => {
    setLoading(true);
    setError(null);
    try {
      const res = await fetch(
        `/api/git/diff?staged=${isStaged}&node=${encodeURIComponent(nodeId)}`
      );
      const data = await res.json();
      if (data.error) {
        setError(data.error);
        setRawDiff('');
      } else {
        setRawDiff(data.diff || '');
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    fetchDiff(selectedNode, staged);
  }, [selectedNode, staged]);

  const files = parseUnifiedDiff(rawDiff);
  const activeFile = files.find((f) => f.path === selectedFile) || files[0] || null;
  const nodeOptions =
    nodes.length > 0 ? nodes : [{ id: 'local', os: '', arch: '', status: 'online' }];

  return (
    <div className="panel">
      <div className="panel-toolbar">
        <div className="toolbar-left">
          <select
            className="select-input"
            value={selectedNode}
            onChange={(e) => {
              setSelectedNode(e.target.value);
              setSelectedFile(null);
            }}
          >
            {nodeOptions.map((n) => (
              <option key={n.id} value={n.id}>
                {t('nodePrefix', { id: n.id })} {n.os ? `(${n.os})` : ''}
              </option>
            ))}
          </select>
          <button
            className={`btn ${!staged ? 'btn-primary' : ''}`}
            onClick={() => setStaged(false)}
          >
            {t('workingTreeUnstaged')}
          </button>
          <button
            className={`btn ${staged ? 'btn-primary' : ''}`}
            onClick={() => setStaged(true)}
          >
            {t('stagedChanges')}
          </button>
        </div>
        <button
          className="btn"
          onClick={() => fetchDiff(selectedNode, staged)}
          disabled={loading}
        >
          {loading ? t('refreshing') : t('refreshDiff')}
        </button>
      </div>

      {error && <div className="alert alert-error">{error}</div>}

      {files.length === 0 ? (
        <div className="empty-box">
          {rawDiff.trim() ? (
            <pre className="raw-status">{rawDiff}</pre>
          ) : (
            <span>
              {t('workspaceClean', {
                node: selectedNode,
                scope: staged ? t('scopeStaged') : t('scopeUnstaged'),
              })}
            </span>
          )}
        </div>
      ) : (
        <div className="diff-layout">
          <aside className="diff-file-list">
            {files.map((f) => (
              <div
                key={f.path}
                className={`diff-file-item ${activeFile?.path === f.path ? 'active' : ''}`}
                onClick={() => setSelectedFile(f.path)}
              >
                <span className="diff-file-name" title={f.path}>
                  {f.path}
                </span>
                <span className="diff-stats">
                  <span className="stat-add">+{f.adds}</span>
                  <span className="stat-del">-{f.dels}</span>
                </span>
              </div>
            ))}
          </aside>

          <div className="diff-table-wrap">
            {activeFile && (
              <table className="diff-table">
                <thead>
                  <tr>
                    <th className="ln-col">{t('diffOldCol')}</th>
                    <th className="code-col">
                      {t('diffBeforeCol', { node: selectedNode, path: activeFile.path })}
                    </th>
                    <th className="ln-col">{t('diffNewCol')}</th>
                    <th className="code-col">{t('diffAfterCol')}</th>
                  </tr>
                </thead>
                <tbody>
                  {activeFile.rows.map((r, idx) => (
                    <tr key={idx} className={r.leftType === 'hunk' ? 'row-hunk' : ''}>
                      <td className={`ln-cell cell-${r.leftType}`}>{r.leftNum ?? ''}</td>
                      <td className={`code-cell cell-${r.leftType}`}>
                        <code>{r.leftText}</code>
                      </td>
                      <td className={`ln-cell cell-${r.rightType}`}>{r.rightNum ?? ''}</td>
                      <td className={`code-cell cell-${r.rightType}`}>
                        <code>{r.rightText}</code>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </div>
      )}
    </div>
  );
};

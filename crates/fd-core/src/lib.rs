use anyhow::{bail, Context, Result};
use fd_protocol::RiskLevel;
use regex::Regex;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub fn resolve_safe_path(workspace_root: &Path, rel_path: &str) -> Result<PathBuf> {
    let root = workspace_root
        .canonicalize()
        .with_context(|| format!("Invalid workspace root: {}", workspace_root.display()))?;
    let candidate = root.join(rel_path);

    let resolved = if candidate.exists() {
        candidate.canonicalize()?
    } else {
        let parent = candidate
            .parent()
            .context("Target path has no parent directory")?
            .canonicalize()?;
        let file_name = candidate.file_name().context("Missing file name")?;
        parent.join(file_name)
    };

    if !resolved.starts_with(&root) {
        bail!("Security violation: path '{}' escapes workspace root", rel_path);
    }
    Ok(resolved)
}

pub struct PolicyEngine {
    l2_patterns: Vec<Regex>,
}

impl Default for PolicyEngine {
    fn default() -> Self {
        let patterns = [
            r"(?i)\brm\s+-[a-z]*r[a-z]*f",
            r"(?i)\bgit\s+push\s+.*(--force|-f)",
            r"(?i)\bgit\s+reset\s+--hard",
            r"(?i)\b(mkfs|dd|shutdown|reboot|format)\b",
            r"(?i)(curl|wget).*\|\s*(sh|bash|pwsh|powershell)",
            r"(?i)\bdocker\s+(rm|rmi|system\s+prune)",
        ];
        Self {
            l2_patterns: patterns.into_iter().map(|p| Regex::new(p).unwrap()).collect(),
        }
    }
}

impl PolicyEngine {
    pub fn evaluate(&self, tool: &str, args: &Value) -> RiskLevel {
        match tool {
            "fs_read"
            | "git_status_diff"
            | "job_poll"
            | "artifact_read"
            | "cluster_list_nodes"
            | "skill_list"
            | "skill_load"
            | "ops_sys_info"
            | "ops_docker_ps"
            | "ops_docker_logs" => RiskLevel::L0,
            "fs_patch" | "job_kill" | "browser_navigate_snapshot" => RiskLevel::L1,
            "ops_docker_action" => {
                match args.get("action").and_then(|v| v.as_str()).unwrap_or("") {
                    "start" | "restart" => RiskLevel::L1,
                    _ => RiskLevel::L2,
                }
            }
            "shell_exec" => {
                let cmd = args.get("command").and_then(|v| v.as_str()).unwrap_or("");
                if self.l2_patterns.iter().any(|re| re.is_match(cmd)) {
                    RiskLevel::L2
                } else {
                    RiskLevel::L1
                }
            }
            t if t.starts_with("mcp__") => RiskLevel::L1,
            _ => RiskLevel::L2,
        }
    }

    pub fn rules_summary(&self) -> Value {
        json!({
            "l0_auto_allow": [
                "fs_read", "git_status_diff", "job_poll", "artifact_read",
                "cluster_list_nodes", "skill_list", "skill_load",
                "ops_sys_info", "ops_docker_ps", "ops_docker_logs"
            ],
            "l1_audited": [
                "fs_patch", "job_kill", "browser_navigate_snapshot",
                "shell_exec (safe commands)", "ops_docker_action (start/restart)",
                "mcp__* (upstream tools)"
            ],
            "l2_hitl_approval": {
                "tools": ["ops_docker_action (stop/remove)", "unknown tools"],
                "shell_regex_patterns": self.l2_patterns.iter().map(|r| r.as_str()).collect::<Vec<_>>()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_evaluates_ops_and_shell_risks() {
        let engine = PolicyEngine::default();
        assert_eq!(engine.evaluate("ops_sys_info", &json!({})), RiskLevel::L0);
        assert_eq!(engine.evaluate("ops_docker_ps", &json!({})), RiskLevel::L0);
        assert_eq!(
            engine.evaluate("ops_docker_action", &json!({"action": "restart"})),
            RiskLevel::L1
        );
        assert_eq!(
            engine.evaluate("ops_docker_action", &json!({"action": "remove"})),
            RiskLevel::L2
        );
        assert_eq!(
            engine.evaluate("shell_exec", &json!({"command": "rm -rf /tmp/foo"})),
            RiskLevel::L2
        );
    }
}

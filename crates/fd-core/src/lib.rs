pub mod vision;

use anyhow::{bail, Context, Result};
use fd_protocol::RiskLevel;
use regex::Regex;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// Constant-time byte slice comparison to prevent timing side-channel leaks on bearer tokens.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = (a.len() != b.len()) as u8;
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    diff == 0
}

/// Resolve a relative path strictly inside `workspace_root`.
///
/// Rejects parent traversal (`..`), absolute/prefix paths, symlink escapes, and dangling symlinks.
/// Works even when multiple intermediate parent directories do not exist yet, by canonicalizing
/// the deepest existing ancestor first and verifying it stays within `workspace_root`.
pub fn resolve_safe_path(workspace_root: &Path, rel_path: &str) -> Result<PathBuf> {
    let root = workspace_root
        .canonicalize()
        .with_context(|| format!("Invalid workspace root: {}", workspace_root.display()))?;

    let rel = Path::new(rel_path);
    if rel.is_absolute()
        || rel.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        bail!(
            "Security violation: path '{}' escapes workspace root",
            rel_path
        );
    }

    let candidate = root.join(rel);

    // If the target path entry itself exists (including dangling symlinks), canonicalize it directly.
    let resolved = if std::fs::symlink_metadata(&candidate).is_ok() {
        candidate.canonicalize().with_context(|| {
            format!(
                "Security violation: path '{}' cannot be canonicalized (dangling symlink?)",
                rel_path
            )
        })?
    } else {
        // Walk up to the deepest existing ancestor (checking symlink_metadata so symlinks are caught).
        let mut missing_tail = Vec::new();
        let mut cursor = candidate.as_path();
        let existing_ancestor = loop {
            if std::fs::symlink_metadata(cursor).is_ok() {
                break cursor.canonicalize().with_context(|| {
                    format!(
                        "Security violation: ancestor of '{}' cannot be canonicalized",
                        rel_path
                    )
                })?;
            }
            let name = cursor
                .file_name()
                .context("Target path has no valid file name")?;
            missing_tail.push(name.to_os_string());
            cursor = cursor
                .parent()
                .context("Target path has no existing parent directory")?;
        };

        if !existing_ancestor.starts_with(&root) {
            bail!(
                "Security violation: path '{}' escapes workspace root via symlink",
                rel_path
            );
        }

        let mut out = existing_ancestor;
        for seg in missing_tail.into_iter().rev() {
            out.push(seg);
        }
        out
    };

    if !resolved.starts_with(&root) {
        bail!(
            "Security violation: path '{}' escapes workspace root",
            rel_path
        );
    }
    Ok(resolved)
}

struct RedactionRules {
    pem_private_key: Regex,
    aws_access_key: Regex,
    github_token: Regex,
    openai_anthropic_key: Regex,
    slack_token: Regex,
    auth_header: Regex,
    signed_url_query: Regex,
    cloud_conn_secret: Regex,
    kv_secret: Regex,
}

fn redaction_rules() -> &'static RedactionRules {
    static RULES: OnceLock<RedactionRules> = OnceLock::new();
    RULES.get_or_init(|| RedactionRules {
        pem_private_key: Regex::new(
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
        )
        .unwrap(),
        aws_access_key: Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b").unwrap(),
        github_token: Regex::new(r"\b(?:gh[pousr]_[A-Za-z0-9_]{20,}|github_pat_[A-Za-z0-9_]{20,})\b")
            .unwrap(),
        openai_anthropic_key: Regex::new(r"\bsk-(?:proj-|ant-[A-Za-z0-9]+-)?[A-Za-z0-9_-]{20,}\b")
            .unwrap(),
        slack_token: Regex::new(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b").unwrap(),
        auth_header: Regex::new(
            r"(?i)(\bAuthorization\s*:\s*(?:Bearer|Basic|Token|ApiKey|OAuth|Digest|Hawk|AWS4-HMAC-SHA256|SCRAM-SHA-(?:256|512))\s+)([^\r\n,;\x22']+)",
        )
        .unwrap(),
        signed_url_query: Regex::new(
            r"(?i)([?&](?:key|api[_-]?key|token|access[_-]?token|sig|signature|auth|x-amz-signature|x-amz-security-token|x-amz-credential|x-goog-signature|x-goog-credential|secret)=)([^&#\s\x22']+)",
        )
        .unwrap(),
        cloud_conn_secret: Regex::new(
            r"(?i)(\b(?:AccountKey|SharedAccessKey|SharedAccessSignature)=)([^;\s\x22']+)",
        )
        .unwrap(),
        kv_secret: Regex::new(
            r#"(?i)((?:^|[\s,{])["']?[A-Z0-9_.-]*(?:API_KEY|SECRET_KEY|ACCESS_TOKEN|PRIVATE_KEY|AUTH_TOKEN|BEARER_TOKEN|CLIENT_SECRET|DB_PASSWORD|PASSWORD)["']?\s*[:=]\s*["']?)([^\s"',}]{8,})(["']?)"#,
        )
        .unwrap(),
    })
}

/// Linear-time URL userinfo scrubber (modeled after Freefall's `redact.py`):
/// replaces `scheme://user:pass@host` with `scheme://[REDACTED]@host` without regex backtracking.
fn scrub_url_userinfo(input: &str) -> String {
    if !input.contains("://") || !input.contains('@') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(scheme_pos) = rest.find("://") {
        let after_scheme = scheme_pos + 3;
        out.push_str(&rest[..after_scheme]);
        let tail = &rest[after_scheme..];
        let auth_end = tail
            .find(|c: char| matches!(c, '/' | '?' | '#' | ' ' | '\t' | '\n' | '\r' | '"' | '\'' | '>' | ')'))
            .unwrap_or(tail.len());
        let authority = &tail[..auth_end];
        if let Some(at_pos) = authority.rfind('@') {
            if at_pos > 0 && !authority[..at_pos].starts_with("[REDACTED") {
                out.push_str("[REDACTED]@");
                out.push_str(&authority[at_pos + 1..]);
            } else {
                out.push_str(authority);
            }
        } else {
            out.push_str(authority);
        }
        rest = &tail[auth_end..];
    }
    out.push_str(rest);
    out
}

/// Scrub live process environment variable values whose names look like secrets (`_API_KEY`, `_KEY`, `_TOKEN`, `_SECRET`).
fn scrub_runtime_env_secrets(mut text: String) -> String {
    let mut secrets: Vec<String> = std::env::vars()
        .filter_map(|(k, v)| {
            let ku = k.to_ascii_uppercase();
            let is_secret_name = ku.ends_with("_API_KEY")
                || ku.ends_with("_KEY")
                || ku.ends_with("_TOKEN")
                || ku.ends_with("_SECRET");
            if is_secret_name && v.len() >= 8 && !v.starts_with("[REDACTED") {
                Some(v)
            } else {
                None
            }
        })
        .collect();
    // Replace longer secrets first to avoid partial prefix masking.
    secrets.sort_by(|a, b| b.len().cmp(&a.len()));
    secrets.dedup();
    for secret in secrets {
        if text.contains(&secret) {
            text = text.replace(&secret, "[REDACTED:ENV_SECRET]");
        }
    }
    text
}

/// Mask common credentials, private keys, URL credentials, signed URLs, auth headers, live env
/// secrets, and `.env`-style secret assignments before returning tool outputs to an LLM or
/// persisting them into artifact storage.
pub fn redact_secrets(input: &str) -> String {
    let rules = redaction_rules();
    let s = rules
        .pem_private_key
        .replace_all(input, "[REDACTED:PRIVATE_KEY]");
    let s = scrub_url_userinfo(&s);
    let s = rules
        .signed_url_query
        .replace_all(&s, "${1}[REDACTED]");
    let s = rules
        .auth_header
        .replace_all(&s, "${1}[REDACTED]");
    let s = rules
        .cloud_conn_secret
        .replace_all(&s, "${1}[REDACTED]");
    let s = rules
        .aws_access_key
        .replace_all(&s, "[REDACTED:AWS_ACCESS_KEY]");
    let s = rules
        .github_token
        .replace_all(&s, "[REDACTED:GITHUB_TOKEN]");
    let s = rules
        .openai_anthropic_key
        .replace_all(&s, "[REDACTED:API_KEY]");
    let s = rules.slack_token.replace_all(&s, "[REDACTED:SLACK_TOKEN]");
    let s = rules.kv_secret.replace_all(&s, |caps: &regex::Captures| {
        let val = &caps[2];
        if val.starts_with("[REDACTED") || val.chars().all(|c| c == '*' || c == 'x' || c == 'X') {
            caps[0].to_string()
        } else {
            format!("{}[REDACTED]{}", &caps[1], &caps[3])
        }
    });
    scrub_runtime_env_secrets(s.into_owned())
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
            l2_patterns: patterns
                .into_iter()
                .map(|p| Regex::new(p).unwrap())
                .collect(),
        }
    }
}

impl PolicyEngine {
    pub fn evaluate(&self, tool: &str, args: &Value) -> RiskLevel {
        match tool {
            "fs_read"
            | "fs_glob"
            | "fs_grep"
            | "git_status_diff"
            | "job_poll"
            | "artifact_read"
            | "cluster_list_nodes"
            | "skill_list"
            | "skill_load"
            | "ops_sys_info"
            | "ops_docker_ps"
            | "ops_docker_logs"
            | "pc_screenshot"
            | "pc_window_list"
            | "desktop_snapshot"
            | "desktop_find"
            | "desktop_screenshot"
            | "desktop_wait_for"
            | "desktop_list_windows"
            | "desktop_list_apps" => RiskLevel::L0,
            "pc_clipboard" => {
                match args.get("action").and_then(|v| v.as_str()).unwrap_or("read") {
                    "read" => RiskLevel::L0,
                    _ => RiskLevel::L1,
                }
            }
            "fs_write"
            | "fs_patch"
            | "job_kill"
            | "browser_navigate_snapshot"
            | "pc_open"
            | "pc_notify"
            | "desktop_click"
            | "desktop_type"
            | "desktop_press"
            | "desktop_click_at"
            | "desktop_scroll_at"
            | "desktop_drag"
            | "desktop_input_paste"
            | "desktop_batch"
            | "desktop_focus_window" => RiskLevel::L1,
            "fs_delete"
            | "pc_process_kill"
            | "desktop_close_app"
            | "mcp__agent_desktop__close_app"
            | "mcp__agent_desktop__desktop_close_app" => RiskLevel::L2,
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
                "fs_read", "fs_glob", "fs_grep", "git_status_diff", "job_poll",
                "artifact_read", "cluster_list_nodes", "skill_list", "skill_load",
                "ops_sys_info", "ops_docker_ps", "ops_docker_logs",
                "pc_screenshot", "pc_window_list", "pc_clipboard (read)",
                "desktop_snapshot", "desktop_find", "desktop_screenshot", "desktop_wait_for",
                "desktop_list_windows", "desktop_list_apps"
            ],
            "l1_audited": [
                "fs_write", "fs_patch", "job_kill", "browser_navigate_snapshot",
                "pc_clipboard (write)", "pc_open", "pc_notify",
                "desktop_click", "desktop_type", "desktop_press", "desktop_focus_window",
                "desktop_click_at", "desktop_scroll_at", "desktop_drag",
                "desktop_input_paste", "desktop_batch",
                "shell_exec (safe commands)", "ops_docker_action (start/restart)",
                "mcp__* (upstream tools)"
            ],
            "l2_hitl_approval": {
                "tools": [
                    "fs_delete", "pc_process_kill", "desktop_close_app",
                    "mcp__agent_desktop__close_app",
                    "ops_docker_action (stop/remove)", "unknown tools"
                ],
                "shell_regex_patterns": self.l2_patterns.iter().map(|r| r.as_str()).collect::<Vec<_>>()
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fd_core_{}_{}",
            tag,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn policy_evaluates_dev_ops_pc_desktop_and_shell_risks() {
        let engine = PolicyEngine::default();
        assert_eq!(engine.evaluate("fs_glob", &json!({})), RiskLevel::L0);
        assert_eq!(engine.evaluate("fs_grep", &json!({})), RiskLevel::L0);
        assert_eq!(engine.evaluate("fs_write", &json!({})), RiskLevel::L1);
        assert_eq!(engine.evaluate("fs_delete", &json!({})), RiskLevel::L2);
        assert_eq!(engine.evaluate("pc_screenshot", &json!({})), RiskLevel::L0);
        assert_eq!(
            engine.evaluate("pc_clipboard", &json!({"action": "read"})),
            RiskLevel::L0
        );
        assert_eq!(
            engine.evaluate("pc_clipboard", &json!({"action": "write"})),
            RiskLevel::L1
        );
        assert_eq!(
            engine.evaluate("pc_process_kill", &json!({"pid": 123})),
            RiskLevel::L2
        );
        assert_eq!(
            engine.evaluate("desktop_snapshot", &json!({})),
            RiskLevel::L0
        );
        assert_eq!(engine.evaluate("desktop_find", &json!({})), RiskLevel::L0);
        assert_eq!(
            engine.evaluate("desktop_screenshot", &json!({})),
            RiskLevel::L0
        );
        assert_eq!(
            engine.evaluate("desktop_wait_for", &json!({})),
            RiskLevel::L0
        );
        assert_eq!(engine.evaluate("desktop_click", &json!({})), RiskLevel::L1);
        assert_eq!(
            engine.evaluate("desktop_click_at", &json!({})),
            RiskLevel::L1
        );
        assert_eq!(
            engine.evaluate("desktop_scroll_at", &json!({})),
            RiskLevel::L1
        );
        assert_eq!(engine.evaluate("desktop_drag", &json!({})), RiskLevel::L1);
        assert_eq!(
            engine.evaluate("desktop_input_paste", &json!({})),
            RiskLevel::L1
        );
        assert_eq!(engine.evaluate("desktop_batch", &json!({})), RiskLevel::L1);
        assert_eq!(
            engine.evaluate("desktop_close_app", &json!({})),
            RiskLevel::L2
        );
        assert_eq!(
            engine.evaluate("mcp__agent_desktop__close_app", &json!({})),
            RiskLevel::L2
        );
        assert_eq!(
            engine.evaluate("mcp__agent_desktop__snapshot", &json!({})),
            RiskLevel::L1
        );
        assert_eq!(engine.evaluate("ops_sys_info", &json!({})), RiskLevel::L0);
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
        assert_eq!(engine.evaluate("unknown_tool", &json!({})), RiskLevel::L2);
    }

    #[test]
    fn resolve_safe_path_rejects_traversal_and_absolute_paths() {
        let ws = temp_workspace("traversal");
        assert!(resolve_safe_path(&ws, "../escape.txt").is_err());
        assert!(resolve_safe_path(&ws, "a/../../escape.txt").is_err());
        assert!(resolve_safe_path(&ws, "/etc/passwd").is_err());
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[test]
    fn resolve_safe_path_allows_multi_level_new_parents() {
        let ws = temp_workspace("nested_new");
        let resolved = resolve_safe_path(&ws, "new_a/new_b/file.rs").unwrap();
        let canon_ws = ws.canonicalize().unwrap();
        assert_eq!(resolved, canon_ws.join("new_a/new_b/file.rs"));
        let _ = std::fs::remove_dir_all(&ws);
    }

    #[cfg(unix)]
    #[test]
    fn resolve_safe_path_blocks_symlink_dir_and_dangling_symlink_escapes() {
        use std::os::unix::fs::symlink;

        let ws = temp_workspace("symlink_ws");
        let outside = temp_workspace("symlink_out");

        symlink(&outside, ws.join("escape_dir")).unwrap();
        assert!(resolve_safe_path(&ws, "escape_dir/new_sub/pwn.txt").is_err());

        symlink(outside.join("does_not_exist.txt"), ws.join("dangling.txt")).unwrap();
        assert!(resolve_safe_path(&ws, "dangling.txt").is_err());

        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&outside);
    }

    #[test]
    fn constant_time_eq_handles_equal_and_different_inputs() {
        assert!(constant_time_eq(b"secret-token-123", b"secret-token-123"));
        assert!(!constant_time_eq(b"secret-token-123", b"secret-token-124"));
        assert!(!constant_time_eq(b"short", b"longer-token"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn redact_secrets_masks_keys_tokens_and_env_values() {
        let sample = concat!(
            "NORMAL_VAR=hello_world\n",
            "OPENAI_API_KEY=sk-proj-1234567890abcdefghijklmnop\n",
            "AWS_KEY=AKIAIOSFODNN7EXAMPLE\n",
            "GH=ghp_1234567890abcdefghijklmnop123456\n",
            "DB_PASSWORD=\"superSecretPass99\"\n",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEpAIBAAKCAQEA...\n-----END RSA PRIVATE KEY-----\n"
        );
        let redacted = redact_secrets(sample);
        assert!(redacted.contains("NORMAL_VAR=hello_world"));
        assert!(redacted.contains("[REDACTED:API_KEY]"));
        assert!(redacted.contains("[REDACTED:AWS_ACCESS_KEY]"));
        assert!(redacted.contains("[REDACTED:GITHUB_TOKEN]"));
        assert!(redacted.contains("DB_PASSWORD=\"[REDACTED]\""));
        assert!(redacted.contains("[REDACTED:PRIVATE_KEY]"));
        assert!(!redacted.contains("superSecretPass99"));
        assert!(!redacted.contains("MIIEpAIBAAKCAQEA"));
    }

    #[test]
    fn redact_secrets_scrubs_urls_headers_signed_queries_and_live_env() {
        std::env::set_var("FORGEDOCK_TEST_LIVE_SECRET", "LiveEnvSecretValue987654");
        let sample = concat!(
            "postgres://admin:S3cr3tP@ss@db.internal:5432/prod\n",
            "https://storage.example.com/file?X-Amz-Signature=deadbeef123456&key=mysecretkey99&ok=1\n",
            "Authorization: Bearer eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.payload.sig\n",
            "AccountKey=Base64AzureStorageKey==;EndpointSuffix=core.windows.net\n",
            "leaked=LiveEnvSecretValue987654\n"
        );
        let redacted = redact_secrets(sample);
        std::env::remove_var("FORGEDOCK_TEST_LIVE_SECRET");

        assert!(redacted.contains("postgres://[REDACTED]@db.internal:5432/prod"));
        assert!(!redacted.contains("S3cr3tP@ss"));
        assert!(redacted.contains("X-Amz-Signature=[REDACTED]"));
        assert!(redacted.contains("key=[REDACTED]"));
        assert!(redacted.contains("&ok=1"));
        assert!(redacted.contains("Authorization: Bearer [REDACTED]"));
        assert!(redacted.contains("AccountKey=[REDACTED];EndpointSuffix=core.windows.net"));
        assert!(redacted.contains("leaked=[REDACTED:ENV_SECRET]"));
        assert!(!redacted.contains("LiveEnvSecretValue987654"));
    }
}

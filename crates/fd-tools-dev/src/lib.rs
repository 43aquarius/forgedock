pub mod job;

use anyhow::{bail, Context, Result};
use fd_core::resolve_safe_path;
use serde_json::Value;
use std::path::Path;
use tokio::process::Command;

pub async fn exec_fs_read(root: &Path, args: &Value) -> Result<String> {
    let rel = args["path"].as_str().context("missing 'path'")?;
    let path = resolve_safe_path(root, rel)?;
    let content = tokio::fs::read_to_string(&path).await?;

    let start = args.get("start_line").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
    let end = args.get("end_line").and_then(|v| v.as_u64()).unwrap_or(usize::MAX as u64) as usize;

    let out = content
        .lines()
        .enumerate()
        .filter(|(i, _)| *i + 1 >= start && *i + 1 <= end)
        .map(|(i, line)| format!("{:>4} | {}", i + 1, line))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(out)
}

pub async fn exec_fs_patch(root: &Path, args: &Value) -> Result<String> {
    let rel = args["path"].as_str().context("missing 'path'")?;
    let old_text = args["old_text"].as_str().context("missing 'old_text'")?;
    let new_text = args["new_text"].as_str().context("missing 'new_text'")?;
    let path = resolve_safe_path(root, rel)?;

    let content = tokio::fs::read_to_string(&path).await?;
    let matches = content.matches(old_text).count();
    if matches == 0 {
        bail!("old_text not found in {}", rel);
    }
    if matches > 1 {
        bail!("old_text matched {} times in {}; provide more context", matches, rel);
    }
    let updated = content.replacen(old_text, new_text, 1);
    tokio::fs::write(&path, updated).await?;
    Ok(format!("Patched {} successfully.", rel))
}

pub async fn exec_git_status_diff(root: &Path, args: &Value) -> Result<String> {
    let staged = args.get("staged").and_then(|v| v.as_bool()).unwrap_or(false);
    let status = Command::new("git")
        .args(["status", "--short", "--branch"])
        .current_dir(root)
        .output()
        .await
        .context("Failed to run git status")?;

    let mut diff_args = vec!["diff"];
    if staged {
        diff_args.push("--cached");
    }
    let diff = Command::new("git")
        .args(&diff_args)
        .current_dir(root)
        .output()
        .await
        .context("Failed to run git diff")?;

    Ok(format!(
        "=== GIT STATUS ===\n{}\n=== GIT DIFF ===\n{}",
        String::from_utf8_lossy(&status.stdout),
        String::from_utf8_lossy(&diff.stdout)
    ))
}

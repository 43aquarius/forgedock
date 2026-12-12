pub mod job;

use anyhow::{bail, Context, Result};
use fd_core::resolve_safe_path;
use globset::Glob;
use regex::RegexBuilder;
use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};
use tokio::process::Command;
use walkdir::WalkDir;

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    "dist",
    "build",
];

fn is_ignored_dir(name: &str) -> bool {
    IGNORED_DIRS.iter().any(|d| *d == name)
}

pub async fn exec_fs_read(root: &Path, args: &Value) -> Result<String> {
    let rel = args["path"].as_str().context("missing 'path'")?;
    let path = resolve_safe_path(root, rel)?;
    let content = tokio::fs::read_to_string(&path).await?;

    let start = args.get("start_line").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
    let end = args
        .get("end_line")
        .and_then(|v| v.as_u64())
        .unwrap_or(usize::MAX as u64) as usize;

    let out = content
        .lines()
        .enumerate()
        .filter(|(i, _)| *i + 1 >= start && *i + 1 <= end)
        .map(|(i, line)| format!("{:>4} | {}", i + 1, line))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(out)
}

pub async fn exec_fs_write(root: &Path, args: &Value) -> Result<String> {
    let rel = args["path"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("missing 'path'")?;
    let content = args["content"].as_str().context("missing 'content'")?;
    let create_dirs = args
        .get("create_dirs")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);

    let rel_path = Path::new(rel);
    if rel_path.is_absolute()
        || rel_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        bail!("Security violation: path '{}' must be a clean relative path inside workspace", rel);
    }

    let root_canon = root
        .canonicalize()
        .with_context(|| format!("Invalid workspace root: {}", root.display()))?;
    let target = root_canon.join(rel_path);

    if create_dirs {
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }

    let safe_path = resolve_safe_path(&root_canon, rel)?;
    tokio::fs::write(&safe_path, content).await?;
    Ok(serde_json::to_string_pretty(&json!({
        "path": rel,
        "bytes_written": content.len(),
        "status": "ok"
    }))?)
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
        bail!(
            "old_text matched {} times in {}; provide more context",
            matches,
            rel
        );
    }
    let updated = content.replacen(old_text, new_text, 1);
    tokio::fs::write(&path, updated).await?;
    Ok(format!("Patched {} successfully.", rel))
}

pub async fn exec_fs_delete(root: &Path, args: &Value) -> Result<String> {
    let rel = args["path"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("missing 'path'")?;
    let recursive = args
        .get("recursive")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let root_canon = root.canonicalize()?;
    let target = resolve_safe_path(&root_canon, rel)?;
    if target == root_canon {
        bail!("Refusing to delete workspace root directory");
    }
    if !target.exists() {
        bail!("Path does not exist: {}", rel);
    }

    if target.is_dir() {
        if recursive {
            tokio::fs::remove_dir_all(&target).await?;
        } else {
            tokio::fs::remove_dir(&target)
                .await
                .context("Directory is not empty (pass recursive: true to remove)")?;
        }
    } else {
        tokio::fs::remove_file(&target).await?;
    }

    Ok(serde_json::to_string_pretty(&json!({
        "deleted": rel,
        "status": "ok"
    }))?)
}

pub async fn exec_fs_glob(root: &Path, args: &Value) -> Result<String> {
    let pattern = args
        .get("pattern")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("**/*")
        .to_string();
    let sub = args.get("path").and_then(|v| v.as_str()).map(|s| s.to_string());
    let limit = args
        .get("limit")
        .and_then(|v| v.as_u64())
        .unwrap_or(200)
        .min(1000) as usize;

    let base_dir: PathBuf = match sub.as_deref() {
        Some(p) if !p.is_empty() => resolve_safe_path(root, p)?,
        _ => root.canonicalize()?,
    };
    let root_canon = root.canonicalize()?;

    tokio::task::spawn_blocking(move || -> Result<String> {
        let matcher = Glob::new(&pattern)
            .with_context(|| format!("Invalid glob pattern '{}'", pattern))?
            .compile_matcher();

        let mut results = Vec::new();
        let mut truncated = false;

        for entry in WalkDir::new(&base_dir)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if e.file_type().is_dir() {
                    if let Some(name) = e.file_name().to_str() {
                        return !is_ignored_dir(name);
                    }
                }
                true
            })
        {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            if entry.file_type().is_dir() {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(&root_canon)
                .unwrap_or(entry.path());
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if matcher.is_match(&rel_str) {
                if results.len() >= limit {
                    truncated = true;
                    break;
                }
                results.push(rel_str);
            }
        }

        results.sort();
        Ok(serde_json::to_string_pretty(&json!({
            "pattern": pattern,
            "count": results.len(),
            "truncated": truncated,
            "files": results
        }))?)
    })
    .await
    .context("fs_glob task failed")?
}

pub async fn exec_fs_grep(root: &Path, args: &Value) -> Result<String> {
    let pattern = args["pattern"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("missing 'pattern'")?
        .to_string();
    let glob_filter = args
        .get("glob")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let sub = args.get("path").and_then(|v| v.as_str()).map(|s| s.to_string());
    let case_insensitive = args
        .get("case_insensitive")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let max_results = args
        .get("max_results")
        .and_then(|v| v.as_u64())
        .unwrap_or(100)
        .min(500) as usize;

    let base_dir: PathBuf = match sub.as_deref() {
        Some(p) if !p.is_empty() => resolve_safe_path(root, p)?,
        _ => root.canonicalize()?,
    };
    let root_canon = root.canonicalize()?;

    tokio::task::spawn_blocking(move || -> Result<String> {
        let re = RegexBuilder::new(&pattern)
            .case_insensitive(case_insensitive)
            .build()
            .with_context(|| format!("Invalid regex pattern '{}'", pattern))?;
        let file_matcher = match &glob_filter {
            Some(g) => Some(
                Glob::new(g)
                    .with_context(|| format!("Invalid glob filter '{}'", g))?
                    .compile_matcher(),
            ),
            None => None,
        };

        let mut matches = Vec::new();
        let mut truncated = false;

        'walk: for entry in WalkDir::new(&base_dir)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.depth() == 0 {
                    return true;
                }
                if e.file_type().is_dir() {
                    if let Some(name) = e.file_name().to_str() {
                        return !is_ignored_dir(name);
                    }
                }
                true
            })
        {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            if !entry.file_type().is_file() {
                continue;
            }
            // Skip files > 2 MB to keep grep fast and avoid binary blobs
            if entry.metadata().map(|m| m.len() > 2 * 1024 * 1024).unwrap_or(true) {
                continue;
            }

            let rel = entry
                .path()
                .strip_prefix(&root_canon)
                .unwrap_or(entry.path());
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if let Some(m) = &file_matcher {
                if !m.is_match(&rel_str) {
                    continue;
                }
            }

            let bytes = match std::fs::read(entry.path()) {
                Ok(b) => b,
                Err(_) => continue,
            };
            // Skip binary files (contains NUL byte in first 4KB)
            if bytes.iter().take(4096).any(|&b| b == 0) {
                continue;
            }
            let text = String::from_utf8_lossy(&bytes);
            for (idx, line) in text.lines().enumerate() {
                if re.is_match(line) {
                    let trimmed: String = line.chars().take(240).collect();
                    matches.push(format!("{}:{}: {}", rel_str, idx + 1, trimmed));
                    if matches.len() >= max_results {
                        truncated = true;
                        break 'walk;
                    }
                }
            }
        }

        if matches.is_empty() {
            return Ok(format!("No matches found for pattern '{}'.", pattern));
        }

        let mut out = matches.join("\n");
        if truncated {
            out.push_str(&format!("\n... (truncated at {} matches)", max_results));
        }
        Ok(out)
    })
    .await
    .context("fs_grep task failed")?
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn write_glob_grep_delete_roundtrip() {
        let tmp = std::env::temp_dir().join(format!("fd_dev_test_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();

        exec_fs_write(
            &tmp,
            &json!({"path": "nested/hello.rs", "content": "fn main() {\n    println!(\"ForgeDock\");\n}\n"}),
        )
        .await
        .unwrap();

        let glob_out = exec_fs_glob(&tmp, &json!({"pattern": "**/*.rs"})).await.unwrap();
        assert!(glob_out.contains("nested/hello.rs"));

        let grep_out = exec_fs_grep(&tmp, &json!({"pattern": "ForgeDock"})).await.unwrap();
        assert!(grep_out.contains("nested/hello.rs:2:"));

        exec_fs_delete(&tmp, &json!({"path": "nested/hello.rs"})).await.unwrap();
        assert!(!tmp.join("nested/hello.rs").exists());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

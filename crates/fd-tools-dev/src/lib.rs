pub mod job;

use anyhow::{bail, Context, Result};
use fd_core::resolve_safe_path;
use globset::Glob;
use regex::RegexBuilder;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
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

/// Atomically write `bytes` to `target` using a sibling temporary file + rename.
async fn atomic_write(target: &Path, bytes: &[u8]) -> Result<()> {
    let parent = target
        .parent()
        .context("atomic_write target has no parent directory")?;
    let tmp_name = format!(".forgedock.tmp.{}", uuid::Uuid::new_v4().simple());
    let tmp_path = parent.join(tmp_name);

    let write_res = async {
        use tokio::io::AsyncWriteExt;
        let mut f = tokio::fs::File::create(&tmp_path).await?;
        f.write_all(bytes).await?;
        f.sync_all().await?;
        Ok::<(), anyhow::Error>(())
    }
    .await;

    if let Err(e) = write_res {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e);
    }

    if let Err(e) = tokio::fs::rename(&tmp_path, target).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(e.into());
    }
    Ok(())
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

    // Validate the full path (including existing symlink ancestors) BEFORE creating any directories.
    let safe_path = resolve_safe_path(root, rel)?;

    if create_dirs {
        if let Some(parent) = safe_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
    }

    // Re-verify after directory creation to close TOCTOU races.
    let final_path = resolve_safe_path(root, rel)?;
    atomic_write(&final_path, content.as_bytes()).await?;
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
    atomic_write(&path, updated.as_bytes()).await?;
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

    #[tokio::test]
    async fn patch_validates_unique_match_and_writes_atomically() {
        let tmp = std::env::temp_dir().join(format!("fd_patch_test_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();

        exec_fs_write(&tmp, &json!({"path": "a.txt", "content": "foo
bar
foo
"}))
            .await
            .unwrap();

        // Ambiguous match must fail without mutating file
        assert!(exec_fs_patch(&tmp, &json!({"path": "a.txt", "old_text": "foo", "new_text": "baz"})).await.is_err());
        // Missing match must fail
        assert!(exec_fs_patch(&tmp, &json!({"path": "a.txt", "old_text": "nope", "new_text": "baz"})).await.is_err());
        // Unique match succeeds
        exec_fs_patch(&tmp, &json!({"path": "a.txt", "old_text": "bar", "new_text": "qux"}))
            .await
            .unwrap();
        let read_back = exec_fs_read(&tmp, &json!({"path": "a.txt"})).await.unwrap();
        assert!(read_back.contains("qux"));

        // Ensure no leftover temp files remain
        let leftover: Vec<_> = std::fs::read_dir(&tmp)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".forgedock.tmp."))
            .collect();
        assert!(leftover.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fs_write_blocks_symlink_escape_before_creating_dirs() {
        use std::os::unix::fs::symlink;

        let ws = std::env::temp_dir().join(format!("fd_ws_{}", uuid::Uuid::new_v4().simple()));
        let out = std::env::temp_dir().join(format!("fd_out_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        symlink(&out, ws.join("link")).unwrap();

        let res = exec_fs_write(
            &ws,
            &json!({"path": "link/escaped_dir/pwn.txt", "content": "nope"}),
        )
        .await;
        assert!(res.is_err());
        assert!(!out.join("escaped_dir").exists(), "create_dir_all must not run outside workspace");

        let _ = std::fs::remove_dir_all(&ws);
        let _ = std::fs::remove_dir_all(&out);
    }

    #[tokio::test]
    async fn job_manager_spawn_poll_and_kill() {
        let tmp = std::env::temp_dir().join(format!("fd_job_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&tmp).unwrap();
        let jm = job::JobManager::new(None);

        let res = jm.spawn_and_wait("echo hello_forgedock", &tmp, 5).await.unwrap();
        assert_eq!(res["status"], "exited");
        let job_id = res["job_id"].as_str().unwrap().to_string();
        let polled = jm.poll(&job_id, 0).await.unwrap();
        assert!(polled.to_string().contains("hello_forgedock"));

        let long_cmd = if cfg!(windows) { "ping -n 30 127.0.0.1" } else { "sleep 30" };
        let running = jm.spawn_and_wait(long_cmd, &tmp, 1).await.unwrap();
        let bg_id = running["job_id"].as_str().unwrap().to_string();
        let killed = jm.kill(&bg_id).await.unwrap();
        assert_eq!(killed["status"], "killed");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}

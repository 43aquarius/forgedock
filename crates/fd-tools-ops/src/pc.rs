use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use chrono::Utc;
use serde_json::{json, Value};
use std::path::Path;
use sysinfo::{Pid, Signal, System};
use tokio::process::Command;

#[cfg(windows)]
fn ps_hidden(script: &str) -> Command {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let mut c = Command::new("powershell");
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        &format!(
            "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; {}",
            script
        ),
    ]);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// Capture a desktop screenshot and save it under `<workspace>/.forgedock/screenshots/`.
pub async fn exec_pc_screenshot(workspace_root: &Path, args: &Value) -> Result<String> {
    let return_base64 = args
        .get("return_base64")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let max_edge = args
        .get("max_edge")
        .and_then(|v| v.as_u64())
        .unwrap_or(fd_core::vision::DEFAULT_MAX_EDGE as u64) as u32;
    let jpeg_quality = args
        .get("jpeg_quality")
        .and_then(|v| v.as_u64())
        .unwrap_or(fd_core::vision::DEFAULT_JPEG_QUALITY as u64) as u8;

    let shots_dir = workspace_root.join(".forgedock").join("screenshots");
    tokio::fs::create_dir_all(&shots_dir).await?;

    let filename = format!("shot_{}.png", Utc::now().format("%Y%m%d_%H%M%S"));
    let out_path = shots_dir.join(&filename);
    let out_str = out_path.to_string_lossy().to_string();

    #[cfg(windows)]
    {
        let escaped = out_str.replace('\'', "''");
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
             $bounds = [System.Windows.Forms.SystemInformation]::VirtualScreen; \
             $bmp = New-Object System.Drawing.Bitmap $bounds.Width, $bounds.Height; \
             $g = [System.Drawing.Graphics]::FromImage($bmp); \
             $g.CopyFromScreen($bounds.Location, [System.Drawing.Point]::Empty, $bounds.Size); \
             $bmp.Save('{}', [System.Drawing.Imaging.ImageFormat]::Png); \
             $g.Dispose(); $bmp.Dispose();",
            escaped
        );
        let out = ps_hidden(&ps)
            .output()
            .await
            .context("Failed to execute Windows screenshot script")?;
        if !out.status.success() {
            bail!(
                "Screenshot failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
    }

    #[cfg(target_os = "macos")]
    {
        let out = Command::new("screencapture")
            .args(["-x", &out_str])
            .output()
            .await
            .context("Failed to run macOS screencapture")?;
        if !out.status.success() {
            bail!(
                "screencapture failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
    }

    #[cfg(target_os = "linux")]
    {
        let cmds: &[(&str, &[&str])] = &[
            ("grim", &[out_str.as_str()]),
            ("scrot", &[out_str.as_str()]),
            ("gnome-screenshot", &["-f", out_str.as_str()]),
            ("import", &["-window", "root", out_str.as_str()]),
        ];
        let mut ok = false;
        for (bin, cargs) in cmds {
            if let Ok(o) = Command::new(bin).args(*cargs).output().await {
                if o.status.success() && out_path.exists() {
                    ok = true;
                    break;
                }
            }
        }
        if !ok {
            bail!("No Linux screenshot tool succeeded (tried grim, scrot, gnome-screenshot, import; requires an active GUI session)");
        }
    }

    let bytes = tokio::fs::read(&out_path)
        .await
        .context("Screenshot file was not created")?;
    let rel_path = format!(".forgedock/screenshots/{}", filename);

    let mut payload = json!({
        "path": rel_path,
        "abs_path": out_str,
        "bytes": bytes.len(),
        "status": "ok"
    });
    if return_base64 {
        match fd_core::vision::compress_image_to_jpeg(&bytes, max_edge, jpeg_quality) {
            Ok(frame) => {
                payload["mime_type"] = json!("image/jpeg");
                payload["orig_width"] = json!(frame.orig_width);
                payload["orig_height"] = json!(frame.orig_height);
                payload["width"] = json!(frame.width);
                payload["height"] = json!(frame.height);
                payload["encoded_bytes"] = json!(frame.jpeg_bytes.len());
                payload["base64"] = json!(BASE64.encode(&frame.jpeg_bytes));
            }
            Err(_) => {
                payload["mime_type"] = json!("image/png");
                payload["base64"] = json!(BASE64.encode(&bytes));
            }
        }
    }
    Ok(serde_json::to_string_pretty(&payload)?)
}

/// Read or write the OS clipboard.
pub async fn exec_pc_clipboard(args: &Value) -> Result<String> {
    let action = args
        .get("action")
        .and_then(|v| v.as_str())
        .unwrap_or("read");

    match action {
        "read" => {
            #[cfg(windows)]
            let out = ps_hidden("Get-Clipboard -Raw")
                .output()
                .await
                .context("Failed to read Windows clipboard")?;

            #[cfg(target_os = "macos")]
            let out = Command::new("pbpaste")
                .output()
                .await
                .context("Failed to run pbpaste")?;

            #[cfg(target_os = "linux")]
            let out = {
                if let Ok(o) = Command::new("wl-paste").output().await {
                    o
                } else {
                    Command::new("xclip")
                        .args(["-o", "-selection", "clipboard"])
                        .output()
                        .await
                        .context("Failed to read Linux clipboard (install wl-clipboard or xclip)")?
                }
            };

            let text = String::from_utf8_lossy(&out.stdout).to_string();
            Ok(serde_json::to_string_pretty(&json!({
                "action": "read",
                "text": text
            }))?)
        }
        "write" => {
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .context("Missing 'text' for clipboard write")?;

            #[cfg(windows)]
            {
                let b64 = BASE64.encode(text.as_bytes());
                let ps = format!(
                    "$t = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{}')); Set-Clipboard -Value $t",
                    b64
                );
                let out = ps_hidden(&ps).output().await?;
                if !out.status.success() {
                    bail!("Set-Clipboard failed: {}", String::from_utf8_lossy(&out.stderr));
                }
            }

            #[cfg(target_os = "macos")]
            {
                use tokio::io::AsyncWriteExt;
                let mut child = Command::new("pbcopy")
                    .stdin(std::process::Stdio::piped())
                    .spawn()?;
                if let Some(mut stdin) = child.stdin.take() {
                    stdin.write_all(text.as_bytes()).await?;
                }
                child.wait().await?;
            }

            #[cfg(target_os = "linux")]
            {
                use tokio::io::AsyncWriteExt;
                let mut child = Command::new("wl-copy")
                    .stdin(std::process::Stdio::piped())
                    .spawn()
                    .or_else(|_| {
                        Command::new("xclip")
                            .args(["-i", "-selection", "clipboard"])
                            .stdin(std::process::Stdio::piped())
                            .spawn()
                    })
                    .context("Failed to write Linux clipboard (install wl-clipboard or xclip)")?;
                if let Some(mut stdin) = child.stdin.take() {
                    stdin.write_all(text.as_bytes()).await?;
                }
                child.wait().await?;
            }

            Ok(serde_json::to_string_pretty(&json!({
                "action": "write",
                "bytes": text.len(),
                "status": "ok"
            }))?)
        }
        other => bail!("Unsupported clipboard action '{}'. Use 'read' or 'write'", other),
    }
}

/// Open a URL, file path, or application using the OS default handler.
pub async fn exec_pc_open(args: &Value) -> Result<String> {
    let target = args["target"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("Missing required parameter 'target'")?;

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", target]);
        c.creation_flags(CREATE_NO_WINDOW);
        c.spawn().with_context(|| format!("Failed to open '{}'", target))?;
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(target)
            .spawn()
            .with_context(|| format!("Failed to open '{}'", target))?;
    }

    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(target)
            .spawn()
            .with_context(|| format!("Failed to open '{}'", target))?;
    }

    Ok(serde_json::to_string_pretty(&json!({
        "target": target,
        "status": "opened"
    }))?)
}

/// Send a native desktop notification to the user.
pub async fn exec_pc_notify(args: &Value) -> Result<String> {
    let title = args
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("ForgeDock");
    let message = args["message"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("Missing required parameter 'message'")?;

    #[cfg(windows)]
    {
        let t_b64 = BASE64.encode(title.as_bytes());
        let m_b64 = BASE64.encode(message.as_bytes());
        let ps = format!(
            "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
             $t = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{}')); \
             $m = [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String('{}')); \
             $n = New-Object System.Windows.Forms.NotifyIcon; \
             $n.Icon = [System.Drawing.SystemIcons]::Information; \
             $n.Visible = $true; \
             $n.ShowBalloonTip(5000, $t, $m, [System.Windows.Forms.ToolTipIcon]::Info); \
             Start-Sleep -Milliseconds 600; \
             $n.Dispose();",
            t_b64, m_b64
        );
        let _ = ps_hidden(&ps).output().await?;
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            message.replace('"', "\\\""),
            title.replace('"', "\\\"")
        );
        let _ = Command::new("osascript").args(["-e", &script]).output().await?;
    }

    #[cfg(target_os = "linux")]
    {
        let _ = Command::new("notify-send").args([title, message]).output().await?;
    }

    Ok(serde_json::to_string_pretty(&json!({
        "title": title,
        "message": message,
        "status": "sent"
    }))?)
}

/// List currently open desktop windows (PID, process name, window title).
pub async fn exec_pc_window_list() -> Result<String> {
    #[cfg(windows)]
    {
        let ps = "Get-Process | Where-Object { $_.MainWindowTitle -ne '' } | Select-Object Id, ProcessName, MainWindowTitle | ConvertTo-Json -Compress";
        let out = ps_hidden(ps).output().await?;
        let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if raw.is_empty() {
            return Ok("[]".into());
        }
        return Ok(raw);
    }

    #[cfg(target_os = "macos")]
    {
        let script = r#"tell application "System Events" to get {name, title of windows} of (processes where background only is false)"#;
        let out = Command::new("osascript").args(["-e", script]).output().await?;
        return Ok(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = Command::new("wmctrl").args(["-lp"]).output().await {
            if out.status.success() {
                return Ok(String::from_utf8_lossy(&out.stdout).to_string());
            }
        }
        bail!("Unable to list Linux windows (install wmctrl in a GUI session)")
    }
}

/// Terminate a running OS process by PID (L2 approval gated).
pub async fn exec_pc_process_kill(args: &Value) -> Result<String> {
    let pid_num = args["pid"]
        .as_u64()
        .context("Missing required integer parameter 'pid'")? as usize;
    let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);

    let killed = tokio::task::spawn_blocking(move || -> Result<Value> {
        let mut sys = System::new_all();
        sys.refresh_all();
        let pid = Pid::from(pid_num);
        let proc = sys
            .process(pid)
            .with_context(|| format!("Process with PID {} not found", pid_num))?;
        let name = proc.name().to_string_lossy().into_owned();
        let ok = if force {
            proc.kill_with(Signal::Kill).unwrap_or_else(|| proc.kill())
        } else {
            proc.kill_with(Signal::Term).unwrap_or_else(|| proc.kill())
        };
        if !ok {
            bail!("Failed to signal process {} (PID {})", name, pid_num);
        }
        Ok(json!({
            "pid": pid_num,
            "name": name,
            "force": force,
            "status": "terminated"
        }))
    })
    .await
    .context("pc_process_kill task failed")??;

    Ok(serde_json::to_string_pretty(&killed)?)
}

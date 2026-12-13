use anyhow::{anyhow, bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[derive(Debug, Deserialize)]
pub struct CdpTarget {
    pub id: String,
    pub title: String,
    pub url: String,
    #[serde(rename = "type")]
    pub target_type: String,
    #[serde(rename = "webSocketDebuggerUrl")]
    pub ws_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BrowserOptions {
    pub debug_port: u16,
    pub auto_launch: bool,
    pub profile_dir: Option<PathBuf>,
}

impl Default for BrowserOptions {
    fn default() -> Self {
        Self {
            debug_port: 9222,
            auto_launch: false,
            profile_dir: None,
        }
    }
}

fn cdp_launch_hint(debug_port: u16, profile_dir: &Path) -> String {
    #[cfg(target_os = "windows")]
    {
        format!(
            "No browser is listening on CDP port {port}. Either pass `auto_launch: true`, or start an isolated Edge/Chrome debug instance:\n\
             - Edge:   & \"C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe\" --remote-debugging-port={port} --remote-allow-origins=* --user-data-dir=\"{prof}\"\n\
             - Chrome: & \"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe\" --remote-debugging-port={port} --remote-allow-origins=* --user-data-dir=\"{prof}\"",
            port = debug_port,
            prof = profile_dir.display()
        )
    }
    #[cfg(target_os = "macos")]
    {
        format!(
            "No browser is listening on CDP port {port}. Either pass `auto_launch: true`, or start an isolated Chrome/Edge debug instance:\n\
             - Chrome: \"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome\" --remote-debugging-port={port} --remote-allow-origins=* --user-data-dir=\"{prof}\"",
            port = debug_port,
            prof = profile_dir.display()
        )
    }
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        format!(
            "No browser is listening on CDP port {port}. Either pass `auto_launch: true`, or start an isolated Chromium/Chrome debug instance:\n\
             - google-chrome --remote-debugging-port={port} --remote-allow-origins=* --user-data-dir=\"{prof}\"",
            port = debug_port,
            prof = profile_dir.display()
        )
    }
}

fn find_browser_binary() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ];
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &[
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
    ];
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let candidates: &[&str] = &[
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/microsoft-edge",
    ];

    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

async fn launch_browser_for_cdp(debug_port: u16, profile_dir: &Path) -> Result<()> {
    let bin = find_browser_binary().ok_or_else(|| {
        anyhow!(
            "auto_launch failed: could not locate Chrome or Edge binary. {}",
            cdp_launch_hint(debug_port, profile_dir)
        )
    })?;

    std::fs::create_dir_all(profile_dir)
        .with_context(|| format!("Failed to create browser profile dir: {}", profile_dir.display()))?;

    let mut cmd = std::process::Command::new(&bin);
    cmd.args([
        &format!("--remote-debugging-port={}", debug_port),
        "--remote-allow-origins=*",
        &format!("--user-data-dir={}", profile_dir.display()),
        "--no-first-run",
        "--no-default-browser-check",
        "--new-window",
        "about:blank",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null());

    cmd.spawn()
        .with_context(|| format!("Failed to launch browser at {}", bin.display()))?;

    for _ in 0..24 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if list_tabs(debug_port).await.is_ok() {
            return Ok(());
        }
    }

    bail!(
        "Launched '{}' on port {}, but CDP endpoint did not become ready within 6s (isolated profile: {}). If an existing browser instance intercepted the launch, try a different `debug_port` (e.g. 9223).",
        bin.display(),
        debug_port,
        profile_dir.display()
    )
}

pub async fn list_tabs(debug_port: u16) -> Result<Vec<CdpTarget>> {
    let url = format!("http://127.0.0.1:{}/json/list", debug_port);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()?;
    let resp = client.get(&url).send().await.map_err(|e| {
        if e.is_connect() {
            anyhow!("CDP_PORT_CLOSED: port {} is not listening ({})", debug_port, e)
        } else {
            anyhow!("CDP_HTTP_ERROR: failed querying {} ({})", url, e)
        }
    })?;

    let status = resp.status();
    if !status.is_success() {
        bail!("CDP_HTTP_ERROR: {} returned HTTP {}", url, status);
    }

    let targets: Vec<CdpTarget> = resp
        .json()
        .await
        .with_context(|| format!("CDP_PROTOCOL_ERROR: invalid JSON from {}", url))?;
    Ok(targets.into_iter().filter(|t| t.target_type == "page").collect())
}

async fn cdp_call(ws_url: &str, method: &str, params: Value) -> Result<Value> {
    let ws_res = tokio::time::timeout(Duration::from_secs(5), connect_async(ws_url)).await;
    let (mut ws, _) = match ws_res {
        Ok(Ok(pair)) => pair,
        Ok(Err(e)) => {
            let detail = e.to_string();
            let hint = if detail.contains("403") || detail.to_lowercase().contains("forbidden") {
                "Browser rejected WebSocket Origin (HTTP 403). Restart the debug browser with `--remote-allow-origins=*` and an isolated `--user-data-dir`."
            } else if detail.to_lowercase().contains("refused") {
                "WebSocket connection was refused; the tab or browser process may have closed."
            } else {
                "Verify the port is owned by a Chromium/Edge CDP instance started with `--remote-allow-origins=*` and an isolated `--user-data-dir`."
            };
            bail!(
                "CDP_WS_HANDSHAKE_FAILED: could not open WebSocket '{}' — {} | Hint: {}",
                ws_url,
                detail,
                hint
            );
        }
        Err(_) => {
            bail!(
                "CDP_WS_HANDSHAKE_FAILED: WebSocket handshake to '{}' timed out after 5s (port may be hung or occupied by a non-CDP process).",
                ws_url
            );
        }
    };

    let req = json!({ "id": 1, "method": method, "params": params });
    ws.send(Message::Text(req.to_string().into())).await?;

    let recv = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(Ok(Message::Text(text))) = ws.next().await {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if v.get("id").and_then(|x| x.as_u64()) == Some(1) {
                    if let Some(err) = v.get("error") {
                        return Err(anyhow!("CDP error: {}", err));
                    }
                    return Ok(v.get("result").cloned().unwrap_or(Value::Null));
                }
            }
        }
        Err(anyhow!("CDP WebSocket closed before response"))
    })
    .await;

    match recv {
        Ok(res) => res,
        Err(_) => bail!("CDP_TIMEOUT: '{}' timed out after 10s", method),
    }
}

pub async fn browser_navigate_and_snapshot(debug_port: u16, target_url: &str) -> Result<Value> {
    browser_navigate_and_snapshot_with_opts(
        BrowserOptions {
            debug_port,
            ..Default::default()
        },
        target_url,
    )
    .await
}

pub async fn browser_navigate_and_snapshot_with_opts(
    opts: BrowserOptions,
    target_url: &str,
) -> Result<Value> {
    let profile_dir = opts.profile_dir.unwrap_or_else(|| {
        PathBuf::from(format!(".forgedock-browser-profile-{}", opts.debug_port))
    });

    let tabs = match list_tabs(opts.debug_port).await {
        Ok(t) => t,
        Err(e) if e.to_string().starts_with("CDP_PORT_CLOSED") => {
            if opts.auto_launch {
                launch_browser_for_cdp(opts.debug_port, &profile_dir).await?;
                list_tabs(opts.debug_port).await?
            } else {
                bail!("{}", cdp_launch_hint(opts.debug_port, &profile_dir));
            }
        }
        Err(e) => return Err(e),
    };

    let ws_url = tabs
        .first()
        .and_then(|t| t.ws_url.as_deref())
        .with_context(|| {
            format!(
                "Browser is listening on port {}, but no debuggable 'page' tab was found. Open a normal tab or pass `auto_launch: true`.",
                opts.debug_port
            )
        })?;

    cdp_call(ws_url, "Page.navigate", json!({ "url": target_url })).await?;
    tokio::time::sleep(Duration::from_millis(1200)).await;

    let js = r#"(() => {
        const items = Array.from(document.querySelectorAll('a,button,input,textarea,select,[role=button]'))
            .filter(el => el.offsetParent !== null)
            .slice(0, 60)
            .map((el, i) => ({
                idx: i,
                tag: el.tagName.toLowerCase(),
                text: (el.innerText || el.value || el.placeholder || '').trim().slice(0, 80)
            }));
        return JSON.stringify({ title: document.title, url: location.href, interactive: items });
    })()"#;

    let eval_res = cdp_call(
        ws_url,
        "Runtime.evaluate",
        json!({ "expression": js, "returnByValue": true }),
    )
    .await?;

    let raw = eval_res["result"]["value"].as_str().unwrap_or("{}");
    Ok(serde_json::from_str(raw).unwrap_or_else(|_| json!({ "raw": raw })))
}

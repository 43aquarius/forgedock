use anyhow::{anyhow, Context, Result};
use axum::{
    extract::{Path as AxumPath, State},
    http::StatusCode,
    Json,
};
use fd_storage::Storage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicU16, Ordering},
        Arc, Mutex as StdMutex,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::{broadcast, Mutex as AsyncMutex},
};
use uuid::Uuid;

use crate::{events::ConsoleEvent, HubState};

const CONFIG_STORAGE_KEY: &str = "addons_config_v1";
const MAX_LOG_LINES: usize = 40;

const GITHUB_HOST: &str = "github.com";
const PRAXLINK_REPO: &str = "43aquarius/praxlink";
const CLOUDFLARED_REPO: &str = "cloudflare/cloudflared";
const NGROK_HOST: &str = "bin.equinox.io";
const NGROK_BUCKET: &str = "c/bNyj1mQVY4c";

fn gh_latest_asset(repo: &str, asset: &str) -> String {
    format!(
        "https://{}/{}/releases/latest/download/{}",
        GITHUB_HOST, repo, asset
    )
}

fn ngrok_asset(asset: &str) -> String {
    format!("https://{}/{}/{}", NGROK_HOST, NGROK_BUCKET, asset)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddonKind {
    Tsbridge,
    Cloudflared,
    Ngrok,
}

impl AddonKind {
    pub const ALL: [AddonKind; 3] = [
        AddonKind::Tsbridge,
        AddonKind::Cloudflared,
        AddonKind::Ngrok,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "tsbridge" | "tailscale" | "ts" => Some(Self::Tsbridge),
            "cloudflared" | "cloudflare" | "cf" => Some(Self::Cloudflared),
            "ngrok" => Some(Self::Ngrok),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Tsbridge => "tsbridge",
            Self::Cloudflared => "cloudflared",
            Self::Ngrok => "ngrok",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Tsbridge => "Tailscale / Funnel",
            Self::Cloudflared => "Cloudflare Tunnel",
            Self::Ngrok => "ngrok",
        }
    }

    pub fn approx_size_label(self) -> &'static str {
        match self {
            Self::Tsbridge => "~20 MB",
            Self::Cloudflared => "~35 MB",
            Self::Ngrok => "~25 MB",
        }
    }

    pub fn bin_filename(self) -> &'static str {
        #[cfg(windows)]
        {
            match self {
                Self::Tsbridge => "tsbridge.exe",
                Self::Cloudflared => "cloudflared.exe",
                Self::Ngrok => "ngrok.exe",
            }
        }
        #[cfg(not(windows))]
        {
            match self {
                Self::Tsbridge => "tsbridge",
                Self::Cloudflared => "cloudflared",
                Self::Ngrok => "ngrok",
            }
        }
    }

    pub fn download_spec(self) -> Result<DownloadSpec> {
        self.download_spec_for(std::env::consts::OS, std::env::consts::ARCH)
    }

    pub fn download_spec_for(self, os: &str, arch: &str) -> Result<DownloadSpec> {
        match (self, os, arch) {
            // Tailscale tsnet bridge (built by PraxLink release workflow)
            (Self::Tsbridge, "linux", "x86_64") => Ok(DownloadSpec::direct(gh_latest_asset(
                PRAXLINK_REPO,
                "tsbridge-linux-amd64",
            ))),
            (Self::Tsbridge, "linux", "aarch64") => Ok(DownloadSpec::direct(gh_latest_asset(
                PRAXLINK_REPO,
                "tsbridge-linux-arm64",
            ))),
            (Self::Tsbridge, "windows", "x86_64") => Ok(DownloadSpec::direct(gh_latest_asset(
                PRAXLINK_REPO,
                "tsbridge-windows-amd64.exe",
            ))),
            (Self::Tsbridge, "macos", "aarch64") => Ok(DownloadSpec::direct(gh_latest_asset(
                PRAXLINK_REPO,
                "tsbridge-macos-arm64",
            ))),
            (Self::Tsbridge, "macos", "x86_64") => Ok(DownloadSpec::direct(gh_latest_asset(
                PRAXLINK_REPO,
                "tsbridge-macos-amd64",
            ))),

            // Cloudflare Tunnel (official GitHub Releases)
            (Self::Cloudflared, "linux", "x86_64") => Ok(DownloadSpec::direct(gh_latest_asset(
                CLOUDFLARED_REPO,
                "cloudflared-linux-amd64",
            ))),
            (Self::Cloudflared, "linux", "aarch64") => Ok(DownloadSpec::direct(gh_latest_asset(
                CLOUDFLARED_REPO,
                "cloudflared-linux-arm64",
            ))),
            (Self::Cloudflared, "windows", "x86_64") => Ok(DownloadSpec::direct(gh_latest_asset(
                CLOUDFLARED_REPO,
                "cloudflared-windows-amd64.exe",
            ))),
            (Self::Cloudflared, "macos", "aarch64") => Ok(DownloadSpec::archive(
                gh_latest_asset(CLOUDFLARED_REPO, "cloudflared-darwin-arm64.tgz"),
                "tgz",
                "cloudflared",
            )),
            (Self::Cloudflared, "macos", "x86_64") => Ok(DownloadSpec::archive(
                gh_latest_asset(CLOUDFLARED_REPO, "cloudflared-darwin-amd64.tgz"),
                "tgz",
                "cloudflared",
            )),

            // ngrok v3 (official Equinox distribution)
            (Self::Ngrok, "linux", "x86_64") => Ok(DownloadSpec::archive(
                ngrok_asset("ngrok-v3-stable-linux-amd64.tgz"),
                "tgz",
                "ngrok",
            )),
            (Self::Ngrok, "linux", "aarch64") => Ok(DownloadSpec::archive(
                ngrok_asset("ngrok-v3-stable-linux-arm64.tgz"),
                "tgz",
                "ngrok",
            )),
            (Self::Ngrok, "windows", "x86_64") => Ok(DownloadSpec::archive(
                ngrok_asset("ngrok-v3-stable-windows-amd64.zip"),
                "zip",
                "ngrok.exe",
            )),
            (Self::Ngrok, "macos", "aarch64") => Ok(DownloadSpec::archive(
                ngrok_asset("ngrok-v3-stable-darwin-arm64.zip"),
                "zip",
                "ngrok",
            )),
            (Self::Ngrok, "macos", "x86_64") => Ok(DownloadSpec::archive(
                ngrok_asset("ngrok-v3-stable-darwin-amd64.zip"),
                "zip",
                "ngrok",
            )),

            _ => Err(anyhow!(
                "No prebuilt {} binary available for {}/{}",
                self.display_name(),
                os,
                arch
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct DownloadSpec {
    pub url: String,
    pub archive_ext: Option<&'static str>,
    pub archive_member: Option<&'static str>,
}

impl DownloadSpec {
    fn direct(url: String) -> Self {
        Self {
            url,
            archive_ext: None,
            archive_member: None,
        }
    }

    fn archive(url: String, archive_ext: &'static str, archive_member: &'static str) -> Self {
        Self {
            url,
            archive_ext: Some(archive_ext),
            archive_member: Some(archive_member),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AddonStatus {
    NotInstalled,
    Downloading { percent: u8 },
    Installed,
    Starting,
    AuthRequired { login_url: String },
    Running { public_url: String },
    Error { message: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddonConfig {
    #[serde(default)]
    pub cf_tunnel_token: String,
    #[serde(default)]
    pub ngrok_authtoken: String,
    #[serde(default)]
    pub ngrok_domain: String,
    #[serde(default)]
    pub ts_authkey: String,
    #[serde(default = "default_ts_hostname")]
    pub ts_hostname: String,
    #[serde(default)]
    pub ts_funnel_enabled: bool,
}

fn default_ts_hostname() -> String {
    let raw = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "desktop".to_string());
    let clean: String = raw
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = clean.trim_matches('-');
    if trimmed.is_empty() {
        "praxlink-node".to_string()
    } else {
        format!("praxlink-{}", trimmed.chars().take(32).collect::<String>())
    }
}

impl Default for AddonConfig {
    fn default() -> Self {
        Self {
            cf_tunnel_token: String::new(),
            ngrok_authtoken: String::new(),
            ngrok_domain: String::new(),
            ts_authkey: String::new(),
            ts_hostname: default_ts_hostname(),
            ts_funnel_enabled: false,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AddonConfigPatch {
    pub cf_tunnel_token: Option<String>,
    pub ngrok_authtoken: Option<String>,
    pub ngrok_domain: Option<String>,
    pub ts_authkey: Option<String>,
    pub ts_hostname: Option<String>,
    pub ts_funnel_enabled: Option<bool>,
}

struct RunningProc {
    generation: u64,
    child: Child,
    logs: Arc<StdMutex<VecDeque<String>>>,
}

struct ManagerState {
    config: AddonConfig,
    statuses: HashMap<AddonKind, AddonStatus>,
    procs: HashMap<AddonKind, RunningProc>,
    next_gen: u64,
}

#[derive(Clone)]
pub struct AddonManager {
    addons_dir: PathBuf,
    local_port: Arc<AtomicU16>,
    storage: Option<Storage>,
    event_tx: Option<broadcast::Sender<ConsoleEvent>>,
    inner: Arc<AsyncMutex<ManagerState>>,
}

impl Default for AddonManager {
    fn default() -> Self {
        Self::new(8765, None, None)
    }
}

impl AddonManager {
    pub fn default_addons_dir() -> PathBuf {
        if let Ok(custom) = std::env::var("PRAXLINK_ADDONS_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        match home {
            Some(h) => h.join(".praxlink").join("addons"),
            None => PathBuf::from(".praxlink-addons"),
        }
    }

    pub fn new(
        local_port: u16,
        storage: Option<Storage>,
        event_tx: Option<broadcast::Sender<ConsoleEvent>>,
    ) -> Self {
        Self::with_dir(Self::default_addons_dir(), local_port, storage, event_tx)
    }

    pub fn with_dir(
        addons_dir: PathBuf,
        local_port: u16,
        storage: Option<Storage>,
        event_tx: Option<broadcast::Sender<ConsoleEvent>>,
    ) -> Self {
        let mut statuses = HashMap::new();
        for kind in AddonKind::ALL {
            let st = if resolve_addon_binary_in(&addons_dir, kind).is_some() {
                AddonStatus::Installed
            } else {
                AddonStatus::NotInstalled
            };
            statuses.insert(kind, st);
        }
        Self {
            addons_dir,
            local_port: Arc::new(AtomicU16::new(local_port)),
            storage,
            event_tx,
            inner: Arc::new(AsyncMutex::new(ManagerState {
                config: AddonConfig::default(),
                statuses,
                procs: HashMap::new(),
                next_gen: 1,
            })),
        }
    }

    pub fn addons_dir(&self) -> &Path {
        &self.addons_dir
    }

    pub fn set_local_port(&self, port: u16) {
        self.local_port.store(port, Ordering::SeqCst);
    }

    pub fn local_port(&self) -> u16 {
        self.local_port.load(Ordering::SeqCst)
    }

    pub async fn load_persisted_config(&self) {
        let Some(ref storage) = self.storage else {
            return;
        };
        match storage.get_setting(CONFIG_STORAGE_KEY).await {
            Ok(Some(raw)) => {
                if let Ok(cfg) = serde_json::from_str::<AddonConfig>(&raw) {
                    let mut st = self.inner.lock().await;
                    st.config = cfg;
                }
            }
            Ok(None) => {}
            Err(e) => tracing::warn!("Failed loading persisted addon config: {}", e),
        }
    }

    async fn persist_config(&self, cfg: &AddonConfig) {
        let Some(ref storage) = self.storage else {
            return;
        };
        if let Ok(raw) = serde_json::to_string(cfg) {
            if let Err(e) = storage.set_setting(CONFIG_STORAGE_KEY, &raw).await {
                tracing::warn!("Failed persisting addon config: {}", e);
            }
        }
    }

    fn emit_status_event(&self, kind: AddonKind, status: &AddonStatus) {
        if let Some(ref tx) = self.event_tx {
            let (state_str, detail) = match status {
                AddonStatus::NotInstalled => ("not_installed", String::new()),
                AddonStatus::Downloading { percent } => ("downloading", format!("{}%", percent)),
                AddonStatus::Installed => ("installed", String::new()),
                AddonStatus::Starting => ("starting", String::new()),
                AddonStatus::AuthRequired { login_url } => ("auth_required", login_url.clone()),
                AddonStatus::Running { public_url } => ("running", public_url.clone()),
                AddonStatus::Error { message } => ("error", message.clone()),
            };
            let _ = tx.send(ConsoleEvent::AddonStatus {
                addon_id: kind.id().to_string(),
                state: state_str.to_string(),
                detail,
            });
        }
    }

    pub fn resolve_binary(&self, kind: AddonKind) -> Option<(PathBuf, &'static str)> {
        resolve_addon_binary_in(&self.addons_dir, kind)
    }

    pub async fn update_config(&self, patch: AddonConfigPatch) -> AddonConfig {
        let cfg = {
            let mut st = self.inner.lock().await;
            if let Some(v) = patch.cf_tunnel_token {
                st.config.cf_tunnel_token = v.trim().to_string();
            }
            if let Some(v) = patch.ngrok_authtoken {
                st.config.ngrok_authtoken = v.trim().to_string();
            }
            if let Some(v) = patch.ngrok_domain {
                st.config.ngrok_domain = v.trim().to_string();
            }
            if let Some(v) = patch.ts_authkey {
                st.config.ts_authkey = v.trim().to_string();
            }
            if let Some(v) = patch.ts_hostname {
                let t = v.trim();
                st.config.ts_hostname = if t.is_empty() {
                    default_ts_hostname()
                } else {
                    t.to_string()
                };
            }
            if let Some(v) = patch.ts_funnel_enabled {
                st.config.ts_funnel_enabled = v;
            }
            st.config.clone()
        };
        self.persist_config(&cfg).await;
        cfg
    }

    pub async fn list_snapshot(&self, mcp_token: Option<&str>) -> Value {
        let mut st = self.inner.lock().await;
        let mut items = Vec::with_capacity(AddonKind::ALL.len());
        for kind in AddonKind::ALL {
            let bin_info = resolve_addon_binary_in(&self.addons_dir, kind);
            let cur = st
                .statuses
                .get(&kind)
                .cloned()
                .unwrap_or(AddonStatus::NotInstalled);
            let effective = match cur {
                AddonStatus::Downloading { .. }
                | AddonStatus::Starting
                | AddonStatus::Running { .. }
                | AddonStatus::AuthRequired { .. }
                | AddonStatus::Error { .. } => cur,
                AddonStatus::Installed | AddonStatus::NotInstalled => {
                    if bin_info.is_some() {
                        AddonStatus::Installed
                    } else {
                        AddonStatus::NotInstalled
                    }
                }
            };
            st.statuses.insert(kind, effective.clone());
            let (source, binary_path) = match bin_info {
                Some((p, src)) => (src, Some(p.display().to_string())),
                None => ("none", None),
            };
            let recent_logs: Vec<String> = st
                .procs
                .get(&kind)
                .map(|p| {
                    p.logs
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .iter()
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();

            let (public_url, mcp_url, mcp_path_url) = match &effective {
                AddonStatus::Running { public_url } if public_url.starts_with("http") => {
                    let base = public_url.trim_end_matches('/');
                    let m = format!("{}/mcp", base);
                    let mp = mcp_token
                        .filter(|t| !t.trim().is_empty())
                        .map(|t| format!("{}/mcp/{}", base, t));
                    (Some(base.to_string()), Some(m), mp)
                }
                _ => (None, None, None),
            };

            items.push(json!({
                "id": kind.id(),
                "display_name": kind.display_name(),
                "approx_size": kind.approx_size_label(),
                "source": source,
                "binary_path": binary_path,
                "status": effective,
                "public_url": public_url,
                "mcp_url": mcp_url,
                "mcp_path_url": mcp_path_url,
                "recent_logs": recent_logs,
            }));
        }

        let cfg = &st.config;
        json!({
            "addons_dir": self.addons_dir.display().to_string(),
            "local_port": self.local_port(),
            "platform": format!("{}/{}", std::env::consts::OS, std::env::consts::ARCH),
            "config": {
                "has_cf_tunnel_token": !cfg.cf_tunnel_token.is_empty(),
                "has_ngrok_authtoken": !cfg.ngrok_authtoken.is_empty(),
                "ngrok_domain": cfg.ngrok_domain,
                "has_ts_authkey": !cfg.ts_authkey.is_empty(),
                "ts_hostname": cfg.ts_hostname,
                "ts_funnel_enabled": cfg.ts_funnel_enabled,
            },
            "addons": items,
        })
    }

    pub async fn install(&self, kind: AddonKind) -> Result<PathBuf> {
        let spec = kind.download_spec()?;
        {
            let mut st = self.inner.lock().await;
            if matches!(st.statuses.get(&kind), Some(AddonStatus::Downloading { .. })) {
                return Err(anyhow!("{} is already downloading", kind.display_name()));
            }
            st.statuses
                .insert(kind, AddonStatus::Downloading { percent: 0 });
        }
        self.emit_status_event(kind, &AddonStatus::Downloading { percent: 0 });

        let res = self.download_and_extract_inner(kind, spec).await;
        match res {
            Ok(path) => {
                let mut st = self.inner.lock().await;
                st.statuses.insert(kind, AddonStatus::Installed);
                drop(st);
                self.emit_status_event(kind, &AddonStatus::Installed);
                tracing::info!("Installed addon {} to {}", kind.id(), path.display());
                Ok(path)
            }
            Err(e) => {
                let msg = e.to_string();
                let err_st = AddonStatus::Error {
                    message: msg.clone(),
                };
                let mut st = self.inner.lock().await;
                st.statuses.insert(kind, err_st.clone());
                drop(st);
                self.emit_status_event(kind, &err_st);
                tracing::warn!("Addon {} install failed: {}", kind.id(), msg);
                Err(e)
            }
        }
    }

    async fn download_and_extract_inner(
        &self,
        kind: AddonKind,
        spec: DownloadSpec,
    ) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.addons_dir)
            .with_context(|| format!("Failed creating {}", self.addons_dir.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                &self.addons_dir,
                std::fs::Permissions::from_mode(0o700),
            );
        }

        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(300))
            .user_agent(concat!("PraxLink/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("Failed constructing HTTP client")?;

        let mut resp = client
            .get(&spec.url)
            .send()
            .await
            .with_context(|| format!("Failed downloading {}", spec.url))?;
        if !resp.status().is_success() {
            return Err(anyhow!(
                "HTTP {} downloading {}",
                resp.status().as_u16(),
                kind.display_name()
            ));
        }

        let total = resp.content_length().unwrap_or(0);
        let tmp_id = Uuid::new_v4().simple().to_string();
        let raw_ext = spec.archive_ext.unwrap_or("bin");
        let raw_path = self
            .addons_dir
            .join(format!(".tmp-{}-{}.{}", kind.id(), tmp_id, raw_ext));
        let mut out_file = tokio::fs::File::create(&raw_path)
            .await
            .with_context(|| format!("Failed creating temp file {}", raw_path.display()))?;

        let mut downloaded: u64 = 0;
        let mut last_pct: u8 = 0;
        while let Some(chunk) = resp
            .chunk()
            .await
            .context("Network error while streaming addon binary")?
        {
            out_file
                .write_all(&chunk)
                .await
                .context("Failed writing addon chunk to disk")?;
            downloaded += chunk.len() as u64;
            if total > 0 {
                let pct = ((downloaded.saturating_mul(100)) / total).min(99) as u8;
                if pct >= last_pct.saturating_add(5) || (pct == 99 && last_pct < 99) {
                    last_pct = pct;
                    let mut st = self.inner.lock().await;
                    st.statuses
                        .insert(kind, AddonStatus::Downloading { percent: pct });
                    drop(st);
                    self.emit_status_event(kind, &AddonStatus::Downloading { percent: pct });
                }
            }
        }
        out_file.flush().await?;
        drop(out_file);

        let dst_path = self.addons_dir.join(kind.bin_filename());
        let extract_res: Result<()> = async {
            if let Some(member) = spec.archive_member {
                let extract_dir = self
                    .addons_dir
                    .join(format!(".extract-{}-{}", kind.id(), tmp_id));
                std::fs::create_dir_all(&extract_dir)?;
                let extract_out = extract_archive(&raw_path, spec.archive_ext, &extract_dir).await;
                if let Err(e) = extract_out {
                    let _ = std::fs::remove_dir_all(&extract_dir);
                    return Err(e);
                }
                let found = find_extracted_binary(&extract_dir, member).ok_or_else(|| {
                    anyhow!(
                        "Binary '{}' not found inside downloaded archive for {}",
                        member,
                        kind.display_name()
                    )
                })?;
                verify_executable_magic(&found)?;
                if dst_path.exists() {
                    let _ = std::fs::remove_file(&dst_path);
                }
                std::fs::rename(&found, &dst_path)
                    .or_else(|_| std::fs::copy(&found, &dst_path).map(|_| ()))?;
                let _ = std::fs::remove_dir_all(&extract_dir);
            } else {
                verify_executable_magic(&raw_path)?;
                if dst_path.exists() {
                    let _ = std::fs::remove_file(&dst_path);
                }
                std::fs::rename(&raw_path, &dst_path)
                    .or_else(|_| std::fs::copy(&raw_path, &dst_path).map(|_| ()))?;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&dst_path, std::fs::Permissions::from_mode(0o755))?;
            }
            Ok(())
        }
        .await;

        let _ = std::fs::remove_file(&raw_path);
        extract_res?;
        Ok(dst_path)
    }

    pub async fn start(&self, kind: AddonKind) -> Result<AddonStatus> {
        let Some((bin_path, _source)) = self.resolve_binary(kind) else {
            return Err(anyhow!(
                "{} is not installed. Download it first.",
                kind.display_name()
            ));
        };

        self.stop(kind).await;

        let cfg = {
            let mut st = self.inner.lock().await;
            st.statuses.insert(kind, AddonStatus::Starting);
            st.config.clone()
        };
        self.emit_status_event(kind, &AddonStatus::Starting);

        let port = self.local_port();
        std::fs::create_dir_all(&self.addons_dir).ok();

        let mut cmd = Command::new(&bin_path);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        match kind {
            AddonKind::Cloudflared => {
                let token = cfg.cf_tunnel_token.trim();
                if !token.is_empty() {
                    cmd.args(["tunnel", "--no-autoupdate", "run", "--token", token]);
                } else {
                    cmd.args(["tunnel", "--no-autoupdate", "--url"])
                        .arg(format!("http://127.0.0.1:{}", port));
                }
            }
            AddonKind::Ngrok => {
                let token = cfg.ngrok_authtoken.trim();
                if token.is_empty() {
                    let err_st = AddonStatus::Error {
                        message: "ngrok Authtoken required".to_string(),
                    };
                    self.inner.lock().await.statuses.insert(kind, err_st.clone());
                    self.emit_status_event(kind, &err_st);
                    return Err(anyhow!("Please configure ngrok Authtoken first"));
                }
                let yml_path = self.addons_dir.join("ngrok.yml");
                let yml_content = format!("version: \"2\"\nauthtoken: {}\n", token);
                std::fs::write(&yml_path, yml_content)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &yml_path,
                        std::fs::Permissions::from_mode(0o600),
                    );
                }
                cmd.arg("http");
                let domain = cfg.ngrok_domain.trim();
                if !domain.is_empty() {
                    cmd.arg(format!("--domain={}", domain));
                }
                cmd.arg("--config")
                    .arg(&yml_path)
                    .args(["--log", "stdout"])
                    .arg(port.to_string());
            }
            AddonKind::Tsbridge => {
                let state_dir = self.addons_dir.join("tsbridge-state");
                std::fs::create_dir_all(&state_dir)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(
                        &state_dir,
                        std::fs::Permissions::from_mode(0o700),
                    );
                }
                let hostname = if cfg.ts_hostname.trim().is_empty() {
                    default_ts_hostname()
                } else {
                    cfg.ts_hostname.trim().to_string()
                };
                cmd.arg("--target")
                    .arg(format!("http://127.0.0.1:{}", port))
                    .arg("--state")
                    .arg(&state_dir)
                    .arg("--hostname")
                    .arg(&hostname);
                if cfg.ts_funnel_enabled {
                    cmd.arg("--funnel");
                }
                let authkey = cfg.ts_authkey.trim();
                if !authkey.is_empty() {
                    cmd.args(["--authkey", authkey]);
                }
            }
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let err_st = AddonStatus::Error {
                    message: format!("Failed to spawn {}: {}", bin_path.display(), e),
                };
                self.inner.lock().await.statuses.insert(kind, err_st.clone());
                self.emit_status_event(kind, &err_st);
                return Err(anyhow!("Failed to spawn {}: {}", kind.display_name(), e));
            }
        };

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let logs = Arc::new(StdMutex::new(VecDeque::with_capacity(MAX_LOG_LINES)));

        let generation = {
            let mut st = self.inner.lock().await;
            let g = st.next_gen;
            st.next_gen += 1;
            st.procs.insert(
                kind,
                RunningProc {
                    generation: g,
                    child,
                    logs: logs.clone(),
                },
            );
            g
        };

        if let Some(out) = stdout {
            let mgr = self.clone();
            let logs_c = logs.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(out).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    mgr.handle_output_line(kind, generation, &logs_c, line).await;
                }
            });
        }
        if let Some(err) = stderr {
            let mgr = self.clone();
            let logs_c = logs.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(err).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    mgr.handle_output_line(kind, generation, &logs_c, line).await;
                }
            });
        }

        let deadline = tokio::time::Instant::now() + Duration::from_secs(18);
        let ngrok_client = if kind == AddonKind::Ngrok {
            reqwest::Client::builder()
                .timeout(Duration::from_secs(2))
                .build()
                .ok()
        } else {
            None
        };

        loop {
            tokio::time::sleep(Duration::from_millis(600)).await;

            if kind == AddonKind::Ngrok {
                if let Some(ref client) = ngrok_client {
                    if let Some(url) = poll_ngrok_local_api(client).await {
                        self.set_status_if_gen(
                            kind,
                            generation,
                            AddonStatus::Running { public_url: url },
                        )
                        .await;
                    }
                }
            }

            let mut st = self.inner.lock().await;
            let same_gen = st
                .procs
                .get(&kind)
                .map(|p| p.generation == generation)
                .unwrap_or(false);
            if !same_gen {
                return Ok(st
                    .statuses
                    .get(&kind)
                    .cloned()
                    .unwrap_or(AddonStatus::Installed));
            }

            if let Some(proc_entry) = st.procs.get_mut(&kind) {
                if let Ok(Some(exit_status)) = proc_entry.child.try_wait() {
                    let tail = proc_entry
                        .logs
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .iter()
                        .rev()
                        .take(5)
                        .cloned()
                        .collect::<Vec<_>>()
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join(" | ");
                    st.procs.remove(&kind);
                    let msg = if tail.is_empty() {
                        format!("Process exited early ({})", exit_status)
                    } else {
                        tail.chars().take(220).collect()
                    };
                    let err_st = AddonStatus::Error { message: msg };
                    st.statuses.insert(kind, err_st.clone());
                    drop(st);
                    self.emit_status_event(kind, &err_st);
                    return Ok(err_st);
                }
            }

            let cur = st
                .statuses
                .get(&kind)
                .cloned()
                .unwrap_or(AddonStatus::Starting);
            match cur {
                AddonStatus::Running { .. }
                | AddonStatus::AuthRequired { .. }
                | AddonStatus::Error { .. } => {
                    return Ok(cur);
                }
                _ => {}
            }
            drop(st);

            if tokio::time::Instant::now() >= deadline {
                let fallback = AddonStatus::Running {
                    public_url: "Running (check logs for URL)".to_string(),
                };
                self.set_status_if_gen(kind, generation, fallback.clone())
                    .await;
                return Ok(fallback);
            }
        }
    }

    async fn handle_output_line(
        &self,
        kind: AddonKind,
        generation: u64,
        logs: &Arc<StdMutex<VecDeque<String>>>,
        line: String,
    ) {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            let mut buf = logs.lock().unwrap_or_else(|e| e.into_inner());
            if buf.len() >= MAX_LOG_LINES {
                buf.pop_front();
            }
            buf.push_back(trimmed.chars().take(240).collect());
        }

        let next_status = match kind {
            AddonKind::Tsbridge => {
                if let Some(url) = extract_tsbridge_url(&line) {
                    Some(AddonStatus::Running { public_url: url })
                } else {
                    extract_tsbridge_login_url(&line)
                        .map(|login_url| AddonStatus::AuthRequired { login_url })
                }
            }
            AddonKind::Cloudflared => {
                if let Some(url) = extract_trycloudflare_url(&line) {
                    Some(AddonStatus::Running { public_url: url })
                } else if line.contains("Registered tunnel connection") {
                    Some(AddonStatus::Running {
                        public_url: "Named Tunnel Connected".to_string(),
                    })
                } else {
                    None
                }
            }
            AddonKind::Ngrok => {
                extract_ngrok_url(&line).map(|public_url| AddonStatus::Running { public_url })
            }
        };

        if let Some(status) = next_status {
            self.set_status_if_gen(kind, generation, status).await;
        }
    }

    async fn set_status_if_gen(&self, kind: AddonKind, generation: u64, status: AddonStatus) {
        let updated = {
            let mut st = self.inner.lock().await;
            let matches = st
                .procs
                .get(&kind)
                .map(|p| p.generation == generation)
                .unwrap_or(false);
            if matches {
                let cur = st.statuses.get(&kind);
                let skip = matches!(
                    (cur, &status),
                    (
                        Some(AddonStatus::Running { public_url: existing }),
                        AddonStatus::Running { public_url: incoming }
                    ) if existing.starts_with("http") && !incoming.starts_with("http")
                );
                if !skip {
                    st.statuses.insert(kind, status.clone());
                    true
                } else {
                    false
                }
            } else {
                false
            }
        };
        if updated {
            self.emit_status_event(kind, &status);
        }
    }

    pub async fn stop(&self, kind: AddonKind) {
        let proc_opt = {
            let mut st = self.inner.lock().await;
            st.procs.remove(&kind)
        };
        if let Some(mut proc_entry) = proc_opt {
            let _ = proc_entry.child.kill().await;
            let _ = proc_entry.child.wait().await;
        }
        let next = if self.resolve_binary(kind).is_some() {
            AddonStatus::Installed
        } else {
            AddonStatus::NotInstalled
        };
        {
            let mut st = self.inner.lock().await;
            st.statuses.insert(kind, next.clone());
        }
        self.emit_status_event(kind, &next);
    }

    pub async fn stop_all(&self) {
        for kind in AddonKind::ALL {
            let has_proc = self.inner.lock().await.procs.contains_key(&kind);
            if has_proc {
                self.stop(kind).await;
            }
        }
    }

    pub async fn uninstall(&self, kind: AddonKind) -> Result<()> {
        self.stop(kind).await;
        let managed_bin = self.addons_dir.join(kind.bin_filename());
        if managed_bin.exists() {
            std::fs::remove_file(&managed_bin)
                .with_context(|| format!("Failed deleting {}", managed_bin.display()))?;
        }
        if kind == AddonKind::Tsbridge {
            let state_dir = self.addons_dir.join("tsbridge-state");
            if state_dir.exists() {
                let _ = std::fs::remove_dir_all(&state_dir);
            }
        } else if kind == AddonKind::Ngrok {
            let yml = self.addons_dir.join("ngrok.yml");
            if yml.exists() {
                let _ = std::fs::remove_file(&yml);
            }
        }
        let next = if self.resolve_binary(kind).is_some() {
            AddonStatus::Installed
        } else {
            AddonStatus::NotInstalled
        };
        self.inner.lock().await.statuses.insert(kind, next.clone());
        self.emit_status_event(kind, &next);
        Ok(())
    }
}

fn resolve_addon_binary_in(addons_dir: &Path, kind: AddonKind) -> Option<(PathBuf, &'static str)> {
    let managed = addons_dir.join(kind.bin_filename());
    if managed.is_file() {
        return Some((managed, "managed"));
    }
    if let Some(sys_path) = find_in_path(kind.bin_filename()) {
        return Some((sys_path, "system"));
    }
    None
}

fn find_in_path(bin_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

async fn extract_archive(archive_path: &Path, ext: Option<&str>, out_dir: &Path) -> Result<()> {
    let status = Command::new("tar")
        .arg("-xf")
        .arg(archive_path)
        .arg("-C")
        .arg(out_dir)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await;
    match status {
        Ok(out) if out.status.success() => return Ok(()),
        Ok(out) if ext == Some("zip") => {
            let unzip_out = Command::new("unzip")
                .arg("-oq")
                .arg(archive_path)
                .arg("-d")
                .arg(out_dir)
                .output()
                .await;
            if let Ok(uo) = unzip_out {
                if uo.status.success() {
                    return Ok(());
                }
            }
            let err = String::from_utf8_lossy(&out.stderr);
            Err(anyhow!("Failed extracting archive: {}", err.trim()))
        }
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(anyhow!("tar extraction failed: {}", err.trim()))
        }
        Err(e) => Err(anyhow!("Failed executing system tar command: {}", e)),
    }
}

fn find_extracted_binary(dir: &Path, target_name: &str) -> Option<PathBuf> {
    let direct = dir.join(target_name);
    if direct.is_file() {
        return Some(direct);
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return None;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() && p.file_name().and_then(|n| n.to_str()) == Some(target_name) {
            return Some(p);
        }
        if p.is_dir() {
            if let Some(found) = find_extracted_binary(&p, target_name) {
                return Some(found);
            }
        }
    }
    None
}

fn verify_executable_magic(path: &Path) -> Result<()> {
    let meta = std::fs::metadata(path)?;
    if meta.len() < 1024 {
        return Err(anyhow!("Downloaded binary is empty or corrupt (<1KB)"));
    }
    let mut f = std::fs::File::open(path)?;
    let mut magic = [0u8; 4];
    use std::io::Read;
    f.read_exact(&mut magic)?;

    #[cfg(target_os = "linux")]
    {
        if magic != [0x7F, b'E', b'L', b'F'] {
            return Err(anyhow!("Downloaded file is not a valid Linux ELF binary"));
        }
    }
    #[cfg(target_os = "windows")]
    {
        if magic[0] != b'M' || magic[1] != b'Z' {
            return Err(anyhow!(
                "Downloaded file is not a valid Windows PE executable"
            ));
        }
    }
    #[cfg(target_os = "macos")]
    {
        let valid = matches!(
            magic,
            [0xCF, 0xFA, 0xED, 0xFE]
                | [0xFE, 0xED, 0xFA, 0xCF]
                | [0xCA, 0xFE, 0xBA, 0xBE]
                | [0xBE, 0xBA, 0xFE, 0xCA]
        );
        if !valid {
            return Err(anyhow!(
                "Downloaded file is not a valid macOS Mach-O binary"
            ));
        }
    }
    Ok(())
}

async fn poll_ngrok_local_api(client: &reqwest::Client) -> Option<String> {
    let resp = client
        .get("http://127.0.0.1:4040/api/tunnels")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = resp.json().await.ok()?;
    let tunnels = v.get("tunnels")?.as_array()?;
    for t in tunnels {
        if let Some(u) = t.get("public_url").and_then(|x| x.as_str()) {
            if u.starts_with("https://") {
                return Some(u.to_string());
            }
        }
    }
    None
}

pub fn extract_tsbridge_url(line: &str) -> Option<String> {
    let idx = line.find("TSBRIDGE_URL=")?;
    let rest = &line[idx + "TSBRIDGE_URL=".len()..];
    let url = rest.split_whitespace().next()?.trim();
    if url.starts_with("http://") || url.starts_with("https://") {
        Some(url.to_string())
    } else {
        None
    }
}

pub fn extract_tsbridge_login_url(line: &str) -> Option<String> {
    let idx = line.find("TSBRIDGE_LOGIN=")?;
    let rest = &line[idx + "TSBRIDGE_LOGIN=".len()..];
    let url = rest.split_whitespace().next()?.trim();
    if url.starts_with("https://") {
        Some(url.to_string())
    } else {
        None
    }
}

pub fn extract_trycloudflare_url(line: &str) -> Option<String> {
    let idx = line.find("https://")?;
    for part in line[idx..].split_whitespace() {
        let cleaned = part.trim_matches(|c: char| matches!(c, '|' | '"' | '\'' | ',' | ')' | ']'));
        if cleaned.starts_with("https://") && cleaned.contains(".trycloudflare.com") {
            return Some(cleaned.to_string());
        }
    }
    None
}

pub fn extract_ngrok_url(line: &str) -> Option<String> {
    let mut search = line;
    while let Some(idx) = search.find("https://") {
        let tail = &search[idx..];
        let token = tail
            .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ')' | ']'))
            .next()
            .unwrap_or("");
        if token.contains(".ngrok") {
            return Some(token.to_string());
        }
        search = &tail["https://".len()..];
    }
    None
}

// =========================================================================
// HTTP API Handlers (mounted under /api/* protected by require_local_or_bearer)
// =========================================================================

pub async fn handle_list_addons(State(state): State<HubState>) -> Json<Value> {
    Json(
        state
            .addons
            .list_snapshot(Some(&state.auth.mcp_token))
            .await,
    )
}

pub async fn handle_install_addon(
    State(state): State<HubState>,
    AxumPath(id): AxumPath<String>,
) -> Result<(StatusCode, Json<Value>), (StatusCode, Json<Value>)> {
    let Some(kind) = AddonKind::parse(&id) else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("Unknown addon '{}'", id) })),
        ));
    };
    if let Err(e) = kind.download_spec() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        ));
    }
    let mgr = state.addons.clone();
    tokio::spawn(async move {
        let _ = mgr.install(kind).await;
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    Ok((
        StatusCode::ACCEPTED,
        Json(
            state
                .addons
                .list_snapshot(Some(&state.auth.mcp_token))
                .await,
        ),
    ))
}

pub async fn handle_update_addon_config(
    State(state): State<HubState>,
    AxumPath(id): AxumPath<String>,
    Json(patch): Json<AddonConfigPatch>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    if AddonKind::parse(&id).is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("Unknown addon '{}'", id) })),
        ));
    }
    state.addons.update_config(patch).await;
    Ok(Json(
        state
            .addons
            .list_snapshot(Some(&state.auth.mcp_token))
            .await,
    ))
}

pub async fn handle_start_addon(
    State(state): State<HubState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let Some(kind) = AddonKind::parse(&id) else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("Unknown addon '{}'", id) })),
        ));
    };
    match state.addons.start(kind).await {
        Ok(_) => Ok(Json(
            state
                .addons
                .list_snapshot(Some(&state.auth.mcp_token))
                .await,
        )),
        Err(e) => Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )),
    }
}

pub async fn handle_stop_addon(
    State(state): State<HubState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let Some(kind) = AddonKind::parse(&id) else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("Unknown addon '{}'", id) })),
        ));
    };
    state.addons.stop(kind).await;
    Ok(Json(
        state
            .addons
            .list_snapshot(Some(&state.auth.mcp_token))
            .await,
    ))
}

pub async fn handle_uninstall_addon(
    State(state): State<HubState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let Some(kind) = AddonKind::parse(&id) else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": format!("Unknown addon '{}'", id) })),
        ));
    };
    match state.addons.uninstall(kind).await {
        Ok(()) => Ok(Json(
            state
                .addons
                .list_snapshot(Some(&state.auth.mcp_token))
                .await,
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_tunnel_urls_accurately() {
        let ts_url = "https://praxlink-pc.tail1234.ts.net".to_string();
        assert_eq!(
            extract_tsbridge_url(&format!("TSBRIDGE_URL={}", ts_url)),
            Some(ts_url)
        );
        let ts_login = "https://login.tailscale.invalid/a/123456".to_string();
        assert_eq!(
            extract_tsbridge_login_url(&format!("TSBRIDGE_LOGIN={}", ts_login)),
            Some(ts_login)
        );
        let cf_url = "https://bright-forest-1234.trycloudflare.com".to_string();
        assert_eq!(
            extract_trycloudflare_url(&format!("2026-12-26 INF |  {}  |", cf_url)),
            Some(cf_url)
        );
        let ng_url = "https://my-host.ngrok-free.app".to_string();
        assert_eq!(
            extract_ngrok_url(&format!(
                "t=2026-12-26 lvl=info msg=\"started tunnel\" url={}",
                ng_url
            )),
            Some(ng_url)
        );
    }

    #[test]
    fn download_specs_cover_desktop_platforms() {
        for (os, arch) in [
            ("linux", "x86_64"),
            ("linux", "aarch64"),
            ("windows", "x86_64"),
            ("macos", "aarch64"),
            ("macos", "x86_64"),
        ] {
            for kind in AddonKind::ALL {
                let spec = kind.download_spec_for(os, arch).unwrap();
                assert!(spec.url.starts_with("https://"));
            }
        }
    }

    #[tokio::test]
    async fn config_persists_to_sqlite_and_masks_secrets() {
        let storage = Storage::connect("sqlite::memory:").await.unwrap();
        let tmp_dir = std::env::temp_dir().join(format!("pl_addons_{}", Uuid::new_v4().simple()));
        let mgr = AddonManager::with_dir(tmp_dir.clone(), 8765, Some(storage.clone()), None);
        mgr.update_config(AddonConfigPatch {
            cf_tunnel_token: Some("cf-secret".to_string()),
            ngrok_authtoken: Some("ng-secret".to_string()),
            ngrok_domain: Some("demo.ngrok-free.app".to_string()),
            ts_authkey: Some("tskey-auth-xxx".to_string()),
            ts_hostname: Some("my-dev-box".to_string()),
            ts_funnel_enabled: Some(true),
        })
        .await;

        let mgr2 = AddonManager::with_dir(tmp_dir.clone(), 8765, Some(storage), None);
        mgr2.load_persisted_config().await;
        let snap = mgr2.list_snapshot(Some("mcp-tok")).await;
        assert_eq!(snap["config"]["has_cf_tunnel_token"], true);
        assert_eq!(snap["config"]["has_ngrok_authtoken"], true);
        assert_eq!(snap["config"]["has_ts_authkey"], true);
        assert_eq!(snap["config"]["ngrok_domain"], "demo.ngrok-free.app");
        assert_eq!(snap["config"]["ts_hostname"], "my-dev-box");
        assert_eq!(snap["config"]["ts_funnel_enabled"], true);
        assert!(!snap.to_string().contains("cf-secret"));
        assert!(!snap.to_string().contains("ng-secret"));
        assert!(!snap.to_string().contains("tskey-auth-xxx"));
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}

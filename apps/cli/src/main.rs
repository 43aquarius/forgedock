use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use fd_core::PolicyEngine;
use fd_hub::{approval::ApprovalManager, build_router, events::ConsoleEvent, mesh::NodeRegistry, HubState};
use fd_mcp_proxy::{
    skills::SkillLoader,
    upstream::{load_mcp_config, McpAggregator, UpstreamServerConfig},
};
use fd_runner::{run_node_loop, RunnerConfig};
use fd_storage::Storage;
use fd_tools_dev::job::{JobManager, JobOutputLine};
use std::{collections::HashMap, net::SocketAddr, path::PathBuf, sync::Arc};
use tokio::sync::broadcast;
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(
    name = "forgedock",
    version,
    about = "Engineering-grade Multi-Node MCP Runtime"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Local {
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long, default_value = "127.0.0.1:8765")]
        listen: SocketAddr,
        #[arg(long, env = "FORGEDOCK_TOKEN", default_value = "dev-token-change-me")]
        token: String,
        #[arg(long, default_value = ".forgedock/skills")]
        skills_dir: PathBuf,
        /// Optional JSON file listing upstream stdio MCP servers to mount ({"mcpServers": {...}})
        #[arg(long)]
        mcp_config: Option<PathBuf>,
        /// Mount external `agent-desktop mcp` binary from PATH as an upstream MCP server
        #[arg(long, default_value_t = false)]
        enable_desktop: bool,
    },
    Hub {
        #[arg(long, default_value = "0.0.0.0:8765")]
        listen: SocketAddr,
        #[arg(long, env = "FORGEDOCK_TOKEN")]
        token: String,
        #[arg(long, default_value = ".forgedock/skills")]
        skills_dir: PathBuf,
        /// Optional JSON file listing upstream stdio MCP servers to mount ({"mcpServers": {...}})
        #[arg(long)]
        mcp_config: Option<PathBuf>,
        /// Mount external `agent-desktop mcp` binary from PATH as an upstream MCP server
        #[arg(long, default_value_t = false)]
        enable_desktop: bool,
    },
    Node {
        #[arg(long)]
        hub: String,
        #[arg(long)]
        id: String,
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
        #[arg(long, env = "FORGEDOCK_TOKEN")]
        token: String,
    },
}

fn normalize_workspace(path: PathBuf) -> Result<PathBuf> {
    let canon = path
        .canonicalize()
        .with_context(|| format!("Workspace directory not found: {}", path.display()))?;
    #[cfg(windows)]
    {
        let s = canon.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            return Ok(PathBuf::from(stripped));
        }
    }
    Ok(canon)
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,hyper=warn")),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Commands::Local {
            workspace,
            listen,
            token,
            skills_dir,
            mcp_config,
            enable_desktop,
        } => {
            let ws = normalize_workspace(workspace)?;
            start_hub("local", ws, listen, token, skills_dir, mcp_config, enable_desktop).await?;
        }
        Commands::Hub {
            listen,
            token,
            skills_dir,
            mcp_config,
            enable_desktop,
        } => {
            let ws = normalize_workspace(std::env::current_dir()?)?;
            start_hub("hub", ws, listen, token, skills_dir, mcp_config, enable_desktop).await?;
        }
        Commands::Node { hub, id, workspace, token } => {
            let ws = normalize_workspace(workspace)?;
            let flavor = if fd_tools_desktop::is_embedded() {
                "full (embedded-desktop)"
            } else {
                "standard"
            };
            if let Err(e) = fd_tools_desktop::init_desktop_runtime() {
                tracing::warn!("Desktop runtime init warning: {}", e);
            }
            let exe_display = std::env::current_exe()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|_| "unknown".to_string());
            println!("ForgeDock v{} [node | {}]", env!("CARGO_PKG_VERSION"), flavor);
            println!("  Node ID   : {}", id);
            println!("  Hub URL   : {}", hub);
            println!("  PID       : {}", std::process::id());
    println!("  Binary    : {}", exe_display);
            println!("  Workspace : {}", ws.display());
            println!("Connecting to Hub... (Press Ctrl+C to stop)");
            run_node_loop(RunnerConfig {
                hub_ws_url: hub,
                node_id: id,
                token,
                workspace_root: ws,
            })
            .await?;
        }
    }
    Ok(())
}

async fn start_hub(
    mode: &str,
    workspace_root: PathBuf,
    listen: SocketAddr,
    token: String,
    skills_dir: PathBuf,
    mcp_config: Option<PathBuf>,
    enable_desktop: bool,
) -> Result<()> {
    if let Err(e) = fd_tools_desktop::init_desktop_runtime() {
        tracing::warn!("Desktop runtime init warning: {}", e);
    }
    let exe_display = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "unknown".to_string());
    let db_display = std::env::current_dir()
        .map(|d| d.join("forgedock.db").display().to_string())
        .unwrap_or_else(|_| "forgedock.db".to_string());
    let skills_display = skills_dir.display().to_string();
    let storage = Storage::connect("sqlite://forgedock.db?mode=rwc")
        .await
        .context("Failed to initialize SQLite storage (forgedock.db)")?;
    let (event_tx, _) = broadcast::channel::<ConsoleEvent>(512);
    let (job_log_tx, mut job_log_rx) = broadcast::channel::<(String, JobOutputLine)>(512);

    let tx_clone = event_tx.clone();
    tokio::spawn(async move {
        while let Ok((job_id, line)) = job_log_rx.recv().await {
            let _ = tx_clone.send(ConsoleEvent::JobLog {
                job_id,
                seq: line.seq,
                stream: line.stream,
                text: line.text,
            });
        }
    });

    let mcp_proxy = McpAggregator::default();

    if let Some(cfg_path) = mcp_config {
        let servers = load_mcp_config(&cfg_path)?;
        for srv in servers {
            let srv_id = srv.id.clone();
            match mcp_proxy.mount(srv).await {
                Ok(()) => tracing::info!("Mounted upstream MCP server '{}'", srv_id),
                Err(e) => tracing::warn!("Failed to mount upstream MCP '{}': {}", srv_id, e),
            }
        }
    }

    if enable_desktop {
        let cfg = UpstreamServerConfig {
            id: "agent_desktop".to_string(),
            command: "agent-desktop".to_string(),
            args: vec!["mcp".to_string()],
            env: HashMap::new(),
        };
        match mcp_proxy.mount(cfg).await {
            Ok(()) => tracing::info!("Mounted external 'agent-desktop mcp' upstream server"),
            Err(e) => tracing::warn!(
                "Could not mount 'agent-desktop mcp' (is agent-desktop installed in PATH?): {}",
                e
            ),
        }
    }

    let mounted = mcp_proxy.mounted_ids().await;
    let flavor = if fd_tools_desktop::is_embedded() {
        "full (embedded-desktop)"
    } else {
        "standard"
    };

    let ws_display = workspace_root.display().to_string();
    let state = HubState {
        workspace_root,
        bearer_token: token,
        storage,
        policy: Arc::new(PolicyEngine::default()),
        jobs: JobManager::new(Some(job_log_tx)),
        nodes: NodeRegistry::default(),
        approvals: ApprovalManager::default(),
        skills: SkillLoader::new(skills_dir),
        mcp_proxy,
        event_tx,
    };

    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("Failed to bind address {} (is the port already in use?)", listen))?;

    println!("============================================================");
    println!(
        "  ForgeDock v{} [{} | {} mode] is running!",
        env!("CARGO_PKG_VERSION"),
        flavor,
        mode
    );
    println!("  Console   : http://{}/", listen);
    println!("  Health    : http://{}/health", listen);
    println!("  MCP URL   : http://{}/mcp  (Bearer Header)", listen);
    println!("  MCP Web   : http://{}/mcp/<YOUR_TOKEN>  (Path Auth)", listen);
    println!("  PID       : {}", std::process::id());
    println!("  Binary    : {}", exe_display);
    println!("  Database  : {}", db_display);
    println!("  Skills    : {}", skills_display);
    println!("  Workspace : {}", ws_display);
    if fd_tools_desktop::is_embedded() {
        println!("  Desktop   : Built-in Accessibility Tree (8 desktop_* tools)");
    }
    if !mounted.is_empty() {
        println!("  Upstream  : {}", mounted.join(", "));
    }
    println!("  Press Ctrl+C to stop.");
    println!("============================================================");

    tracing::info!("Server ready on http://{}", listen);
    axum::serve(listener, app).await?;
    Ok(())
}

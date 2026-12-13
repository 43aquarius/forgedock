use anyhow::{bail, Result};
use serde_json::Value;

pub const fn is_embedded() -> bool {
    cfg!(feature = "embedded")
}

/// Initialize OS desktop automation runtime (idempotent, safe to call multiple times).
/// On Windows, registers process-wide COM MTA via `CoIncrementMTAUsage`, sets
/// Per-Monitor-V2 DPI awareness, and installs the Windows private-file backend so
/// Tokio worker threads can create bounded `CUIAutomation8` clients without `CO_E_NOTINITIALIZED`.
pub fn init_desktop_runtime() -> Result<()> {
    #[cfg(all(feature = "embedded", target_os = "windows"))]
    {
        agent_desktop_windows::bootstrap_hosted_library().map_err(|e| {
            anyhow::anyhow!(
                "Windows COM/MTA desktop runtime bootstrap failed: {} (ensure running in an interactive desktop session)",
                e
            )
        })?;
    }
    Ok(())
}

pub fn desktop_tool_schemas() -> Vec<Value> {
    #[cfg(feature = "embedded")]
    {
        use serde_json::json;
        vec![
            json!({
                "name": "desktop_snapshot",
                "description": "Read the OS accessibility tree of a desktop application window and return interactive elements with @snapshot:eN refs.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string", "description": "Target node id (default: local)" },
                        "app": { "type": "string", "description": "Application name (e.g. 'Finder', 'Notepad', 'Chrome')" },
                        "window_id": { "type": "string", "description": "Specific window ID from desktop_list_windows" },
                        "interactive_only": { "type": "boolean", "default": true },
                        "compact": { "type": "boolean", "default": true },
                        "skeleton": { "type": "boolean", "default": false },
                        "max_depth": { "type": "integer", "default": 8, "minimum": 1, "maximum": 20 },
                        "root_ref": { "type": "string", "description": "Optional @snapshot:eN ref to drill into" }
                    }
                }
            }),
            json!({
                "name": "desktop_click",
                "description": "Click a desktop UI element identified by its @snapshot:eN ref from desktop_snapshot.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "ref_id": { "type": "string", "description": "Element ref e.g. '@s8f3k2p9:e8'" },
                        "headed": { "type": "boolean", "default": false, "description": "Bring window to foreground before clicking if background click is unsupported" },
                        "timeout_ms": { "type": "integer" }
                    },
                    "required": ["ref_id"]
                }
            }),
            json!({
                "name": "desktop_type",
                "description": "Type text into a desktop UI element identified by its @snapshot:eN ref.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "ref_id": { "type": "string" },
                        "text": { "type": "string" },
                        "headed": { "type": "boolean", "default": false, "description": "Bring window to foreground before typing" },
                        "timeout_ms": { "type": "integer" }
                    },
                    "required": ["ref_id", "text"]
                }
            }),
            json!({
                "name": "desktop_press",
                "description": "Press a keyboard key or shortcut combo (e.g. 'Enter', 'Ctrl+S', 'Cmd+C') in a target desktop app/window. Pass headed=true with window_id/app to activate and focus the target window before sending keys.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "combo": { "type": "string" },
                        "app": { "type": "string" },
                        "window_id": { "type": "string" },
                        "headed": { "type": "boolean", "default": false, "description": "Activate and focus the target window before sending the key combo" },
                        "force": { "type": "boolean", "default": false }
                    },
                    "required": ["combo"]
                }
            }),
            json!({
                "name": "desktop_list_windows",
                "description": "List accessible desktop windows with window IDs, app names, and titles.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string", "description": "Optional app name filter" }
                    }
                }
            }),
            json!({
                "name": "desktop_list_apps",
                "description": "List running desktop applications visible to the OS accessibility engine.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string", "description": "Optional app name filter" }
                    }
                }
            }),
            json!({
                "name": "desktop_focus_window",
                "description": "Bring a desktop application window to the foreground.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string" },
                        "window_id": { "type": "string" },
                        "title": { "type": "string" }
                    }
                }
            }),
            json!({
                "name": "desktop_close_app",
                "description": "Close a running desktop application (requires L2 human approval).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string" },
                        "window_id": { "type": "string" },
                        "force": { "type": "boolean", "default": false }
                    },
                    "required": ["app"]
                }
            }),
        ]
    }
    #[cfg(not(feature = "embedded"))]
    {
        Vec::new()
    }
}

pub fn is_desktop_tool(name: &str) -> bool {
    matches!(
        name,
        "desktop_snapshot"
            | "desktop_click"
            | "desktop_type"
            | "desktop_press"
            | "desktop_list_windows"
            | "desktop_list_apps"
            | "desktop_focus_window"
            | "desktop_close_app"
    )
}

pub async fn exec_desktop_tool(tool: &str, args: &Value) -> Result<String> {
    #[cfg(feature = "embedded")]
    {
        let tool_owned = tool.to_string();
        let args_owned = args.clone();
        tokio::task::spawn_blocking(move || exec_embedded_sync(&tool_owned, &args_owned))
            .await
            .map_err(|e| anyhow::anyhow!("Desktop task panicked: {}", e))?
    }
    #[cfg(not(feature = "embedded"))]
    {
        let _ = args;
        bail!(
            "Tool '{}' requires ForgeDock Full build (embedded-desktop) or mounting `agent-desktop mcp` via `--enable-desktop`.",
            tool
        )
    }
}

#[cfg(feature = "embedded")]
fn describe_focused_window(adapter: &dyn agent_desktop_core::adapter::PlatformAdapter) -> String {
    let Ok(deadline) = agent_desktop_core::Deadline::standard() else {
        return "unknown".to_string();
    };
    match adapter.focused_window(deadline) {
        Ok(Some(w)) => format!("id='{}', app='{}', title='{}'", w.id, w.app, w.title),
        Ok(None) => "none".to_string(),
        Err(_) => "unavailable".to_string(),
    }
}

#[cfg(feature = "embedded")]
fn exec_embedded_sync(tool: &str, args: &Value) -> Result<String> {
    use agent_desktop_core::{
        adapter::PlatformAdapter,
        commands::{
            click,
            close_app::{self, CloseAppArgs},
            focus_window::{self, FocusWindowArgs},
            helpers::RefArgs,
            list_apps::{self, ListAppsArgs},
            list_windows::{self, ListWindowsArgs},
            press::{self, PressArgs},
            snapshot::{self, SnapshotArgs},
            type_text::{self, TypeArgs},
        },
        context::CommandContext,
        InteractionPolicy, SnapshotSurface,
    };
    use anyhow::Context;

    // Ensure process-wide COM MTA + DPI + private-file backend are initialized before UIA calls.
    init_desktop_runtime()?;

    #[cfg(target_os = "windows")]
    let adapter = agent_desktop_windows::WindowsAdapter::new();
    #[cfg(target_os = "macos")]
    let adapter = agent_desktop_macos::MacOSAdapter::new();
    #[cfg(target_os = "linux")]
    let adapter = agent_desktop_linux::LinuxAdapter::new();

    let headed = args.get("headed").and_then(|v| v.as_bool()).unwrap_or(false);
    let ctx = CommandContext::default().with_headed(headed);
    let adapter_ref: &dyn PlatformAdapter = &adapter;

    let res = match tool {
        "desktop_snapshot" => snapshot::execute(
            SnapshotArgs {
                app: args.get("app").and_then(|v| v.as_str()).map(String::from),
                window_id: args.get("window_id").and_then(|v| v.as_str()).map(String::from),
                max_depth: args.get("max_depth").and_then(|v| v.as_u64()).unwrap_or(8).min(20) as u8,
                include_bounds: false,
                interactive_only: args.get("interactive_only").and_then(|v| v.as_bool()).unwrap_or(true),
                compact: args.get("compact").and_then(|v| v.as_bool()).unwrap_or(true),
                surface: SnapshotSurface::Window,
                skeleton: args.get("skeleton").and_then(|v| v.as_bool()).unwrap_or(false),
                root_ref: args.get("root_ref").and_then(|v| v.as_str()).map(String::from),
                timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
                force_electron_a11y: false,
            },
            adapter_ref,
            &ctx,
        ),
        "desktop_click" => click::execute(
            RefArgs {
                ref_id: args["ref_id"].as_str().context("missing 'ref_id'")?.to_string(),
                timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
            },
            adapter_ref,
            &ctx,
        ),
        "desktop_type" => type_text::execute(
            TypeArgs {
                ref_id: args["ref_id"].as_str().context("missing 'ref_id'")?.to_string(),
                text: args["text"].as_str().context("missing 'text'")?.to_string(),
                timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
                interval_ms: None,
            },
            adapter_ref,
            &ctx,
        ),
        "desktop_press" => press::execute(
            PressArgs {
                combo: args["combo"].as_str().context("missing 'combo'")?.to_string(),
                app: args.get("app").and_then(|v| v.as_str()).map(String::from),
                window_id: args.get("window_id").and_then(|v| v.as_str()).map(String::from),
                force: args.get("force").and_then(|v| v.as_bool()).unwrap_or(false),
            },
            adapter_ref,
            &ctx,
        ),
        "desktop_list_windows" => list_windows::execute(
            ListWindowsArgs {
                app: args.get("app").and_then(|v| v.as_str()).map(String::from),
                timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
            },
            adapter_ref,
        ),
        "desktop_list_apps" => list_apps::execute(
            ListAppsArgs {
                app: args.get("app").and_then(|v| v.as_str()).map(String::from),
                timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
            },
            adapter_ref,
        ),
        "desktop_focus_window" => focus_window::execute(
            FocusWindowArgs {
                window_id: args.get("window_id").and_then(|v| v.as_str()).map(String::from),
                app: args.get("app").and_then(|v| v.as_str()).map(String::from),
                title: args.get("title").and_then(|v| v.as_str()).map(String::from),
            },
            adapter_ref,
            InteractionPolicy::headed(),
        ),
        "desktop_close_app" => close_app::execute(
            CloseAppArgs {
                app: args["app"].as_str().context("missing 'app'")?.to_string(),
                window_id: args.get("window_id").and_then(|v| v.as_str()).map(String::from),
                force: args.get("force").and_then(|v| v.as_bool()).unwrap_or(false),
                policy: InteractionPolicy::headless(),
            },
            adapter_ref,
        ),
        other => bail!("Unknown desktop tool: {}", other),
    };

    match res {
        Ok(val) => Ok(serde_json::to_string_pretty(&val)?),
        Err(err) => {
            if tool == "desktop_press" {
                let focused = describe_focused_window(adapter_ref);
                let has_target = args.get("window_id").is_some() || args.get("app").is_some();
                let extra_hint = if !has_target && !headed {
                    "Policy blocks untargeted key presses in headless mode. Pass 'window_id' or 'app' (and optionally 'headed: true' to activate and focus the window)."
                } else if !headed {
                    "Target window may not hold keyboard focus in background mode. Retry with 'headed: true' alongside 'window_id'/'app' to bring it to foreground and focus before pressing."
                } else {
                    err.suggestion().unwrap_or("Check that the target window is visible and accepts keyboard input.")
                };
                bail!(
                    "[{}] {} | Current focused window: ({}) | Hint: {}",
                    err.code(),
                    err,
                    focused,
                    extra_hint
                );
            }

            if let Some(suggestion) = err.suggestion() {
                bail!("[{}] {} (Hint: {})", err.code(), err, suggestion);
            } else {
                bail!("[{}] {}", err.code(), err);
            }
        }
    }
}

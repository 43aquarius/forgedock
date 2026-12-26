#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use futures_util::StreamExt;
use serde_json::Value;
use std::time::Duration;
use tauri::{
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
    Manager,
};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_notification::NotificationExt;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--minimized"]),
        ))
        .setup(|app| {
            let show_i = MenuItem::with_id(app, "show", "Open PraxLink", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "Quit PraxLink", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

            let _tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("PraxLink (Online)")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                listen_l2_approvals(handle).await;
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running PraxLink desktop application");
}

/// Subscribe to Hub SSE `/api/events` and fire native OS notifications on L2 approval requests.
async fn listen_l2_approvals(app: tauri::AppHandle) {
    let hub_url = std::env::var("PRAXLINK_HUB_URL").or_else(|_| std::env::var("FORGEDOCK_HUB_URL"))
        .unwrap_or_else(|_| "http://127.0.0.1:8765".to_string());
    let sse_url = format!("{}/api/events", hub_url.trim_end_matches('/'));
    let client = reqwest::Client::new();

    loop {
        if let Ok(resp) = client.get(&sse_url).send().await {
            let mut stream = resp.bytes_stream();
            let mut buf = String::new();
            while let Some(Ok(chunk)) = stream.next().await {
                buf.push_str(&String::from_utf8_lossy(&chunk));
                while let Some(pos) = buf.find('\n') {
                    let line = buf.drain(..=pos).collect::<String>();
                    if let Some(json_str) = line.trim().strip_prefix("data:") {
                        if let Ok(ev) = serde_json::from_str::<Value>(json_str.trim()) {
                            if ev.get("type").and_then(|v| v.as_str()) == Some("approval_requested") {
                                let tool = ev.get("tool").and_then(|v| v.as_str()).unwrap_or("unknown");
                                let node = ev.get("node_id").and_then(|v| v.as_str()).unwrap_or("local");
                                let _ = app
                                    .notification()
                                    .builder()
                                    .title("PraxLink L2 Approval Required")
                                    .body(format!("Tool '{}' on node '{}' is paused awaiting your approval.", tool, node))
                                    .show();
                            }
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

#![recursion_limit = "256"]

pub mod guard;

use anyhow::{bail, Result};
use serde_json::{json, Value};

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
        vec![
            json!({
                "name": "desktop_snapshot",
                "description": "Read the OS accessibility tree of a desktop application window and return interactive elements with @snapshot:eN refs, tree_status ('rich' | 'thin' | 'empty'), and a stable frame_hash. Pass previous_frame to omit the full tree when the window has not changed.",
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
                        "root_ref": { "type": "string", "description": "Optional @snapshot:eN ref to drill into" },
                        "previous_frame": { "type": "string", "description": "Optional frame_hash from an earlier desktop_snapshot; if unchanged, returns unchanged=true without repeating the tree" },
                        "screen": { "type": "integer", "minimum": 0, "description": "Optional display index (Android: 1 auto-creates VirtualDisplay)" },
                        "virtual_display": { "type": "boolean", "default": false, "description": "Target Android background VirtualDisplay" },
                        "timeout_ms": { "type": "integer" }
                    }
                }
            }),
            json!({
                "name": "desktop_find",
                "description": "Search accessibility elements by text, name, role, value, description, or native_id without dumping the entire window tree.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string", "description": "Application name" },
                        "window_id": { "type": "string", "description": "Specific window ID" },
                        "root_ref": { "type": "string", "description": "Optional @snapshot:eN subtree root" },
                        "text": { "type": "string", "description": "Match text across name/value/description" },
                        "name": { "type": "string", "description": "Match accessibility name" },
                        "role": { "type": "string", "description": "Match accessibility role (e.g. 'button', 'textfield')" },
                        "value": { "type": "string", "description": "Match element value" },
                        "description": { "type": "string", "description": "Match accessibility description" },
                        "native_id": { "type": "string", "description": "Match native automation ID" },
                        "near_text": { "type": "string", "description": "Optional anchor text on the same row/band to locate a nearby action or element" },
                        "include_context": { "type": "boolean", "default": true, "description": "Include parent_ref, row_text, and nearby_actions context for each match (Android)" },
                        "exact": { "type": "boolean", "default": false },
                        "limit": { "type": "integer", "default": 20, "minimum": 1, "maximum": 100 },
                        "first": { "type": "boolean", "default": false },
                        "count": { "type": "boolean", "default": false },
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
                        "timeout_ms": { "type": "integer" }
                    }
                }
            }),
            json!({
                "name": "desktop_click",
                "description": "Click a desktop UI element identified by its @snapshot:eN ref from desktop_snapshot. Set return_snapshot=true or return_screenshot=true to observe the updated window in the same turn.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "ref_id": { "type": "string", "description": "Element ref e.g. '@s8f3k2p9:e8'" },
                        "headed": { "type": "boolean", "default": false, "description": "Bring window to foreground before clicking" },
                        "return_snapshot": { "type": "boolean", "default": false, "description": "Wait briefly and return a fresh accessibility snapshot in the same call" },
                        "return_screenshot": { "type": "boolean", "default": false, "description": "Wait briefly and return a fresh window screenshot in the same call" },
                        "post_action_wait_ms": { "type": "integer", "default": 350, "minimum": 0, "maximum": 5000 },
                        "settle_ms": { "type": "integer", "default": 450, "minimum": 0, "maximum": 1500, "description": "Max settle window to verify UI effect after clicking (Android)" },
                        "skip_settle": { "type": "boolean", "default": false, "description": "Skip post-click UI settle verification for fastest dispatch" },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false },
                        "app": { "type": "string", "description": "Optional app name for post-action snapshot/screenshot" },
                        "window_id": { "type": "string", "description": "Optional window_id for post-action snapshot/screenshot" },
                        "timeout_ms": { "type": "integer" }
                    },
                    "required": ["ref_id"]
                }
            }),
            json!({
                "name": "desktop_type",
                "description": "Type text into a desktop UI element identified by its @snapshot:eN ref. Supports return_snapshot/return_screenshot for 1-turn action+observation.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "ref_id": { "type": "string" },
                        "text": { "type": "string" },
                        "headed": { "type": "boolean", "default": false, "description": "Bring window to foreground before typing" },
                        "return_snapshot": { "type": "boolean", "default": false },
                        "return_screenshot": { "type": "boolean", "default": false },
                        "post_action_wait_ms": { "type": "integer", "default": 350, "minimum": 0, "maximum": 5000 },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false },
                        "app": { "type": "string" },
                        "window_id": { "type": "string" },
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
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
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
                        "headed": { "type": "boolean", "default": false, "description": "Activate and focus the target window before sending the key combo" },
                        "force": { "type": "boolean", "default": false },
                        "return_snapshot": { "type": "boolean", "default": false },
                        "return_screenshot": { "type": "boolean", "default": false },
                        "post_action_wait_ms": { "type": "integer", "default": 350, "minimum": 0, "maximum": 5000 },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false }
                    },
                    "required": ["combo"]
                }
            }),
            json!({
                "name": "desktop_screenshot",
                "description": "Capture a screenshot of a specific desktop window (by app or window_id) or display (by screen index) for visual fallback on Electron/Canvas/thin-tree apps. Returns a downscaled JPEG directly as MCP ImageContent plus window bounds, 0..1000 coordinate metadata, and change-gated frame_seq/changed/diff_score.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string", "description": "Target application name" },
                        "window_id": { "type": "string", "description": "Target window ID" },
                        "screen": { "type": "integer", "minimum": 0, "description": "Optional display index (cannot combine with app/window_id; Android: 1 uses VirtualDisplay)" },
                        "virtual_display": { "type": "boolean", "default": false, "description": "Capture Android background VirtualDisplay" },
                        "output_path": { "type": "string", "description": "Optional file path to save PNG instead of returning inline MCP ImageContent" },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096, "description": "Max long-edge resolution in pixels (use 480 for fast low-res preview)" },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95, "description": "JPEG quality (20..95; use 35..45 for fast low-res preview)" },
                        "grid": { "type": "boolean", "default": false, "description": "Overlay a 0..1000 normalized coordinate grid with numeric labels onto the screenshot" },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4, "description": "Optional [x1, y1, x2, y2] normalized 0..1000 region to crop before resizing (ideal for CAPTCHA close-ups)" },
                        "include_base64": { "type": "boolean", "default": false, "description": "Embed compact JPEG image_base64 directly in JSON text output (for text-only MCP hosts that strip ImageContent)" }
                    }
                }
            }),
            json!({
                "name": "desktop_click_at",
                "description": "Visual coordinate fallback click using 0..1000 normalized coordinates relative to a target window (or display). Ideal when desktop_snapshot returns tree_status='thin' or 'empty' (Electron, QQ, Canvas, games).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "x": { "type": "number", "minimum": 0, "maximum": 1000, "description": "Horizontal coordinate in 0..1000 grid relative to target window/display" },
                        "y": { "type": "number", "minimum": 0, "maximum": 1000, "description": "Vertical coordinate in 0..1000 grid relative to target window/display" },
                        "app": { "type": "string", "description": "Target application name" },
                        "window_id": { "type": "string", "description": "Target window ID" },
                        "screen": { "type": "integer", "minimum": 0, "description": "Display index if clicking on screen rather than a window" },
                        "virtual_display": { "type": "boolean", "default": false },
                        "button": { "type": "string", "enum": ["left", "right", "middle"], "default": "left" },
                        "count": { "type": "integer", "default": 1, "minimum": 1, "maximum": 3 },
                        "modifiers": { "type": "array", "items": { "type": "string", "enum": ["shift", "ctrl", "alt", "meta", "cmd"] } },
                        "headed": { "type": "boolean", "default": true, "description": "Focus/raise target window before clicking (default true)" },
                        "return_screenshot": { "type": "boolean", "default": false, "description": "Return updated window screenshot after clicking" },
                        "return_snapshot": { "type": "boolean", "default": false },
                        "post_action_wait_ms": { "type": "integer", "default": 500, "minimum": 0, "maximum": 5000 },
                        "settle_ms": { "type": "integer", "default": 450, "minimum": 0, "maximum": 1500, "description": "Max settle window to verify UI effect after clicking (Android)" },
                        "skip_settle": { "type": "boolean", "default": false, "description": "Skip post-click UI settle verification for fastest dispatch" },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false }
                    },
                    "required": ["x", "y"]
                }
            }),
            json!({
                "name": "desktop_scroll_at",
                "description": "Scroll at a 0..1000 normalized coordinate inside a target window or display.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "x": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "y": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "direction": { "type": "string", "enum": ["up", "down", "left", "right"], "default": "down" },
                        "amount": { "type": "integer", "default": 3, "minimum": 1, "maximum": 20 },
                        "app": { "type": "string" },
                        "window_id": { "type": "string" },
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
                        "headed": { "type": "boolean", "default": true },
                        "return_screenshot": { "type": "boolean", "default": false },
                        "return_snapshot": { "type": "boolean", "default": false },
                        "post_action_wait_ms": { "type": "integer", "default": 400, "minimum": 0, "maximum": 5000 },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false }
                    },
                    "required": ["x", "y"]
                }
            }),
            json!({
                "name": "desktop_drag",
                "description": "Drag from a start element/0..1000 coordinate to an end element/0..1000 coordinate on a target window or display.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "from_ref": { "type": "string", "description": "Optional @snapshot:eN start ref" },
                        "from_x": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "from_y": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "to_ref": { "type": "string", "description": "Optional @snapshot:eN end ref" },
                        "to_x": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "to_y": { "type": "number", "minimum": 0, "maximum": 1000 },
                        "app": { "type": "string" },
                        "window_id": { "type": "string" },
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
                        "duration_ms": { "type": "integer", "minimum": 50, "maximum": 5000 },
                        "headed": { "type": "boolean", "default": true },
                        "return_screenshot": { "type": "boolean", "default": false },
                        "return_snapshot": { "type": "boolean", "default": false },
                        "post_action_wait_ms": { "type": "integer", "default": 500, "minimum": 0, "maximum": 5000 },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false }
                    }
                }
            }),
            json!({
                "name": "desktop_input_paste",
                "description": "Clipboard-safe text input for CJK/IME, Electron, or custom-rendered fields where desktop_type fails. Optionally clicks (x,y) or ref_id first, backs up the current clipboard text, pastes via Ctrl+V/Cmd+V, optionally submits with Enter, and restores the original clipboard.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "text": { "type": "string", "description": "Text to paste into the focused input" },
                        "app": { "type": "string", "description": "Target application name" },
                        "window_id": { "type": "string", "description": "Target window ID" },
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
                        "ref_id": { "type": "string", "description": "Optional @snapshot:eN ref to click before pasting" },
                        "x": { "type": "number", "minimum": 0, "maximum": 1000, "description": "Optional 0..1000 x coordinate to click before pasting" },
                        "y": { "type": "number", "minimum": 0, "maximum": 1000, "description": "Optional 0..1000 y coordinate to click before pasting" },
                        "replace": { "type": "boolean", "default": false, "description": "Select all (Ctrl+A/Cmd+A) before pasting" },
                        "submit": { "type": "boolean", "default": false, "description": "Press Enter after pasting" },
                        "return_screenshot": { "type": "boolean", "default": false },
                        "return_snapshot": { "type": "boolean", "default": false },
                        "post_action_wait_ms": { "type": "integer", "default": 450, "minimum": 0, "maximum": 5000 },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false }
                    },
                    "required": ["text"]
                }
            }),
            json!({
                "name": "desktop_wait_for",
                "description": "Poll a target window's accessibility tree with exponential backoff until visible text appears (until_text), disappears (until_gone), or the window frame_hash changes (until_frame_changed). Faster and safer than blind fixed waits.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string", "description": "Target application name" },
                        "window_id": { "type": "string", "description": "Target window ID" },
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
                        "until_text": { "type": "string", "description": "Wait until this text appears in the accessibility tree (case-insensitive)" },
                        "until_gone": { "type": "string", "description": "Wait until this text disappears from the accessibility tree (case-insensitive)" },
                        "until_frame_changed": { "type": "string", "description": "Previous frame_hash; wait until the window tree hash differs" },
                        "timeout_ms": { "type": "integer", "default": 3000, "minimum": 100, "maximum": 15000 },
                        "max_depth": { "type": "integer", "default": 8, "minimum": 1, "maximum": 20 },
                        "return_snapshot": { "type": "boolean", "default": false, "description": "Include the matched snapshot in the response" }
                    }
                }
            }),
            json!({
                "name": "desktop_batch",
                "description": "Execute a deterministic sequence of up to 12 desktop actions and inline assertions in a single MCP turn (open_app, focus_window, click, click_text, click_at, drag, swipe, type, input_paste, press, scroll_at, wait, expect_text, expect_gone). Supports dry_run=true to validate steps without dispatching input.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "node": { "type": "string" },
                        "app": { "type": "string", "description": "Default app name inherited by steps" },
                        "window_id": { "type": "string", "description": "Default window_id inherited by steps" },
                        "screen": { "type": "integer", "minimum": 0, "description": "Default display index inherited by steps" },
                        "virtual_display": { "type": "boolean", "default": false, "description": "Default VirtualDisplay flag inherited by steps (Android)" },
                        "headed": { "type": "boolean", "default": false },
                        "dry_run": { "type": "boolean", "default": false, "description": "Validate step syntax and target window without sending any real input" },
                        "steps": {
                            "type": "array",
                            "maxItems": 12,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "action": { "type": "string", "enum": ["open_app", "focus_window", "click", "click_text", "click_at", "drag", "swipe", "type", "input_paste", "press", "scroll_at", "wait", "expect_text", "expect_gone"] },
                                    "app": { "type": "string", "description": "Step-level app name or package (for open_app / focus_window)" },
                                    "target": { "type": "string", "description": "Step-level target app, package, or URI (for open_app / focus_window)" },
                                    "near_text": { "type": "string", "description": "Row anchor text for click_text (locate and click target on the same row)" },
                                    "role": { "type": "string" },
                                    "native_id": { "type": "string" },
                                    "root_ref": { "type": "string" },
                                    "exact": { "type": "boolean" },
                                    "nth": { "type": "integer", "minimum": 0, "maximum": 20 },
                                    "optional": { "type": "boolean", "description": "If true on click_text, skip instead of failing when target is not found" },
                                    "ref_id": { "type": "string" },
                                    "text": { "type": "string" },
                                    "combo": { "type": "string" },
                                    "x": { "type": "number" },
                                    "y": { "type": "number" },
                                    "button": { "type": "string" },
                                    "count": { "type": "integer" },
                                    "direction": { "type": "string" },
                                    "amount": { "type": "integer" },
                                    "replace": { "type": "boolean" },
                                    "submit": { "type": "boolean" },
                                    "headed": { "type": "boolean" },
                                    "timeout_ms": { "type": "integer", "minimum": 100, "maximum": 15000 },
                                    "from_x": { "type": "number" },
                                    "from_y": { "type": "number" },
                                    "to_x": { "type": "number" },
                                    "to_y": { "type": "number" },
                                    "duration_ms": { "type": "integer", "minimum": 50, "maximum": 5000 },
                                    "ms": { "type": "integer", "minimum": 0, "maximum": 15000 },
                                    "settle_ms": { "type": "integer", "minimum": 0, "maximum": 1500 },
                                    "skip_settle": { "type": "boolean" },
                                    "screen": { "type": "integer", "minimum": 0 },
                                    "virtual_display": { "type": "boolean" },
                                    "mute_audio": { "type": "boolean" }
                                },
                                "required": ["action"]
                            }
                        },
                        "return_snapshot": { "type": "boolean", "default": false },
                        "return_screenshot": { "type": "boolean", "default": false },
                        "post_action_wait_ms": { "type": "integer", "default": 350, "minimum": 0, "maximum": 5000 },
                        "settle_ms": { "type": "integer", "default": 450, "minimum": 0, "maximum": 1500, "description": "Default settle window inherited by click steps (Android)" },
                        "skip_settle": { "type": "boolean", "default": false, "description": "Default skip_settle inherited by click steps" },
                        "max_edge": { "type": "integer", "default": 1280, "minimum": 240, "maximum": 4096 },
                        "jpeg_quality": { "type": "integer", "default": 72, "minimum": 20, "maximum": 95 },
                        "grid": { "type": "boolean", "default": false },
                        "crop": { "type": "array", "items": { "type": "integer", "minimum": 0, "maximum": 1000 }, "minItems": 4, "maxItems": 4 },
                        "include_base64": { "type": "boolean", "default": false }
                    },
                    "required": ["steps"]
                }
            }),
            json!({
                "name": "desktop_list_windows",
                "description": "List accessible desktop windows with window IDs, app names, bounds, and titles.",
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
                        "title": { "type": "string" },
                        "screen": { "type": "integer", "minimum": 0 },
                        "virtual_display": { "type": "boolean", "default": false },
                        "mute_audio": { "type": "boolean", "default": true }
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
                        "force": { "type": "boolean", "default": false },
                        "freeze": { "type": "boolean", "default": false, "description": "Android: use am freeze (fallback am set-inactive) instead of am force-stop" }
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
            | "desktop_find"
            | "desktop_click"
            | "desktop_type"
            | "desktop_press"
            | "desktop_screenshot"
            | "desktop_click_at"
            | "desktop_scroll_at"
            | "desktop_drag"
            | "desktop_input_paste"
            | "desktop_wait_for"
            | "desktop_batch"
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
            "Tool '{}' requires ForgeDock embedded-desktop feature.",
            tool
        )
    }
}

/// Map a 0..1000 normalized coordinate pair onto a bounding box `(x, y, width, height)`.
pub fn map_normalized_point(
    origin_x: f64,
    origin_y: f64,
    width: f64,
    height: f64,
    nx: f64,
    ny: f64,
) -> (f64, f64) {
    let cx = nx.clamp(0.0, 1000.0) / 1000.0;
    let cy = ny.clamp(0.0, 1000.0) / 1000.0;
    (origin_x + width * cx, origin_y + height * cy)
}

/// Count addressable `@...:eN` element references inside a snapshot JSON payload.
pub fn count_snapshot_refs(val: &Value) -> usize {
    fn walk(v: &Value, count: &mut usize) {
        match v {
            Value::Object(map) => {
                for child in map.values() {
                    walk(child, count);
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    walk(item, count);
                }
            }
            Value::String(s) => {
                // Also count text-formatted `@sXXXX:eN` tokens in compact tree strings.
                let bytes = s.as_bytes();
                let mut i = 0;
                while i + 3 < bytes.len() {
                    if bytes[i] == b'@' {
                        if let Some(colon_off) = s[i + 1..].find(":e") {
                            if colon_off > 0 && colon_off <= 16 {
                                *count += 1;
                                i += colon_off + 3;
                                continue;
                            }
                        }
                    }
                    i += 1;
                }
            }
            _ => {}
        }
    }
    let mut n = 0;
    walk(val, &mut n);
    n
}

/// Strip ephemeral `@<snapshot_id>:` prefixes so identical UI trees hash identically across snapshots.
fn normalize_ref_string(s: &str) -> String {
    if let Some(rest) = s.strip_prefix('@') {
        if let Some(idx) = rest.find(":e") {
            return format!("@:{}", &rest[idx + 1..]);
        }
    }
    s.to_string()
}


/// Heuristic denoiser for dynamic clock / countdown / cursor text so Settle frame_hash
/// does not false-trigger on ticking timers.
fn is_volatile_ui_text(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    if matches!(t, "|" | "/" | "-" | "\\" | "…" | "..." | "●" | "○") {
        return true;
    }
    // Pure HH:MM:SS or MM:SS countdown / clock
    let parts: Vec<&str> = t.split(':').collect();
    if (parts.len() == 2 || parts.len() == 3)
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit()))
    {
        return true;
    }
    false
}

fn is_row_container_role(role: &str) -> bool {
    let r = role.to_ascii_lowercase();
    matches!(
        r.as_str(),
        "listitem"
            | "list_item"
            | "row"
            | "tablerow"
            | "table_row"
            | "treeitem"
            | "tree_item"
            | "dataitem"
            | "data_item"
            | "menuitem"
            | "menu_item"
            | "cell"
    )
}

fn collect_row_summary(v: &Value, texts: &mut Vec<String>, actions: &mut Vec<Value>, budget: &mut usize) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    match v {
        Value::Array(arr) => {
            for item in arr {
                collect_row_summary(item, texts, actions, budget);
            }
        }
        Value::Object(map) => {
            let label = map
                .get("name")
                .or_else(|| map.get("text"))
                .or_else(|| map.get("title"))
                .and_then(|x| x.as_str())
                .map(str::trim)
                .unwrap_or("");
            if !label.is_empty() && !texts.iter().any(|t| t == label) {
                texts.push(label.to_string());
            }
            if let Some(ref_id) = map.get("ref_id").or_else(|| map.get("ref")).and_then(|x| x.as_str()) {
                if actions.len() < 4 {
                    let role = map.get("role").and_then(|x| x.as_str()).unwrap_or("");
                    actions.push(json!({
                        "ref_id": ref_id,
                        "name": label,
                        "role": role,
                    }));
                }
            }
            if let Some(children) = map.get("children") {
                collect_row_summary(children, texts, actions, budget);
            }
        }
        _ => {}
    }
}

fn attach_row_ctx_recursive(v: &mut Value, row_text: &str, nearby: &[Value]) {
    match v {
        Value::Array(arr) => {
            for item in arr {
                attach_row_ctx_recursive(item, row_text, nearby);
            }
        }
        Value::Object(map) => {
            let has_ref = map.contains_key("ref_id") || map.contains_key("ref");
            if has_ref {
                if !row_text.is_empty() && !map.contains_key("row_text") {
                    map.insert("row_text".into(), json!(row_text));
                }
                let self_ref = map
                    .get("ref_id")
                    .or_else(|| map.get("ref"))
                    .and_then(|x| x.as_str())
                    .unwrap_or("");
                let others: Vec<Value> = nearby
                    .iter()
                    .filter(|a| a.get("ref_id").and_then(|x| x.as_str()) != Some(self_ref))
                    .cloned()
                    .collect();
                if !others.is_empty() && !map.contains_key("nearby_actions") {
                    map.insert("nearby_actions".into(), Value::Array(others));
                }
            }
            if let Some(children) = map.get_mut("children") {
                attach_row_ctx_recursive(children, row_text, nearby);
            }
        }
        _ => {}
    }
}

/// Enrich interactive nodes inside row-like containers with `row_text` (<=120 chars)
/// and `nearby_actions` (up to 4 sibling refs), matching Android's structured a11y context.
pub fn enrich_row_context(val: &mut Value) {
    fn walk(v: &mut Value) {
        match v {
            Value::Array(arr) => {
                for item in arr {
                    walk(item);
                }
            }
            Value::Object(map) => {
                let is_row = map
                    .get("role")
                    .and_then(|r| r.as_str())
                    .map(is_row_container_role)
                    .unwrap_or(false);
                if is_row {
                    let mut texts = Vec::new();
                    let mut actions = Vec::new();
                    let mut budget = 32usize;
                    if let Some(children) = map.get("children") {
                        collect_row_summary(children, &mut texts, &mut actions, &mut budget);
                    }
                    let joined: String = texts.join(" · ").chars().take(120).collect();
                    if !joined.is_empty() || !actions.is_empty() {
                        if let Some(children) = map.get_mut("children") {
                            attach_row_ctx_recursive(children, &joined, &actions);
                        }
                    }
                    return;
                }
                if let Some(children) = map.get_mut("children") {
                    walk(children);
                }
            }
            _ => {}
        }
    }
    if let Some(tree) = val.get_mut("tree") {
        walk(tree);
    } else {
        walk(val);
    }
}

fn find_row_context_map(val: &Value) -> std::collections::HashMap<String, (String, Value)> {
    let mut out = std::collections::HashMap::new();
    fn walk(v: &Value, out: &mut std::collections::HashMap<String, (String, Value)>) {
        match v {
            Value::Array(arr) => {
                for item in arr {
                    walk(item, out);
                }
            }
            Value::Object(map) => {
                if let Some(ref_id) = map.get("ref_id").or_else(|| map.get("ref")).and_then(|x| x.as_str()) {
                    let rt = map
                        .get("row_text")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let na = map
                        .get("nearby_actions")
                        .cloned()
                        .unwrap_or(Value::Null);
                    if !rt.is_empty() || !na.is_null() {
                        out.insert(ref_id.to_string(), (rt, na));
                    }
                }
                if let Some(children) = map.get("children") {
                    walk(children, out);
                }
            }
            _ => {}
        }
    }
    let target = val.get("tree").unwrap_or(val);
    walk(target, &mut out);
    out
}

/// Compute a deterministic 64-bit FNV-1a frame hash over a snapshot's accessibility tree (ignoring ephemeral snapshot IDs).
pub fn compute_frame_hash(val: &Value) -> String {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x00000100000001B3;

    fn mix(h: &mut u64, bytes: &[u8]) {
        for &b in bytes {
            *h ^= b as u64;
            *h = h.wrapping_mul(FNV_PRIME);
        }
        *h ^= 0xff;
        *h = h.wrapping_mul(FNV_PRIME);
    }

    fn walk(v: &Value, h: &mut u64) {
        match v {
            Value::Null => mix(h, b"null"),
            Value::Bool(b) => mix(h, if *b { b"true" } else { b"false" }),
            Value::Number(n) => mix(h, n.to_string().as_bytes()),
            Value::String(s) => {
                if !is_volatile_ui_text(s) {
                    let norm = normalize_ref_string(s);
                    mix(h, norm.as_bytes());
                }
            }
            Value::Array(arr) => {
                mix(h, b"[");
                for item in arr {
                    walk(item, h);
                }
                mix(h, b"]");
            }
            Value::Object(map) => {
                mix(h, b"{");
                let mut keys: Vec<&String> = map
                    .keys()
                    .filter(|k| k.as_str() != "snapshot_id" && k.as_str() != "frame_hash")
                    .collect();
                keys.sort();
                for k in keys {
                    mix(h, k.as_bytes());
                    walk(&map[k], h);
                }
                mix(h, b"}");
            }
        }
    }

    let mut h = FNV_OFFSET;
    let target = val.get("tree").unwrap_or(val);
    walk(target, &mut h);
    format!("{:016x}", h)
}

/// Case-insensitive substring search across all user-visible text fields in a snapshot tree.
pub fn tree_contains_text(val: &Value, needle: &str) -> bool {
    let needle_lower = needle.to_lowercase();
    if needle_lower.is_empty() {
        return true;
    }
    fn walk(v: &Value, needle_lower: &str) -> bool {
        match v {
            Value::String(s) => s.to_lowercase().contains(needle_lower),
            Value::Array(arr) => arr.iter().any(|x| walk(x, needle_lower)),
            Value::Object(map) => map.iter().any(|(k, child)| {
                if matches!(k.as_str(), "snapshot_id" | "ref_id" | "ref" | "frame_hash") {
                    return false;
                }
                walk(child, needle_lower)
            }),
            _ => false,
        }
    }
    let target = val.get("tree").unwrap_or(val);
    walk(target, &needle_lower)
}

/// Annotate a `desktop_snapshot` JSON payload with `element_count`, `tree_status`, `frame_hash`, and a visual fallback hint when sparse.
pub fn annotate_snapshot_density(val: &mut Value) {
    let count = count_snapshot_refs(val);
    let frame_hash = compute_frame_hash(val);
    let status = if count == 0 {
        "empty"
    } else if count <= 2 {
        "thin"
    } else {
        "rich"
    };
    if let Some(obj) = val.as_object_mut() {
        obj.insert("element_count".into(), json!(count));
        obj.insert("tree_status".into(), json!(status));
        obj.insert("frame_hash".into(), json!(frame_hash));
        if status != "rich" {
            obj.insert(
                "hint".into(),
                json!(
                    "Accessibility tree is sparse or empty (common in Electron/Canvas/custom-rendered windows). Use desktop_screenshot with the same app/window_id, then act via desktop_click_at / desktop_scroll_at / desktop_drag (0..1000 grid) and desktop_input_paste."
                ),
            );
        }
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
fn parse_mouse_button(s: Option<&str>) -> agent_desktop_core::MouseButton {
    match s.unwrap_or("left").to_ascii_lowercase().as_str() {
        "right" => agent_desktop_core::MouseButton::Right,
        "middle" => agent_desktop_core::MouseButton::Middle,
        _ => agent_desktop_core::MouseButton::Left,
    }
}

/// Normalize cross-platform key and modifier aliases (inspired by Freefall's `keys.rs`/`keys.py`)
/// so LLM callers can freely pass `Win+R`, `Command+C`, `Option+Tab`, `Control+Return`, `Esc`, `PgDn`, etc.
pub fn normalize_key_combo(combo: &str) -> String {
    combo
        .split('+')
        .map(|raw| {
            let trimmed = raw.trim();
            match trimmed.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "ctl" => "Ctrl".to_string(),
                "alt" | "option" | "opt" => "Alt".to_string(),
                "shift" => "Shift".to_string(),
                "cmd" | "command" => {
                    if cfg!(target_os = "macos") {
                        "Cmd".to_string()
                    } else {
                        "Meta".to_string()
                    }
                }
                "meta" | "super" | "win" | "windows" | "logo" => "Meta".to_string(),
                "enter" | "return" | "ret" => "Enter".to_string(),
                "esc" | "escape" => "Escape".to_string(),
                "bs" | "bksp" | "backspace" => "Backspace".to_string(),
                "del" | "delete" => "Delete".to_string(),
                "ins" | "insert" => "Insert".to_string(),
                "space" | "spacebar" => "Space".to_string(),
                "pgup" | "pageup" | "page_up" => "PageUp".to_string(),
                "pgdn" | "pgdown" | "pagedown" | "page_down" => "PageDown".to_string(),
                "arrowup" => "Up".to_string(),
                "arrowdown" => "Down".to_string(),
                "arrowleft" => "Left".to_string(),
                "arrowright" => "Right".to_string(),
                _ => trimmed.to_string(),
            }
        })
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(feature = "embedded")]
fn parse_modifiers(val: Option<&Value>) -> Vec<agent_desktop_core::Modifier> {
    let Some(arr) = val.and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_str())
        .filter_map(|s| match s.to_ascii_lowercase().as_str() {
            "shift" => Some(agent_desktop_core::Modifier::Shift),
            "ctrl" | "control" | "ctl" => Some(agent_desktop_core::Modifier::Ctrl),
            "alt" | "option" | "opt" => Some(agent_desktop_core::Modifier::Alt),
            "meta" | "cmd" | "command" | "super" | "win" | "windows" | "logo" => {
                Some(agent_desktop_core::Modifier::Meta)
            }
            _ => None,
        })
        .collect()
}

#[cfg(feature = "embedded")]
fn resolve_target_rect(
    adapter: &dyn agent_desktop_core::adapter::PlatformAdapter,
    app: Option<&str>,
    window_id: Option<&str>,
    screen: Option<usize>,
) -> Result<(agent_desktop_core::Rect, Option<agent_desktop_core::WindowInfo>)> {
    let deadline = agent_desktop_core::Deadline::standard()
        .map_err(|e| anyhow::anyhow!("{}", e))?;

    if let Some(wid) = window_id {
        if let Some(win) = adapter
            .window_by_id(wid, deadline)
            .map_err(|e| anyhow::anyhow!("{}", e))?
        {
            if let Some(bounds) = win.bounds {
                return Ok((bounds, Some(win)));
            }
            bail!("Window '{}' has no reported screen bounds", wid);
        }
        bail!("Window '{}' not found", wid);
    }

    if let Some(app_name) = app {
        let filter = agent_desktop_core::WindowFilter {
            focused_only: false,
            app: Some(app_name.to_string()),
        };
        let windows = adapter
            .list_windows(&filter, deadline)
            .map_err(|e| anyhow::anyhow!("{}", e))?;
        if let Some(win) = windows
            .into_iter()
            .find(|w| w.bounds.is_some_and(|b| b.width > 0.0 && b.height > 0.0))
        {
            let bounds = win.bounds.unwrap();
            return Ok((bounds, Some(win)));
        }
        bail!("No visible window with bounds found for app '{}'", app_name);
    }

    if screen.is_none() {
        if let Ok(Some(win)) = adapter.focused_window(deadline) {
            if let Some(bounds) = win.bounds {
                if bounds.width > 0.0 && bounds.height > 0.0 {
                    return Ok((bounds, Some(win)));
                }
            }
        }
    }

    let displays = adapter
        .list_displays(deadline)
        .map_err(|e| anyhow::anyhow!("{}", e))?;
    let idx = screen.unwrap_or_else(|| {
        displays
            .iter()
            .position(|d| d.is_primary)
            .unwrap_or(0)
    });
    let disp = displays
        .get(idx)
        .ok_or_else(|| anyhow::anyhow!("Display index {} out of range ({} available)", idx, displays.len()))?;
    Ok((disp.bounds, None))
}

#[cfg(feature = "embedded")]
fn focus_if_requested(
    adapter: &dyn agent_desktop_core::adapter::PlatformAdapter,
    app: Option<&str>,
    window_id: Option<&str>,
    headed: bool,
) {
    if !headed || (app.is_none() && window_id.is_none()) {
        return;
    }
    let _ = agent_desktop_core::commands::focus_window::execute(
        agent_desktop_core::commands::focus_window::FocusWindowArgs {
            window_id: window_id.map(String::from),
            app: app.map(String::from),
            title: None,
        },
        adapter,
        agent_desktop_core::InteractionPolicy::headed(),
    );
    std::thread::sleep(std::time::Duration::from_millis(80));
}


#[cfg(feature = "embedded")]
fn capture_window_snapshot(
    adapter: &dyn agent_desktop_core::adapter::PlatformAdapter,
    ctx: &agent_desktop_core::context::CommandContext,
    app: Option<&str>,
    window_id: Option<&str>,
    include_bounds: bool,
) -> Option<Value> {
    let mut snap = agent_desktop_core::commands::snapshot::execute(
        agent_desktop_core::commands::snapshot::SnapshotArgs {
            app: app.map(String::from),
            window_id: window_id.map(String::from),
            max_depth: 8,
            include_bounds,
            interactive_only: true,
            compact: true,
            surface: agent_desktop_core::SnapshotSurface::Window,
            skeleton: false,
            root_ref: None,
            timeout_ms: Some(1500),
            force_electron_a11y: false,
        },
        adapter,
        ctx,
    )
    .ok()?;
    enrich_row_context(&mut snap);
    annotate_snapshot_density(&mut snap);
    Some(snap)
}

#[cfg(feature = "embedded")]
fn settle_click_effect(
    pre_hash: Option<&str>,
    pre_snap_ms: u64,
    args: &Value,
    adapter: &dyn agent_desktop_core::adapter::PlatformAdapter,
    ctx: &agent_desktop_core::context::CommandContext,
    app: Option<&str>,
    window_id: Option<&str>,
) -> (&'static str, u64, Option<Value>) {
    let skip_settle = args
        .get("skip_settle")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let settle_ms = args
        .get("settle_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(450)
        .min(1500);
    let Some(pre) = pre_hash else {
        return ("unknown", 0, None);
    };
    if skip_settle || settle_ms == 0 {
        return ("skipped", 0, None);
    }

    let start = std::time::Instant::now();
    // Adaptive guard for heavy Electron/UIA windows: if pre-snapshot was slow (>250ms),
    // wait once and compare instead of polling repeatedly.
    let delays: &[u64] = if pre_snap_ms > 250 {
        &[settle_ms.min(300)]
    } else {
        &[80, 120, 150]
    };

    let mut last_snap: Option<Value> = None;
    for &step_delay in delays {
        let elapsed = start.elapsed().as_millis() as u64;
        if elapsed >= settle_ms {
            break;
        }
        let sleep_for = step_delay.min(settle_ms - elapsed);
        if sleep_for > 0 {
            std::thread::sleep(std::time::Duration::from_millis(sleep_for));
        }
        if let Some(snap) = capture_window_snapshot(adapter, ctx, app, window_id, false) {
            let post_hash = snap.get("frame_hash").and_then(|v| v.as_str()).unwrap_or("");
            if !post_hash.is_empty() && post_hash != pre {
                return ("ui_changed", start.elapsed().as_millis() as u64, Some(snap));
            }
            last_snap = Some(snap);
        }
    }
    ("no_change", start.elapsed().as_millis() as u64, last_snap)
}

#[cfg(feature = "embedded")]
fn attach_post_action_observation(
    mut result: Value,
    args: &Value,
    adapter: &dyn agent_desktop_core::adapter::PlatformAdapter,
    ctx: &agent_desktop_core::context::CommandContext,
    default_wait_ms: u64,
) -> Value {
    let want_snap = args
        .get("return_snapshot")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let want_shot = args
        .get("return_screenshot")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !want_snap && !want_shot {
        return result;
    }

    let wait_ms = args
        .get("post_action_wait_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(default_wait_ms)
        .min(5000);
    if wait_ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(wait_ms));
    }

    let app = args.get("app").and_then(|v| v.as_str()).map(String::from);
    let window_id = args.get("window_id").and_then(|v| v.as_str()).map(String::from);
    let screen = args.get("screen").and_then(|v| v.as_u64()).map(|n| n as usize);

    if !result.is_object() {
        result = json!({ "action_result": result });
    }

    if want_snap {
        match agent_desktop_core::commands::snapshot::execute(
            agent_desktop_core::commands::snapshot::SnapshotArgs {
                app: app.clone(),
                window_id: window_id.clone(),
                max_depth: 8,
                include_bounds: false,
                interactive_only: true,
                compact: true,
                surface: agent_desktop_core::SnapshotSurface::Window,
                skeleton: false,
                root_ref: None,
                timeout_ms: None,
                force_electron_a11y: false,
            },
            adapter,
            ctx,
        ) {
            Ok(mut snap) => {
                annotate_snapshot_density(&mut snap);
                result["post_snapshot"] = snap;
            }
            Err(e) => {
                result["post_snapshot_error"] = json!(format!("[{}] {}", e.code(), e));
            }
        }
    }

    if want_shot {
        match agent_desktop_core::commands::screenshot::execute(
            agent_desktop_core::commands::screenshot::ScreenshotArgs {
                app,
                window_id,
                screen,
                output_path: None,
            },
            adapter,
        ) {
            Ok(mut shot) => {
                if let Some(obj) = shot.as_object_mut() {
                    obj.insert("coord_space".into(), json!("0..1000"));
                }
                result["post_screenshot"] = shot;
            }
            Err(e) => {
                result["post_screenshot_error"] = json!(format!("[{}] {}", e.code(), e));
            }
        }
    }

    result
}

#[cfg(feature = "embedded")]
fn exec_single_desktop_step(
    tool: &str,
    args: &Value,
    adapter_ref: &dyn agent_desktop_core::adapter::PlatformAdapter,
    ctx: &agent_desktop_core::context::CommandContext,
) -> Result<Value> {
    use agent_desktop_core::{
        commands::{
            click, clipboard_get::{self, ClipboardGetArgs}, clipboard_set::{self, ClipboardSetArgs},
            close_app::{self, CloseAppArgs},
            drag::{self, DragArgs, DragEndpoint, WaitForScope},
            find::{self, FindArgs, FindFilterArgs, FindSelectionArgs},
            focus_window::{self, FocusWindowArgs},
            helpers::RefArgs,
            list_apps::{self, ListAppsArgs},
            list_windows::{self, ListWindowsArgs},
            mouse_click::{self, MouseClickArgs},
            mouse_wheel::{self, MouseWheelArgs},
            press::{self, PressArgs},
            screenshot::{self, ScreenshotArgs},
            snapshot::{self, SnapshotArgs},
            type_text::{self, TypeArgs},
        },
        ClipboardFormat, InteractionPolicy, SnapshotSurface,
    };
    use anyhow::Context;

    let app = args.get("app").and_then(|v| v.as_str());
    let window_id = args.get("window_id").and_then(|v| v.as_str());
    let screen = args.get("screen").and_then(|v| v.as_u64()).map(|n| n as usize);
    let headed = args.get("headed").and_then(|v| v.as_bool()).unwrap_or(false);

    let map_err = |err: agent_desktop_core::AppError| -> anyhow::Error {
        if tool == "desktop_press" {
            let focused = describe_focused_window(adapter_ref);
            let has_target = window_id.is_some() || app.is_some();
            let extra_hint = if !has_target && !headed {
                "Policy blocks untargeted key presses in headless mode. Pass 'window_id' or 'app' (and optionally 'headed: true' to activate and focus the window)."
            } else if !headed {
                "Target window may not hold keyboard focus in background mode. Retry with 'headed: true' alongside 'window_id'/'app' to bring it to foreground and focus before pressing."
            } else {
                err.suggestion()
                    .unwrap_or("Check that the target window is visible and accepts keyboard input.")
            };
            return anyhow::anyhow!(
                "[{}] {} | Current focused window: ({}) | Hint: {}",
                err.code(),
                err,
                focused,
                extra_hint
            );
        }
        if let Some(suggestion) = err.suggestion() {
            anyhow::anyhow!("[{}] {} (Hint: {})", err.code(), err, suggestion)
        } else {
            anyhow::anyhow!("[{}] {}", err.code(), err)
        }
    };

    match tool {
        "desktop_snapshot" => {
            let mut val = snapshot::execute(
                SnapshotArgs {
                    app: app.map(String::from),
                    window_id: window_id.map(String::from),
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
                ctx,
            )
            .map_err(map_err)?;
            enrich_row_context(&mut val);
            annotate_snapshot_density(&mut val);
            if let Some(prev) = args.get("previous_frame").and_then(|v| v.as_str()) {
                if val.get("frame_hash").and_then(|v| v.as_str()) == Some(prev) {
                    return Ok(json!({
                        "status": "ok",
                        "unchanged": true,
                        "frame_hash": prev,
                        "element_count": val.get("element_count").cloned().unwrap_or(json!(0)),
                        "tree_status": val.get("tree_status").cloned().unwrap_or(json!("unknown")),
                        "window": val.get("window").cloned().unwrap_or(Value::Null),
                        "app": val.get("app").cloned().unwrap_or(Value::Null)
                    }));
                }
            }
            Ok(val)
        }
        "desktop_find" => {
            let near_text = args
                .get("near_text")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let include_context = args
                .get("include_context")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            let mut res = find::execute(
                FindArgs {
                    app: app.map(String::from),
                    window_id: window_id.map(String::from),
                    root: args.get("root_ref").and_then(|v| v.as_str()).map(String::from),
                    surface: SnapshotSurface::Window,
                    filter: FindFilterArgs {
                        role: args.get("role").and_then(|v| v.as_str()).map(String::from),
                        name: args.get("name").and_then(|v| v.as_str()).map(String::from),
                        description: args.get("description").and_then(|v| v.as_str()).map(String::from),
                        native_id: args.get("native_id").and_then(|v| v.as_str()).map(String::from),
                        value: args.get("value").and_then(|v| v.as_str()).map(String::from),
                        text: args.get("text").and_then(|v| v.as_str()).map(String::from),
                        exact: args.get("exact").and_then(|v| v.as_bool()).unwrap_or(false),
                    },
                    states: Vec::new(),
                    selection: FindSelectionArgs {
                        count: args.get("count").and_then(|v| v.as_bool()).unwrap_or(false),
                        first: args.get("first").and_then(|v| v.as_bool()).unwrap_or(false),
                        last: false,
                        nth: None,
                        limit: Some(args.get("limit").and_then(|v| v.as_u64()).unwrap_or(20).min(100) as usize),
                    },
                    timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
                },
                adapter_ref,
                ctx,
            )
            .map_err(map_err)?;

            if include_context || near_text.is_some() {
                if let Some(snap) = capture_window_snapshot(adapter_ref, ctx, app, window_id, false) {
                    let ctx_map = find_row_context_map(&snap);
                    let mut filtered_count: Option<usize> = None;
                    if let Some(matches) = res.get_mut("matches").and_then(|v| v.as_array_mut()) {
                        for m in matches.iter_mut() {
                            if let Some(obj) = m.as_object_mut() {
                                if let Some(ref_id) = obj.get("ref_id").or_else(|| obj.get("ref")).and_then(|v| v.as_str()) {
                                    if let Some((rt, na)) = ctx_map.get(ref_id) {
                                        if !rt.is_empty() {
                                            obj.insert("row_text".into(), json!(rt));
                                        }
                                        if !na.is_null() {
                                            obj.insert("nearby_actions".into(), na.clone());
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(anchor) = near_text {
                            let anchor_l = anchor.to_lowercase();
                            matches.retain(|m| {
                                let rt = m.get("row_text").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                                let nm = m.get("name").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                                rt.contains(&anchor_l) || nm.contains(&anchor_l)
                            });
                            filtered_count = Some(matches.len());
                        }
                    }
                    if let Some(cnt) = filtered_count {
                        if let Some(obj) = res.as_object_mut() {
                            obj.insert("count".into(), json!(cnt));
                        }
                    }
                }
            }
            Ok(res)
        }
        "desktop_click" => {
            let ref_id = args["ref_id"].as_str().context("missing 'ref_id'")?.to_string();
            let pre_start = std::time::Instant::now();
            let pre_snap = capture_window_snapshot(adapter_ref, ctx, app, window_id, false);
            let pre_snap_ms = pre_start.elapsed().as_millis() as u64;
            let pre_hash = pre_snap
                .as_ref()
                .and_then(|s| s.get("frame_hash").and_then(|v| v.as_str()).map(String::from));
            if let Some(ref snap) = pre_snap {
                let target_ctx = guard::find_node_context_by_ref(snap, &ref_id);
                guard::check_or_err(snap, args, &target_ctx, None)?;
            }

            let mut val = click::execute(
                RefArgs {
                    ref_id,
                    timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
                },
                adapter_ref,
                ctx,
            )
            .map_err(map_err)?;

            let (effect, settle_elapsed_ms, settled_snap) = settle_click_effect(
                pre_hash.as_deref(),
                pre_snap_ms,
                args,
                adapter_ref,
                ctx,
                app,
                window_id,
            );
            if !val.is_object() {
                val = json!({ "action_result": val });
            }
            if let Some(obj) = val.as_object_mut() {
                obj.insert("effect".into(), json!(effect));
                obj.insert("settle_elapsed_ms".into(), json!(settle_elapsed_ms));
            }
            let want_snap = args.get("return_snapshot").and_then(|v| v.as_bool()).unwrap_or(false);
            let want_shot = args.get("return_screenshot").and_then(|v| v.as_bool()).unwrap_or(false);
            if want_snap && !want_shot {
                if let Some(s) = settled_snap {
                    val["post_snapshot"] = s;
                    return Ok(val);
                }
            }
            Ok(attach_post_action_observation(val, args, adapter_ref, ctx, 350))
        }
        "desktop_type" => {
            let val = type_text::execute(
                TypeArgs {
                    ref_id: args["ref_id"].as_str().context("missing 'ref_id'")?.to_string(),
                    text: args["text"].as_str().context("missing 'text'")?.to_string(),
                    timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
                    interval_ms: None,
                },
                adapter_ref,
                ctx,
            )
            .map_err(map_err)?;
            Ok(attach_post_action_observation(val, args, adapter_ref, ctx, 350))
        }
        "desktop_press" => {
            let normalized_combo =
                normalize_key_combo(args["combo"].as_str().context("missing 'combo'")?);
            let val = press::execute(
                PressArgs {
                    combo: normalized_combo,
                    app: app.map(String::from),
                    window_id: window_id.map(String::from),
                    force: args.get("force").and_then(|v| v.as_bool()).unwrap_or(false),
                },
                adapter_ref,
                ctx,
            )
            .map_err(map_err)?;
            Ok(attach_post_action_observation(val, args, adapter_ref, ctx, 350))
        }
        "desktop_screenshot" => {
            let mut val = screenshot::execute(
                ScreenshotArgs {
                    app: app.map(String::from),
                    window_id: window_id.map(String::from),
                    screen,
                    output_path: args
                        .get("output_path")
                        .and_then(|v| v.as_str())
                        .map(std::path::PathBuf::from),
                },
                adapter_ref,
            )
            .map_err(map_err)?;
            if let Ok((bounds, win)) = resolve_target_rect(adapter_ref, app, window_id, screen) {
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("coord_space".into(), json!("0..1000"));
                    obj.insert(
                        "target_bounds".into(),
                        json!({
                            "x": bounds.x,
                            "y": bounds.y,
                            "width": bounds.width,
                            "height": bounds.height
                        }),
                    );
                    if let Some(w) = win {
                        obj.insert("window_id".into(), json!(w.id));
                        obj.insert("app".into(), json!(w.app));
                        obj.insert("title".into(), json!(w.title));
                    }
                }
            }
            Ok(val)
        }
        "desktop_click_at" => {
            let nx = args.get("x").and_then(|v| v.as_f64()).context("missing numeric 'x' (0..1000)")?;
            let ny = args.get("y").and_then(|v| v.as_f64()).context("missing numeric 'y' (0..1000)")?;
            let vis_headed = args.get("headed").and_then(|v| v.as_bool()).unwrap_or(true);
            focus_if_requested(adapter_ref, app, window_id, vis_headed);
            let (bounds, win) = resolve_target_rect(adapter_ref, app, window_id, screen)?;
            let (abs_x, abs_y) = map_normalized_point(bounds.x, bounds.y, bounds.width, bounds.height, nx, ny);
            let vis_ctx = agent_desktop_core::context::CommandContext::default().with_headed(true);
            let pre_start = std::time::Instant::now();
            let pre_snap = capture_window_snapshot(adapter_ref, &vis_ctx, app, window_id, true);
            let pre_snap_ms = pre_start.elapsed().as_millis() as u64;
            let pre_hash = pre_snap
                .as_ref()
                .and_then(|s| s.get("frame_hash").and_then(|v| v.as_str()).map(String::from));
            if let Some(ref snap) = pre_snap {
                let target_ctx = guard::hit_test_node(snap, abs_x, abs_y);
                guard::check_or_err(snap, args, &target_ctx, None)?;
            }

            let mut val = mouse_click::execute(
                MouseClickArgs {
                    x: abs_x,
                    y: abs_y,
                    button: parse_mouse_button(args.get("button").and_then(|v| v.as_str())),
                    count: args.get("count").and_then(|v| v.as_u64()).unwrap_or(1).clamp(1, 3) as u32,
                    modifiers: parse_modifiers(args.get("modifiers")),
                    window_id: None,
                },
                adapter_ref,
                &vis_ctx,
            )
            .map_err(map_err)?;
            let (effect, settle_elapsed_ms, settled_snap) = settle_click_effect(
                pre_hash.as_deref(),
                pre_snap_ms,
                args,
                adapter_ref,
                &vis_ctx,
                app,
                window_id,
            );
            if !val.is_object() {
                val = json!({ "action_result": val });
            }
            if let Some(obj) = val.as_object_mut() {
                obj.insert("normalized_x".into(), json!(nx));
                obj.insert("normalized_y".into(), json!(ny));
                obj.insert("effect".into(), json!(effect));
                obj.insert("settle_elapsed_ms".into(), json!(settle_elapsed_ms));
                if let Some(w) = win {
                    obj.insert("target_window_id".into(), json!(w.id));
                }
            }
            let want_snap = args.get("return_snapshot").and_then(|v| v.as_bool()).unwrap_or(false);
            let want_shot = args.get("return_screenshot").and_then(|v| v.as_bool()).unwrap_or(false);
            if want_snap && !want_shot {
                if let Some(s) = settled_snap {
                    val["post_snapshot"] = s;
                    return Ok(val);
                }
            }
            Ok(attach_post_action_observation(val, args, adapter_ref, &vis_ctx, 500))
        }
        "desktop_scroll_at" => {
            let nx = args.get("x").and_then(|v| v.as_f64()).context("missing numeric 'x' (0..1000)")?;
            let ny = args.get("y").and_then(|v| v.as_f64()).context("missing numeric 'y' (0..1000)")?;
            let vis_headed = args.get("headed").and_then(|v| v.as_bool()).unwrap_or(true);
            focus_if_requested(adapter_ref, app, window_id, vis_headed);
            let (bounds, _) = resolve_target_rect(adapter_ref, app, window_id, screen)?;
            let (abs_x, abs_y) = map_normalized_point(bounds.x, bounds.y, bounds.width, bounds.height, nx, ny);
            let amount = args.get("amount").and_then(|v| v.as_f64()).unwrap_or(3.0).clamp(1.0, 20.0);
            let (dx, dy) = match args.get("direction").and_then(|v| v.as_str()).unwrap_or("down") {
                "up" => (0.0, amount),
                "down" => (0.0, -amount),
                "left" => (-amount, 0.0),
                "right" => (amount, 0.0),
                _ => (0.0, -amount),
            };
            let vis_ctx = agent_desktop_core::context::CommandContext::default().with_headed(true);
            let val = mouse_wheel::execute(
                MouseWheelArgs {
                    x: abs_x,
                    y: abs_y,
                    dx,
                    dy,
                    modifiers: Vec::new(),
                },
                adapter_ref,
                &vis_ctx,
            )
            .map_err(map_err)?;
            Ok(attach_post_action_observation(val, args, adapter_ref, &vis_ctx, 400))
        }
        "desktop_drag" => {
            let vis_headed = args.get("headed").and_then(|v| v.as_bool()).unwrap_or(true);
            focus_if_requested(adapter_ref, app, window_id, vis_headed);
            let from_ref = args.get("from_ref").and_then(|v| v.as_str()).map(String::from);
            let to_ref = args.get("to_ref").and_then(|v| v.as_str()).map(String::from);

            let (from_xy, to_xy) = if from_ref.is_none() || to_ref.is_none() {
                let (bounds, _) = resolve_target_rect(adapter_ref, app, window_id, screen)?;
                let f = match (
                    args.get("from_x").and_then(|v| v.as_f64()),
                    args.get("from_y").and_then(|v| v.as_f64()),
                ) {
                    (Some(nx), Some(ny)) => Some(map_normalized_point(
                        bounds.x,
                        bounds.y,
                        bounds.width,
                        bounds.height,
                        nx,
                        ny,
                    )),
                    _ => None,
                };
                let t = match (
                    args.get("to_x").and_then(|v| v.as_f64()),
                    args.get("to_y").and_then(|v| v.as_f64()),
                ) {
                    (Some(nx), Some(ny)) => Some(map_normalized_point(
                        bounds.x,
                        bounds.y,
                        bounds.width,
                        bounds.height,
                        nx,
                        ny,
                    )),
                    _ => None,
                };
                (f, t)
            } else {
                (None, None)
            };

            let vis_ctx = agent_desktop_core::context::CommandContext::default().with_headed(true);
            let val = drag::execute(
                DragArgs {
                    from: DragEndpoint { ref_id: from_ref, xy: from_xy },
                    to: DragEndpoint { ref_id: to_ref, xy: to_xy },
                    duration_ms: args.get("duration_ms").and_then(|v| v.as_u64()),
                    drop_delay_ms: None,
                    timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
                    wait_for_scope: WaitForScope::To,
                },
                adapter_ref,
                &vis_ctx,
            )
            .map_err(map_err)?;
            Ok(attach_post_action_observation(val, args, adapter_ref, &vis_ctx, 500))
        }
        "desktop_input_paste" => {
            let text = args["text"].as_str().context("missing 'text'")?.to_string();
            let replace = args.get("replace").and_then(|v| v.as_bool()).unwrap_or(false);
            let submit = args.get("submit").and_then(|v| v.as_bool()).unwrap_or(false);
            let vis_ctx = agent_desktop_core::context::CommandContext::default().with_headed(true);

            // 1. Focus target window / click target field if specified
            focus_if_requested(adapter_ref, app, window_id, true);
            if let Some(ref_id) = args.get("ref_id").and_then(|v| v.as_str()) {
                click::execute(
                    RefArgs {
                        ref_id: ref_id.to_string(),
                        timeout_ms: None,
                    },
                    adapter_ref,
                    &vis_ctx,
                )
                .map_err(map_err)?;
                std::thread::sleep(std::time::Duration::from_millis(60));
            } else if let (Some(nx), Some(ny)) = (
                args.get("x").and_then(|v| v.as_f64()),
                args.get("y").and_then(|v| v.as_f64()),
            ) {
                let (bounds, _) = resolve_target_rect(adapter_ref, app, window_id, screen)?;
                let (abs_x, abs_y) = map_normalized_point(bounds.x, bounds.y, bounds.width, bounds.height, nx, ny);
                mouse_click::execute(
                    MouseClickArgs {
                        x: abs_x,
                        y: abs_y,
                        button: agent_desktop_core::MouseButton::Left,
                        count: 1,
                        modifiers: Vec::new(),
                        window_id: None,
                    },
                    adapter_ref,
                    &vis_ctx,
                )
                .map_err(map_err)?;
                std::thread::sleep(std::time::Duration::from_millis(60));
            }

            // 2. Snapshot current text clipboard
            let prev_clip: Option<String> = clipboard_get::execute(
                ClipboardGetArgs {
                    format: Some(ClipboardFormat::Text),
                    out: None,
                },
                adapter_ref,
                &vis_ctx,
            )
            .ok()
            .and_then(|v| v.get("text").and_then(|t| t.as_str()).map(String::from));

            // 3. Write text to clipboard
            clipboard_set::execute(
                ClipboardSetArgs {
                    text: Some(text.clone()),
                    image: None,
                    file_urls: Vec::new(),
                },
                adapter_ref,
                InteractionPolicy::headed(),
            )
            .map_err(map_err)?;

            let select_all_combo = if cfg!(target_os = "macos") { "Cmd+A" } else { "Ctrl+A" };
            let paste_combo = if cfg!(target_os = "macos") { "Cmd+V" } else { "Ctrl+V" };

            // 4. Optional select-all + paste + optional Enter
            let paste_res = (|| -> Result<()> {
                if replace {
                    press::execute(
                        PressArgs {
                            combo: select_all_combo.to_string(),
                            app: app.map(String::from),
                            window_id: window_id.map(String::from),
                            force: false,
                        },
                        adapter_ref,
                        &vis_ctx,
                    )
                    .map_err(map_err)?;
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
                press::execute(
                    PressArgs {
                        combo: paste_combo.to_string(),
                        app: app.map(String::from),
                        window_id: window_id.map(String::from),
                        force: false,
                    },
                    adapter_ref,
                    &vis_ctx,
                )
                .map_err(map_err)?;
                if submit {
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    press::execute(
                        PressArgs {
                            combo: "Enter".to_string(),
                            app: app.map(String::from),
                            window_id: window_id.map(String::from),
                            force: false,
                        },
                        adapter_ref,
                        &vis_ctx,
                    )
                    .map_err(map_err)?;
                }
                Ok(())
            })();

            // 5. Restore original text clipboard
            std::thread::sleep(std::time::Duration::from_millis(120));
            let mut restored = false;
            if let Some(old_text) = prev_clip {
                restored = clipboard_set::execute(
                    ClipboardSetArgs {
                        text: Some(old_text),
                        image: None,
                        file_urls: Vec::new(),
                    },
                    adapter_ref,
                    InteractionPolicy::headed(),
                )
                .is_ok();
            }

            paste_res?;
            let val = json!({
                "status": "ok",
                "method": "clipboard_paste",
                "chars": text.chars().count(),
                "replace": replace,
                "submit": submit,
                "clipboard_restored": restored
            });
            Ok(attach_post_action_observation(val, args, adapter_ref, &vis_ctx, 450))
        }
        "desktop_wait_for" => {
            let until_text = args.get("until_text").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let until_gone = args.get("until_gone").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            let until_frame = args.get("until_frame_changed").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
            if until_text.is_none() && until_gone.is_none() && until_frame.is_none() {
                bail!("desktop_wait_for requires at least one of 'until_text', 'until_gone', or 'until_frame_changed'");
            }
            let timeout_ms = args.get("timeout_ms").and_then(|v| v.as_u64()).unwrap_or(3000).clamp(100, 15000);
            let max_depth = args.get("max_depth").and_then(|v| v.as_u64()).unwrap_or(8).min(20) as u8;
            let want_snap = args.get("return_snapshot").and_then(|v| v.as_bool()).unwrap_or(false);

            let start = std::time::Instant::now();
            let backoff = [35u64, 60, 100, 180, 300];
            let mut polls = 0usize;
                        let mut last_snap: Option<Value> = None;

            loop {
                polls += 1;
                let mut snap = snapshot::execute(
                    SnapshotArgs {
                        app: app.map(String::from),
                        window_id: window_id.map(String::from),
                        max_depth,
                        include_bounds: false,
                        interactive_only: false,
                        compact: true,
                        surface: SnapshotSurface::Window,
                        skeleton: false,
                        root_ref: None,
                        timeout_ms: Some(2500),
                        force_electron_a11y: false,
                    },
                    adapter_ref,
                    ctx,
                )
                .map_err(map_err)?;
                annotate_snapshot_density(&mut snap);
                let cur_hash = snap
                    .get("frame_hash")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();

                let text_ok = until_text.is_none_or(|t| tree_contains_text(&snap, t));
                let gone_ok = until_gone.is_none_or(|t| !tree_contains_text(&snap, t));
                let frame_ok = until_frame.is_none_or(|prev| cur_hash != prev);

                if want_snap {
                    last_snap = Some(snap);
                }

                if text_ok && gone_ok && frame_ok {
                    let mut out = json!({
                        "status": "matched",
                        "matched": true,
                        "elapsed_ms": start.elapsed().as_millis() as u64,
                        "polls": polls,
                        "frame_hash": cur_hash
                    });
                    if let Some(s) = last_snap {
                        out["snapshot"] = s;
                    }
                    return Ok(out);
                }

                let elapsed = start.elapsed().as_millis() as u64;
                if elapsed >= timeout_ms {
                    let mut out = json!({
                        "status": "timeout",
                        "matched": false,
                        "elapsed_ms": elapsed,
                        "polls": polls,
                        "frame_hash": cur_hash,
                        "until_text": until_text,
                        "until_gone": until_gone,
                        "until_frame_changed": until_frame
                    });
                    if let Some(s) = last_snap {
                        out["snapshot"] = s;
                    }
                    return Ok(out);
                }

                let delay = backoff[(polls - 1).min(backoff.len() - 1)].min(timeout_ms - elapsed);
                std::thread::sleep(std::time::Duration::from_millis(delay));
            }
        }
        "desktop_batch" => {
            let steps = args
                .get("steps")
                .and_then(|v| v.as_array())
                .context("missing 'steps' array")?;
            if steps.is_empty() {
                bail!("'steps' array must not be empty");
            }
            if steps.len() > 12 {
                bail!("'steps' supports at most 12 actions per batch (got {})", steps.len());
            }
            let dry_run = args.get("dry_run").and_then(|v| v.as_bool()).unwrap_or(false);

            let mut plan_preview = Vec::with_capacity(steps.len());
            for (idx, step) in steps.iter().enumerate() {
                let action = step
                    .get("action")
                    .and_then(|v| v.as_str())
                    .with_context(|| format!("step[{}] missing 'action'", idx))?;
                match action {
                    "open_app" | "focus_window" | "wait" => {}
                    "click_text" => {
                        let has_t = step.get("text").and_then(|v| v.as_str()).map(|x| !x.trim().is_empty()).unwrap_or(false);
                        let has_n = step.get("near_text").and_then(|v| v.as_str()).map(|x| !x.trim().is_empty()).unwrap_or(false);
                        if !has_t && !has_n {
                            bail!("step[{}] 'click_text' requires 'text' or 'near_text'", idx);
                        }
                    }
                    "click" => {
                        step.get("ref_id").and_then(|v| v.as_str()).with_context(|| format!("step[{}] 'click' requires 'ref_id'", idx))?;
                    }
                    "click_at" | "scroll_at" => {
                        step.get("x").and_then(|v| v.as_f64()).with_context(|| format!("step[{}] '{}' requires numeric 'x'", idx, action))?;
                        step.get("y").and_then(|v| v.as_f64()).with_context(|| format!("step[{}] '{}' requires numeric 'y'", idx, action))?;
                    }
                    "type" => {
                        step.get("ref_id").and_then(|v| v.as_str()).with_context(|| format!("step[{}] 'type' requires 'ref_id'", idx))?;
                        step.get("text").and_then(|v| v.as_str()).with_context(|| format!("step[{}] 'type' requires 'text'", idx))?;
                    }
                    "input_paste" | "expect_text" | "expect_gone" => {
                        step.get("text").and_then(|v| v.as_str()).with_context(|| format!("step[{}] '{}' requires 'text'", idx, action))?;
                    }
                    "press" => {
                        step.get("combo").and_then(|v| v.as_str()).with_context(|| format!("step[{}] 'press' requires 'combo'", idx))?;
                    }
                    other => bail!("step[{}] unsupported batch action '{}'", idx, other),
                }
                plan_preview.push(json!({ "index": idx, "action": action, "valid": true }));
            }

            if dry_run {
                let target_info = resolve_target_rect(adapter_ref, app, window_id, screen)
                    .ok()
                    .map(|(b, w)| {
                        json!({
                            "bounds": { "x": b.x, "y": b.y, "width": b.width, "height": b.height },
                            "window_id": w.as_ref().map(|x| x.id.clone()),
                            "app": w.as_ref().map(|x| x.app.clone()),
                            "title": w.as_ref().map(|x| x.title.clone())
                        })
                    });
                return Ok(json!({
                    "status": "dry_run_ok",
                    "dry_run": true,
                    "validated_steps": plan_preview.len(),
                    "plan": plan_preview,
                    "target_window": target_info
                }));
            }

            let resume_step = args
                .get(guard::RESUME_STEP_KEY)
                .and_then(|v| v.as_u64())
                .unwrap_or(0) as usize;
            let batch_approved_hash = args
                .get(guard::APPROVED_HASH_KEY)
                .and_then(|v| v.as_str())
                .map(String::from);
            let batch_settle_ms = args.get("settle_ms").cloned();
            let batch_skip_settle = args.get("skip_settle").cloned();

            let mut step_results = Vec::with_capacity(steps.len());
            for (idx, step) in steps.iter().enumerate() {
                if idx < resume_step {
                    step_results.push(json!({ "index": idx, "status": "resumed_skip" }));
                    continue;
                }
                let action = step["action"].as_str().unwrap_or_default();

                if action == "wait" {
                    let ms = step.get("ms").and_then(|v| v.as_u64()).unwrap_or(300).min(15000);
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    step_results.push(json!({ "index": idx, "action": "wait", "ms": ms, "status": "ok" }));
                    continue;
                }

                if action == "click_text" {
                    let q = step.get("text").and_then(|v| v.as_str()).filter(|x| !x.trim().is_empty())
                        .or_else(|| step.get("near_text").and_then(|v| v.as_str()).filter(|x| !x.trim().is_empty()))
                        .unwrap_or_default();
                    let optional = step.get("optional").and_then(|v| v.as_bool()).unwrap_or(false);
                    let nth = step.get("nth").and_then(|v| v.as_u64()).unwrap_or(0).min(20) as usize;
                    let find_args = json!({
                        "app": step.get("app").and_then(|v| v.as_str()).or(app),
                        "window_id": step.get("window_id").and_then(|v| v.as_str()).or(window_id),
                        "root_ref": step.get("root_ref").cloned().unwrap_or(Value::Null),
                        "text": q,
                        "near_text": step.get("near_text").cloned().unwrap_or(Value::Null),
                        "role": step.get("role").cloned().unwrap_or(Value::Null),
                        "native_id": step.get("native_id").cloned().unwrap_or(Value::Null),
                        "exact": step.get("exact").and_then(|v| v.as_bool()).unwrap_or(false),
                        "limit": (nth + 5).min(50)
                    });
                    let found = exec_single_desktop_step("desktop_find", &find_args, adapter_ref, ctx)?;
                    let matched_ref = found.get("matches").and_then(|v| v.as_array())
                        .and_then(|arr| arr.get(nth))
                        .and_then(|m| m.get("ref_id")).and_then(|v| v.as_str()).map(String::from);
                    if let Some(ref_id) = matched_ref {
                        let step_headed = step.get("headed").and_then(|v| v.as_bool()).unwrap_or(headed);
                        let mut click_args = json!({
                            "app": step.get("app").and_then(|v| v.as_str()).or(app),
                            "window_id": step.get("window_id").and_then(|v| v.as_str()).or(window_id),
                            "ref_id": ref_id,
                            "headed": step_headed,
                            "return_snapshot": false,
                            "return_screenshot": false
                        });
                        if let Some(obj) = click_args.as_object_mut() {
                            if let Some(ref h) = batch_approved_hash {
                                if idx == resume_step {
                                    obj.insert(guard::APPROVED_HASH_KEY.into(), json!(h));
                                }
                            }
                            if let Some(v) = step.get("settle_ms").cloned().or_else(|| batch_settle_ms.clone()) {
                                obj.insert("settle_ms".into(), v);
                            }
                            if let Some(v) = step.get("skip_settle").cloned().or_else(|| batch_skip_settle.clone()) {
                                obj.insert("skip_settle".into(), v);
                            }
                        }
                        let step_ctx = agent_desktop_core::context::CommandContext::default().with_headed(step_headed);
                        let res = match exec_single_desktop_step("desktop_click", &click_args, adapter_ref, &step_ctx) {
                            Ok(r) => r,
                            Err(e) => {
                                let msg = e.to_string();
                                if let Some(pos) = msg.find(guard::ERROR_PREFIX_BLOCKED) {
                                    let j = msg[pos + guard::ERROR_PREFIX_BLOCKED.len()..].trim();
                                    if let Ok(mut pv) = serde_json::from_str::<Value>(j) {
                                        pv["failed_step_index"] = json!(idx);
                                        bail!("{}{}", guard::ERROR_PREFIX_BLOCKED, pv);
                                    }
                                }
                                return Err(e);
                            }
                        };
                        step_results.push(json!({ "index": idx, "action": "click_text", "text": q, "ref_id": ref_id, "status": "ok", "result": res }));
                    } else if optional {
                        step_results.push(json!({ "index": idx, "action": "click_text", "text": q, "status": "skipped", "matched": false }));
                    } else {
                        bail!("desktop_batch failed at step[{}] (click_text '{}'): no matching element found (completed {}/{} steps)", idx, q, idx, steps.len());
                    }
                    continue;
                }

                if action == "expect_text" || action == "expect_gone" {
                    let expected = step["text"].as_str().unwrap_or_default();
                    let wait_args = json!({
                        "app": step.get("app").and_then(|v| v.as_str()).or(app),
                        "window_id": step.get("window_id").and_then(|v| v.as_str()).or(window_id),
                        "until_text": if action == "expect_text" { json!(expected) } else { Value::Null },
                        "until_gone": if action == "expect_gone" { json!(expected) } else { Value::Null },
                        "timeout_ms": step.get("timeout_ms").and_then(|v| v.as_u64()).unwrap_or(800).clamp(100, 15000),
                        "return_snapshot": false
                    });
                    let check = exec_single_desktop_step("desktop_wait_for", &wait_args, adapter_ref, ctx)?;
                    if !check.get("matched").and_then(|v| v.as_bool()).unwrap_or(false) {
                        bail!(
                            "[EXPECTATION_FAILED] desktop_batch halted at step[{}] ({} '{}'): condition not met within {}ms (completed {}/{} steps; remaining steps were NOT dispatched)",
                            idx,
                            action,
                            expected,
                            check.get("elapsed_ms").and_then(|v| v.as_u64()).unwrap_or(0),
                            idx,
                            steps.len()
                        );
                    }
                    step_results.push(json!({
                        "index": idx,
                        "action": action,
                        "text": expected,
                        "status": "matched",
                        "elapsed_ms": check.get("elapsed_ms")
                    }));
                    continue;
                }

                let mut step_args = step.clone();
                if let Some(obj) = step_args.as_object_mut() {
                    if !obj.contains_key("app") {
                        if let Some(t) = obj.get("target").and_then(|v| v.as_str()).map(String::from) {
                            obj.insert("app".into(), json!(t));
                        } else if let Some(a) = app {
                            obj.insert("app".into(), json!(a));
                        }
                    }
                    if !obj.contains_key("window_id") {
                        if let Some(w) = window_id {
                            obj.insert("window_id".into(), json!(w));
                        }
                    }
                    if !obj.contains_key("headed") {
                        obj.insert("headed".into(), json!(headed));
                    }
                    obj.insert("return_snapshot".into(), json!(false));
                    obj.insert("return_screenshot".into(), json!(false));
                    if let Some(ref h) = batch_approved_hash {
                        if idx == resume_step {
                            obj.insert(guard::APPROVED_HASH_KEY.into(), json!(h));
                        }
                    }
                    if !obj.contains_key("settle_ms") {
                        if let Some(ref v) = batch_settle_ms {
                            obj.insert("settle_ms".into(), v.clone());
                        }
                    }
                    if !obj.contains_key("skip_settle") {
                        if let Some(ref v) = batch_skip_settle {
                            obj.insert("skip_settle".into(), v.clone());
                        }
                    }
                }

                let sub_tool = match action {
                    "open_app" | "focus_window" => "desktop_focus_window",
                    "click" => "desktop_click",
                    "click_at" => "desktop_click_at",
                    "type" => "desktop_type",
                    "input_paste" => "desktop_input_paste",
                    "press" => "desktop_press",
                    "scroll_at" => "desktop_scroll_at",
                    other => bail!("step[{}] unsupported batch action '{}'", idx, other),
                };

                let step_ctx = agent_desktop_core::context::CommandContext::default()
                    .with_headed(step_args.get("headed").and_then(|v| v.as_bool()).unwrap_or(headed));

                match exec_single_desktop_step(sub_tool, &step_args, adapter_ref, &step_ctx) {
                    Ok(res) => step_results.push(json!({
                        "index": idx,
                        "action": action,
                        "status": "ok",
                        "result": res
                    })),
                    Err(e) => {
                        let msg = e.to_string();
                        if let Some(pos) = msg.find(guard::ERROR_PREFIX_BLOCKED) {
                            let j = msg[pos + guard::ERROR_PREFIX_BLOCKED.len()..].trim();
                            if let Ok(mut pv) = serde_json::from_str::<Value>(j) {
                                pv["failed_step_index"] = json!(idx);
                                bail!("{}{}", guard::ERROR_PREFIX_BLOCKED, pv);
                            }
                        }
                        if msg.contains(guard::ERROR_PREFIX_STALE) {
                            return Err(e);
                        }
                        bail!(
                            "desktop_batch failed at step[{}] ({}): {} (completed {}/{} steps)",
                            idx,
                            action,
                            e,
                            idx,
                            steps.len()
                        );
                    }
                }
            }

            let val = json!({
                "status": "ok",
                "completed_steps": step_results.len(),
                "steps": step_results
            });
            Ok(attach_post_action_observation(val, args, adapter_ref, ctx, 350))
        }
        "desktop_list_windows" => list_windows::execute(
            ListWindowsArgs {
                app: app.map(String::from),
                timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
            },
            adapter_ref,
        )
        .map_err(map_err),
        "desktop_list_apps" => list_apps::execute(
            ListAppsArgs {
                app: app.map(String::from),
                timeout_ms: args.get("timeout_ms").and_then(|v| v.as_u64()),
            },
            adapter_ref,
        )
        .map_err(map_err),
        "desktop_focus_window" => focus_window::execute(
            FocusWindowArgs {
                window_id: window_id.map(String::from),
                app: app.map(String::from),
                title: args.get("title").and_then(|v| v.as_str()).map(String::from),
            },
            adapter_ref,
            InteractionPolicy::headed(),
        )
        .map_err(map_err),
        "desktop_close_app" => close_app::execute(
            CloseAppArgs {
                app: args["app"].as_str().context("missing 'app'")?.to_string(),
                window_id: window_id.map(String::from),
                force: args.get("force").and_then(|v| v.as_bool()).unwrap_or(false),
                policy: InteractionPolicy::headless(),
            },
            adapter_ref,
        )
        .map_err(map_err),
        other => bail!("Unknown desktop tool: {}", other),
    }
}

#[cfg(feature = "embedded")]
fn exec_embedded_sync(tool: &str, args: &Value) -> Result<String> {
    use agent_desktop_core::{adapter::PlatformAdapter, context::CommandContext};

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

    let val = exec_single_desktop_step(tool, args, adapter_ref, &ctx)?;
    Ok(serde_json::to_string_pretty(&val)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_normalized_grid_coordinates_with_clamping() {
        assert_eq!(map_normalized_point(100.0, 200.0, 800.0, 600.0, 500.0, 500.0), (500.0, 500.0));
        assert_eq!(map_normalized_point(100.0, 200.0, 800.0, 600.0, 0.0, 1000.0), (100.0, 800.0));
        assert_eq!(map_normalized_point(0.0, 0.0, 1000.0, 500.0, -50.0, 1200.0), (0.0, 500.0));
    }

    #[test]
    fn detects_empty_thin_and_rich_snapshots() {
        let mut empty = json!({ "tree": "window 'QQ'" });
        annotate_snapshot_density(&mut empty);
        assert_eq!(empty["tree_status"], "empty");
        assert_eq!(empty["element_count"], 0);
        assert!(empty.get("hint").is_some());

        let mut thin = json!({ "tree": "button 'Close' [@s1234:e1]\nbutton 'Min' [@s1234:e2]" });
        annotate_snapshot_density(&mut thin);
        assert_eq!(thin["tree_status"], "thin");
        assert_eq!(thin["element_count"], 2);
        assert!(thin.get("hint").is_some());

        let mut rich = json!({
            "elements": [
                {"ref": "@s1234:e1"},
                {"ref": "@s1234:e2"},
                {"ref": "@s1234:e3"}
            ]
        });
        annotate_snapshot_density(&mut rich);
        assert_eq!(rich["tree_status"], "rich");
        assert_eq!(rich["element_count"], 3);
        assert!(rich.get("hint").is_none());
    }

    #[test]
    fn frame_hash_is_stable_across_snapshot_ids_and_detects_ui_changes() {
        let a = json!({
            "snapshot_id": "s1111",
            "tree": { "name": "Save", "ref_id": "@s1111:e1", "value": "Draft" }
        });
        let b = json!({
            "snapshot_id": "s9999",
            "tree": { "name": "Save", "ref_id": "@s9999:e1", "value": "Draft" }
        });
        let c = json!({
            "snapshot_id": "s9999",
            "tree": { "name": "Save", "ref_id": "@s9999:e1", "value": "Saved!" }
        });
        assert_eq!(compute_frame_hash(&a), compute_frame_hash(&b));
        assert_ne!(compute_frame_hash(&b), compute_frame_hash(&c));
        assert!(tree_contains_text(&c, "saved!"));
        assert!(!tree_contains_text(&c, "s9999"));
    }

    #[test]
    fn desktop_schemas_expose_all_16_tools() {
        let schemas = desktop_tool_schemas();
        assert_eq!(schemas.len(), 16);
        for name in [
            "desktop_snapshot",
            "desktop_find",
            "desktop_click",
            "desktop_type",
            "desktop_press",
            "desktop_screenshot",
            "desktop_click_at",
            "desktop_scroll_at",
            "desktop_drag",
            "desktop_input_paste",
            "desktop_wait_for",
            "desktop_batch",
            "desktop_list_windows",
            "desktop_list_apps",
            "desktop_focus_window",
            "desktop_close_app",
        ] {
            assert!(is_desktop_tool(name), "missing tool {}", name);
        }
    }

    #[test]
    fn normalize_key_combo_maps_cross_platform_aliases() {
        assert_eq!(normalize_key_combo("Control+Return"), "Ctrl+Enter");
        assert_eq!(normalize_key_combo("Win+R"), "Meta+R");
        assert_eq!(normalize_key_combo("Option+Esc"), "Alt+Escape");
        assert_eq!(normalize_key_combo("Shift+PgDn"), "Shift+PageDown");
        assert_eq!(normalize_key_combo("Ctrl+Bs"), "Ctrl+Backspace");
        assert_eq!(normalize_key_combo("Spacebar"), "Space");
    }

    #[test]
    fn enrich_row_context_attaches_row_text_and_nearby_actions() {
        let mut snap = json!({
            "tree": {
                "role": "List",
                "children": [
                    {
                        "role": "ListItem",
                        "children": [
                            { "role": "StaticText", "name": "Order #1024" },
                            { "ref_id": "@s1:e1", "role": "Button", "name": "View" },
                            { "ref_id": "@s1:e2", "role": "Button", "name": "Cancel" }
                        ]
                    }
                ]
            }
        });
        enrich_row_context(&mut snap);
        let btn = &snap["tree"]["children"][0]["children"][1];
        assert!(btn["row_text"].as_str().unwrap_or("").contains("Order #1024"));
        let nearby = btn["nearby_actions"].as_array().unwrap();
        assert_eq!(nearby.len(), 1);
        assert_eq!(nearby[0]["ref_id"], "@s1:e2");
    }

    #[test]
    fn frame_hash_ignores_volatile_clock_ticks() {
        let a = json!({ "tree": { "role": "Window", "children": [{ "role": "Text", "name": "12:34:56" }] } });
        let b = json!({ "tree": { "role": "Window", "children": [{ "role": "Text", "name": "12:34:57" }] } });
        assert_eq!(compute_frame_hash(&a), compute_frame_hash(&b));
    }
}

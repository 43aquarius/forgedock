use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use image::{
    codecs::jpeg::JpegEncoder,
    imageops::FilterType,
    ColorType, GenericImageView,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;

/// Thumbnail dimensions for fast perceptual frame-change gating (modeled after Freefall's 96x60 gate).
pub const THUMB_W: u32 = 96;
pub const THUMB_H: u32 = 60;
pub const DEFAULT_MAX_EDGE: u32 = 1280;
pub const DEFAULT_JPEG_QUALITY: u8 = 72;
pub const DEFAULT_DIFF_THRESHOLD: f32 = 1.5;

/// Compute resized dimensions with the long edge capped at `max_edge`, keeping aspect ratio
/// and never upscaling smaller images.
pub fn fit_size(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let long_edge = width.max(height);
    if long_edge == 0 || max_edge == 0 || long_edge <= max_edge {
        return (width, height);
    }
    let scale = max_edge as f64 / long_edge as f64;
    let nw = ((width as f64 * scale).round() as u32).max(1);
    let nh = ((height as f64 * scale).round() as u32).max(1);
    (nw, nh)
}

#[derive(Debug, Clone)]
pub struct CompressedFrame {
    pub jpeg_bytes: Vec<u8>,
    pub orig_width: u32,
    pub orig_height: u32,
    pub width: u32,
    pub height: u32,
    pub thumbnail: Vec<u8>,
}

/// Decode an image (PNG or JPEG), downscale its long edge to `max_edge`, compute a 96x60
/// grayscale thumbnail for change gating, and encode to compact RGB JPEG.
pub fn compress_image_to_jpeg(
    raw_bytes: &[u8],
    max_edge: u32,
    quality: u8,
) -> Result<CompressedFrame> {
    let img = image::load_from_memory(raw_bytes).context("Failed to decode screenshot image")?;
    let (orig_width, orig_height) = img.dimensions();
    let (target_w, target_h) = fit_size(orig_width, orig_height, max_edge.clamp(320, 4096));

    let resized = if (target_w, target_h) == (orig_width, orig_height) {
        img
    } else {
        img.resize_exact(target_w, target_h, FilterType::Triangle)
    };

    let thumb_img = resized
        .grayscale()
        .resize_exact(THUMB_W, THUMB_H, FilterType::Triangle)
        .to_luma8();
    let thumbnail = thumb_img.into_raw();

    let rgb = resized.to_rgb8();
    let (width, height) = rgb.dimensions();
    let mut jpeg_bytes = Vec::with_capacity((width * height / 12) as usize);
    let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, quality.clamp(30, 95));
    encoder
        .encode(&rgb, width, height, ColorType::Rgb8.into())
        .context("Failed to encode JPEG screenshot")?;

    Ok(CompressedFrame {
        jpeg_bytes,
        orig_width,
        orig_height,
        width,
        height,
        thumbnail,
    })
}

#[derive(Debug, Clone, Copy)]
pub struct FrameDelta {
    pub seq: u64,
    pub changed: bool,
    pub diff_score: f32,
}

#[derive(Default)]
struct GateEntry {
    seq: u64,
    last_thumb: Option<Vec<u8>>,
}

/// Thread-safe per-target visual change gate (96x60 grayscale MAD, inspired by Freefall's ChangeGate).
#[derive(Default)]
pub struct FrameChangeGate {
    entries: Mutex<HashMap<String, GateEntry>>,
}

impl FrameChangeGate {
    /// Compare `thumb` against the previous frame for `key` and return `(seq, changed, diff_score)`.
    pub fn check(&self, key: &str, thumb: &[u8], threshold: f32) -> FrameDelta {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(key.to_string()).or_default();
        entry.seq += 1;

        let diff_score = match &entry.last_thumb {
            Some(prev) if prev.len() == thumb.len() && !thumb.is_empty() => {
                let sum: u64 = prev
                    .iter()
                    .zip(thumb.iter())
                    .map(|(&a, &b)| (a as i32 - b as i32).unsigned_abs() as u64)
                    .sum();
                sum as f32 / thumb.len() as f32
            }
            _ => 255.0,
        };

        let changed = diff_score >= threshold;
        if changed || entry.last_thumb.is_none() {
            entry.last_thumb = Some(thumb.to_vec());
        }

        FrameDelta {
            seq: entry.seq,
            changed,
            diff_score: (diff_score * 100.0).round() / 100.0,
        }
    }
}

/// Result of extracting an embedded screenshot payload for MCP multi-part (`text` + `image`) output.
pub struct McpVisualPayload {
    pub metadata_json: String,
    pub image_base64: String,
    pub mime_type: String,
}

/// Inspect a screenshot tool's JSON output (`desktop_screenshot` or `pc_screenshot`).
/// If it contains base64 image bytes (`base64` or `data`), compress to compact JPEG, evaluate
/// `FrameChangeGate`, strip the raw base64 blob from metadata, and return both compact metadata
/// JSON and MCP `ImageContent`-ready base64 JPEG.
pub fn extract_and_compress_mcp_image(
    raw_json: &str,
    gate: &FrameChangeGate,
    gate_key: &str,
    node_id: &str,
    max_edge: u32,
    quality: u8,
) -> Option<McpVisualPayload> {
    let mut val: Value = serde_json::from_str(raw_json).ok()?;
    let root_obj = val.as_object_mut()?;

    let (target_obj, raw_b64) = if let Some(b64) = root_obj
        .remove("base64")
        .or_else(|| root_obj.remove("data"))
        .and_then(|v| v.as_str().map(|s| s.to_string()))
    {
        (root_obj, b64)
    } else if let Some(nested) = root_obj
        .get_mut("post_action_screenshot")
        .and_then(|v| v.as_object_mut())
    {
        let b64 = nested
            .remove("base64")
            .or_else(|| nested.remove("data"))
            .and_then(|v| v.as_str().map(|s| s.to_string()))?;
        (nested, b64)
    } else if let Some(nested) = root_obj
        .get_mut("screenshot")
        .and_then(|v| v.as_object_mut())
    {
        let b64 = nested
            .remove("base64")
            .or_else(|| nested.remove("data"))
            .and_then(|v| v.as_str().map(|s| s.to_string()))?;
        (nested, b64)
    } else {
        return None;
    };

    let trimmed = raw_b64.trim();
    if trimmed.is_empty() {
        return None;
    }
    let b64_body = trimmed
        .split_once(";base64,")
        .map(|(_, rest)| rest)
        .unwrap_or(trimmed);

    let decoded = BASE64.decode(b64_body).ok()?;
    let frame = compress_image_to_jpeg(&decoded, max_edge, quality).ok()?;
    let delta = gate.check(gate_key, &frame.thumbnail, DEFAULT_DIFF_THRESHOLD);

    target_obj.insert("mime_type".into(), json!("image/jpeg"));
    target_obj.insert("orig_width".into(), json!(frame.orig_width));
    target_obj.insert("orig_height".into(), json!(frame.orig_height));
    target_obj.insert("width".into(), json!(frame.width));
    target_obj.insert("height".into(), json!(frame.height));
    target_obj.insert("encoded_bytes".into(), json!(frame.jpeg_bytes.len()));
    target_obj.insert("frame_seq".into(), json!(delta.seq));
    target_obj.insert("changed".into(), json!(delta.changed));
    target_obj.insert("diff_score".into(), json!(delta.diff_score));
    target_obj.insert("node".into(), json!(node_id));

    let metadata_json = serde_json::to_string_pretty(&val).ok()?;
    let image_base64 = BASE64.encode(&frame.jpeg_bytes);

    Some(McpVisualPayload {
        metadata_json,
        image_base64,
        mime_type: "image/jpeg".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};
    use std::io::Cursor;

    fn make_solid_png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
        let img = ImageBuffer::from_fn(w, h, |_, _| Rgb(rgb));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn fit_size_caps_long_edge_without_upscaling() {
        assert_eq!(fit_size(2560, 1440, 1280), (1280, 720));
        assert_eq!(fit_size(800, 600, 1280), (800, 600));
        assert_eq!(fit_size(1080, 2160, 1280), (640, 1280));
    }

    #[test]
    fn compress_and_change_gate_detects_identical_vs_modified_frames() {
        let png_dark = make_solid_png(1920, 1080, [20, 20, 20]);
        let png_light = make_solid_png(1920, 1080, [220, 220, 220]);

        let f1 = compress_image_to_jpeg(&png_dark, 1280, 72).unwrap();
        assert_eq!((f1.orig_width, f1.orig_height), (1920, 1080));
        assert_eq!((f1.width, f1.height), (1280, 720));
        assert_eq!(f1.thumbnail.len(), (THUMB_W * THUMB_H) as usize);

        let gate = FrameChangeGate::default();
        let d1 = gate.check("local:screen", &f1.thumbnail, DEFAULT_DIFF_THRESHOLD);
        assert_eq!(d1.seq, 1);
        assert!(d1.changed);

        // Identical frame should not trigger `changed`
        let f2 = compress_image_to_jpeg(&png_dark, 1280, 72).unwrap();
        let d2 = gate.check("local:screen", &f2.thumbnail, DEFAULT_DIFF_THRESHOLD);
        assert_eq!(d2.seq, 2);
        assert!(!d2.changed);
        assert!(d2.diff_score < 0.5);

        // Bright frame should trigger `changed` with large diff_score
        let f3 = compress_image_to_jpeg(&png_light, 1280, 72).unwrap();
        let d3 = gate.check("local:screen", &f3.thumbnail, DEFAULT_DIFF_THRESHOLD);
        assert_eq!(d3.seq, 3);
        assert!(d3.changed);
        assert!(d3.diff_score > 100.0);
    }

    #[test]
    fn extract_and_compress_mcp_image_strips_base64_and_returns_jpeg() {
        let png = make_solid_png(1600, 900, [40, 120, 200]);
        let raw_json = json!({
            "path": ".forgedock/screenshots/shot.png",
            "status": "ok",
            "base64": BASE64.encode(&png)
        })
        .to_string();

        let gate = FrameChangeGate::default();
        let out = extract_and_compress_mcp_image(&raw_json, &gate, "yc:screen", "yc", 1280, 72)
            .expect("should extract visual payload");
        assert_eq!(out.mime_type, "image/jpeg");

        let meta: Value = serde_json::from_str(&out.metadata_json).unwrap();
        assert!(meta.get("base64").is_none());
        assert!(meta.get("data").is_none());
        assert_eq!(meta["width"], 1280);
        assert_eq!(meta["height"], 720);
        assert_eq!(meta["frame_seq"], 1);
        assert_eq!(meta["changed"], true);
        assert_eq!(meta["node"], "yc");

        // Decoded JPEG must be valid image bytes
        let jpeg_bytes = BASE64.decode(&out.image_base64).unwrap();
        let decoded = image::load_from_memory(&jpeg_bytes).unwrap();
        assert_eq!(decoded.dimensions(), (1280, 720));
    }

    #[test]
    fn extract_and_compress_mcp_image_supports_nested_post_action_screenshot() {
        let png = make_solid_png(1400, 800, [80, 160, 40]);
        let raw_json = json!({
            "action": "click",
            "ok": true,
            "post_action_screenshot": {
                "base64": BASE64.encode(&png),
                "format": "png"
            }
        })
        .to_string();

        let gate = FrameChangeGate::default();
        let payload =
            extract_and_compress_mcp_image(&raw_json, &gate, "local:click", "local", 1280, 72)
                .unwrap();
        assert_eq!(payload.mime_type, "image/jpeg");
        assert!(!payload.image_base64.is_empty());
        let meta: Value = serde_json::from_str(&payload.metadata_json).unwrap();
        assert_eq!(meta["action"], "click");
        assert!(meta["post_action_screenshot"].get("base64").is_none());
        assert_eq!(meta["post_action_screenshot"]["width"], 1280);
        assert_eq!(meta["post_action_screenshot"]["frame_seq"], 1);
    }
}

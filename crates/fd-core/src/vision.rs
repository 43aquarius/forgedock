use anyhow::{Context, Result};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use image::{
    codecs::jpeg::JpegEncoder,
    imageops::FilterType,
    ColorType, GenericImageView, Rgb, RgbImage,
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

/// Options controlling screenshot cropping, downscaling, grid overlay, and MCP payload formatting.
#[derive(Debug, Clone, Copy)]
pub struct VisionOptions {
    pub max_edge: u32,
    pub quality: u8,
    /// Optional normalized `[x1, y1, x2, y2]` region in `0..1000` coordinates to crop before resizing.
    pub crop: Option<[u32; 4]>,
    /// Overlay a `0..1000` normalized coordinate grid with numeric labels directly onto the JPEG.
    pub grid: bool,
    /// Embed `image_base64` directly inside `metadata_json` (for text-only MCP hosts that strip ImageContent).
    pub include_base64: bool,
}

impl Default for VisionOptions {
    fn default() -> Self {
        Self {
            max_edge: DEFAULT_MAX_EDGE,
            quality: DEFAULT_JPEG_QUALITY,
            crop: None,
            grid: false,
            include_base64: false,
        }
    }
}

/// Parse an optional `[x1, y1, x2, y2]` normalized `0..1000` crop rectangle from JSON tool args.
pub fn parse_crop_arg(val: Option<&Value>) -> Option<[u32; 4]> {
    let arr = val?.as_array()?;
    if arr.len() != 4 {
        return None;
    }
    let x1 = arr[0].as_u64()?.min(1000) as u32;
    let y1 = arr[1].as_u64()?.min(1000) as u32;
    let x2 = arr[2].as_u64()?.min(1000) as u32;
    let y2 = arr[3].as_u64()?.min(1000) as u32;
    if x2 <= x1 || y2 <= y1 {
        return None;
    }
    Some([x1, y1, x2, y2])
}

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

/// Compact 3x5 pixel bitmap glyphs for digits '0'..'9' (each row is 3 bits, MSB left).
fn digit_glyph(d: u8) -> [u8; 5] {
    match d {
        0 => [0b111, 0b101, 0b101, 0b101, 0b111],
        1 => [0b010, 0b110, 0b010, 0b010, 0b111],
        2 => [0b111, 0b001, 0b111, 0b100, 0b111],
        3 => [0b111, 0b001, 0b111, 0b001, 0b111],
        4 => [0b101, 0b101, 0b111, 0b001, 0b001],
        5 => [0b111, 0b100, 0b111, 0b001, 0b111],
        6 => [0b111, 0b100, 0b111, 0b101, 0b111],
        7 => [0b111, 0b001, 0b001, 0b010, 0b010],
        8 => [0b111, 0b101, 0b111, 0b101, 0b111],
        9 => [0b111, 0b101, 0b111, 0b001, 0b111],
        _ => [0; 5],
    }
}

fn draw_number_badge(img: &mut RgbImage, x0: u32, y0: u32, value: u32, scale: u32) {
    let text = value.to_string();
    let char_w = 3 * scale;
    let char_h = 5 * scale;
    let gap = scale;
    let pad = scale.max(1);
    let total_w =
        text.len() as u32 * char_w + (text.len().saturating_sub(1) as u32) * gap + pad * 2;
    let total_h = char_h + pad * 2;
    let (w, h) = img.dimensions();
    if x0 >= w || y0 >= h {
        return;
    }

    let bx_end = (x0 + total_w).min(w);
    let by_end = (y0 + total_h).min(h);
    for py in y0..by_end {
        for px in x0..bx_end {
            let p = img.get_pixel_mut(px, py);
            p[0] /= 4;
            p[1] /= 4;
            p[2] /= 4;
        }
    }

    let mut cx = x0 + pad;
    let cy = y0 + pad;
    for b in text.bytes() {
        if !b.is_ascii_digit() {
            continue;
        }
        let glyph = digit_glyph(b - b'0');
        for (row_idx, &bits) in glyph.iter().enumerate() {
            for col_idx in 0..3u32 {
                if (bits & (1 << (2 - col_idx))) != 0 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = cx + col_idx * scale + sx;
                            let py = cy + (row_idx as u32) * scale + sy;
                            if px < w && py < h {
                                img.put_pixel(px, py, Rgb([255, 240, 80]));
                            }
                        }
                    }
                }
            }
        }
        cx += char_w + gap;
    }
}

/// Overlay a normalized `0..1000` coordinate grid directly onto `rgb`.
/// When `crop` is provided, grid lines and labels reflect the original full-screen `0..1000` coordinates.
pub fn draw_coord_grid(rgb: &mut RgbImage, crop: Option<[u32; 4]>) {
    let (w, h) = rgb.dimensions();
    if w < 32 || h < 32 {
        return;
    }
    let [nx1, ny1, nx2, ny2] = crop.unwrap_or([0, 0, 1000, 1000]);
    let span_x = (nx2 - nx1).max(1);
    let span_y = (ny2 - ny1).max(1);
    let step_x = if span_x <= 400 { 50 } else { 100 };
    let step_y = if span_y <= 400 { 50 } else { 100 };
    let scale = if w.max(h) >= 720 { 2 } else { 1 };

    let mut gx = ((nx1 / step_x) + 1) * step_x;
    while gx < nx2 {
        let px = (((gx - nx1) as f64 / span_x as f64) * w as f64).round() as u32;
        if px < w {
            for py in 0..h {
                let p = rgb.get_pixel_mut(px, py);
                p[0] = ((p[0] as u16 + 255 * 2) / 3) as u8;
                p[1] = (p[1] as u16 / 3) as u8;
                p[2] = (p[2] as u16 / 3) as u8;
            }
            draw_number_badge(rgb, (px + 2).min(w.saturating_sub(1)), 2, gx, scale);
        }
        gx += step_x;
    }

    let mut gy = ((ny1 / step_y) + 1) * step_y;
    while gy < ny2 {
        let py = (((gy - ny1) as f64 / span_y as f64) * h as f64).round() as u32;
        if py < h {
            for px in 0..w {
                let p = rgb.get_pixel_mut(px, py);
                p[0] = ((p[0] as u16 + 255 * 2) / 3) as u8;
                p[1] = (p[1] as u16 / 3) as u8;
                p[2] = (p[2] as u16 / 3) as u8;
            }
            draw_number_badge(rgb, 2, (py + 2).min(h.saturating_sub(1)), gy, scale);
        }
        gy += step_y;
    }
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
    compress_image_to_jpeg_with_options(
        raw_bytes,
        VisionOptions {
            max_edge,
            quality,
            ..VisionOptions::default()
        },
    )
}

/// Decode an image (PNG or JPEG), optionally crop to a `0..1000` normalized rectangle, downscale
/// its long edge to `max_edge`, optionally overlay a `0..1000` coordinate grid, compute a 96x60
/// grayscale thumbnail for change gating, and encode to compact RGB JPEG.
pub fn compress_image_to_jpeg_with_options(
    raw_bytes: &[u8],
    opts: VisionOptions,
) -> Result<CompressedFrame> {
    let img = image::load_from_memory(raw_bytes).context("Failed to decode screenshot image")?;
    let (orig_width, orig_height) = img.dimensions();

    let working = if let Some([nx1, ny1, nx2, ny2]) = opts.crop {
        let px1 = ((nx1 as f64 / 1000.0) * orig_width as f64).floor() as u32;
        let py1 = ((ny1 as f64 / 1000.0) * orig_height as f64).floor() as u32;
        let px2 = ((nx2 as f64 / 1000.0) * orig_width as f64).ceil() as u32;
        let py2 = ((ny2 as f64 / 1000.0) * orig_height as f64).ceil() as u32;
        let cx = px1.min(orig_width.saturating_sub(1));
        let cy = py1.min(orig_height.saturating_sub(1));
        let cw = px2.saturating_sub(cx).max(1).min(orig_width - cx);
        let ch = py2.saturating_sub(cy).max(1).min(orig_height - cy);
        img.crop_imm(cx, cy, cw, ch)
    } else {
        img
    };

    let (work_w, work_h) = working.dimensions();
    let (target_w, target_h) = fit_size(work_w, work_h, opts.max_edge.clamp(240, 4096));

    let resized = if (target_w, target_h) == (work_w, work_h) {
        working
    } else {
        working.resize_exact(target_w, target_h, FilterType::Triangle)
    };

    let thumb_img = resized
        .grayscale()
        .resize_exact(THUMB_W, THUMB_H, FilterType::Triangle)
        .to_luma8();
    let thumbnail = thumb_img.into_raw();

    let mut rgb = resized.to_rgb8();
    if opts.grid {
        draw_coord_grid(&mut rgb, opts.crop);
    }

    let (width, height) = rgb.dimensions();
    let mut jpeg_bytes = Vec::with_capacity((width * height / 12) as usize);
    let mut encoder = JpegEncoder::new_with_quality(&mut jpeg_bytes, opts.quality.clamp(20, 95));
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
    pub inline_in_text: bool,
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
    extract_and_compress_mcp_image_with_options(
        raw_json,
        gate,
        gate_key,
        node_id,
        VisionOptions {
            max_edge,
            quality,
            ..VisionOptions::default()
        },
    )
}

/// Extended variant supporting `crop`, `grid` overlay, and `include_base64` text passthrough.
pub fn extract_and_compress_mcp_image_with_options(
    raw_json: &str,
    gate: &FrameChangeGate,
    gate_key: &str,
    node_id: &str,
    opts: VisionOptions,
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
        .get_mut("post_screenshot")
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
    let frame = compress_image_to_jpeg_with_options(&decoded, opts).ok()?;
    let delta = gate.check(gate_key, &frame.thumbnail, DEFAULT_DIFF_THRESHOLD);
    let image_base64 = BASE64.encode(&frame.jpeg_bytes);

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
    if let Some(crop) = opts.crop {
        target_obj.insert("crop".into(), json!(crop));
    }
    if opts.grid {
        target_obj.insert("grid".into(), json!(true));
    }
    if opts.include_base64 {
        target_obj.insert("image_base64".into(), json!(&image_base64));
    }

    let metadata_json = serde_json::to_string_pretty(&val).ok()?;

    Some(McpVisualPayload {
        metadata_json,
        image_base64,
        mime_type: "image/jpeg".to_string(),
        inline_in_text: opts.include_base64,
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

        let f2 = compress_image_to_jpeg(&png_dark, 1280, 72).unwrap();
        let d2 = gate.check("local:screen", &f2.thumbnail, DEFAULT_DIFF_THRESHOLD);
        assert_eq!(d2.seq, 2);
        assert!(!d2.changed);
        assert!(d2.diff_score < 0.5);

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
        assert!(!out.inline_in_text);

        let meta: Value = serde_json::from_str(&out.metadata_json).unwrap();
        assert!(meta.get("base64").is_none());
        assert!(meta.get("data").is_none());
        assert!(meta.get("image_base64").is_none());
        assert_eq!(meta["width"], 1280);
        assert_eq!(meta["height"], 720);
        assert_eq!(meta["frame_seq"], 1);
        assert_eq!(meta["changed"], true);
        assert_eq!(meta["node"], "yc");

        let jpeg_bytes = BASE64.decode(&out.image_base64).unwrap();
        let decoded = image::load_from_memory(&jpeg_bytes).unwrap();
        assert_eq!(decoded.dimensions(), (1280, 720));
    }

    #[test]
    fn extract_with_options_supports_crop_grid_and_inline_base64() {
        let png = make_solid_png(1000, 2000, [30, 60, 90]);
        let raw_json = json!({
            "status": "ok",
            "base64": BASE64.encode(&png)
        })
        .to_string();

        let gate = FrameChangeGate::default();
        let opts = VisionOptions {
            max_edge: 400,
            quality: 35,
            crop: Some([200, 250, 700, 750]),
            grid: true,
            include_base64: true,
        };
        let out = extract_and_compress_mcp_image_with_options(
            &raw_json,
            &gate,
            "android:screen",
            "android",
            opts,
        )
        .expect("should extract with options");

        assert!(out.inline_in_text);
        let meta: Value = serde_json::from_str(&out.metadata_json).unwrap();
        assert_eq!(meta["grid"], true);
        assert_eq!(meta["crop"], json!([200, 250, 700, 750]));
        assert_eq!(meta["width"], 200);
        assert_eq!(meta["height"], 400);
        assert_eq!(meta["image_base64"].as_str(), Some(out.image_base64.as_str()));

        let jpeg_bytes = BASE64.decode(&out.image_base64).unwrap();
        let decoded = image::load_from_memory(&jpeg_bytes).unwrap();
        assert_eq!(decoded.dimensions(), (200, 400));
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

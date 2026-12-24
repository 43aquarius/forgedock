use anyhow::{bail, Result};
use serde_json::{json, Value};

/// Two-tier desktop SensitiveScreenGuard (zero extra crate dependencies).
/// Mirrors Android's SensitiveScreenGuard.kt contract so fd-hub's ApprovedOnce
/// single-use approval loop works identically for local and remote desktop nodes.
pub const APPROVED_HASH_KEY: &str = "__fd_guard_approved_hash";
pub const RESUME_STEP_KEY: &str = "__fd_guard_resume_step";
pub const ERROR_PREFIX_BLOCKED: &str = "SENSITIVE_GUARD_BLOCKED:";
pub const ERROR_PREFIX_STALE: &str = "GUARD_APPROVAL_STALE:";

const PAGE_KEYWORDS: &[&str] = &[
    "输入支付密码",
    "确认支付",
    "立即付款",
    "免密支付",
    "实付款",
    "确认转账",
    "确认卸载",
    "生物验证",
    "指纹支付",
    "confirm payment",
    "pay now",
    "enter payment password",
    "authorize payment",
];

const TARGET_KEYWORDS: &[&str] = &[
    "立即购买",
    "去结算",
    "立即充值",
    "确认充值",
    "自动续费",
    "连续包月",
    "开通会员",
    "永久删除",
    "清空数据",
    "permanently delete",
    "confirm purchase",
    "place order",
];

const SAFE_ESCAPE_EXACT: &[&str] = &[
    "取消",
    "关闭",
    "返回",
    "暂不开通",
    "放弃",
    "以后再说",
    "cancel",
    "close",
    "back",
];

#[derive(Debug, Default, Clone)]
pub struct TargetContext {
    pub self_text: String,
    pub self_desc: String,
    pub row_text: String,
    pub is_password: bool,
    pub target_summary: String,
}

#[derive(Debug, Default, Clone)]
pub struct PageSensitivity {
    pub frame_hash: String,
    pub app_name: String,
    pub has_focused_password: bool,
    pub matched_page_rule: Option<String>,
}

fn normalize_escape_token(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join("")
        .to_lowercase()
}

/// Strict escape check: inspects ONLY target's own text or description, never row_text.
pub fn is_strict_escape(self_text: &str, self_desc: &str) -> bool {
    let t = normalize_escape_token(self_text);
    if !t.is_empty() && SAFE_ESCAPE_EXACT.iter().any(|&w| w == t) {
        return true;
    }
    let d = normalize_escape_token(self_desc);
    if !d.is_empty() && SAFE_ESCAPE_EXACT.iter().any(|&w| w == d) {
        return true;
    }
    false
}

fn first_keyword<'a>(haystack_lower: &str, keywords: &'a [&'a str]) -> Option<&'a str> {
    keywords
        .iter()
        .copied()
        .find(|&kw| haystack_lower.contains(kw))
}

fn node_is_password(obj: &serde_json::Map<String, Value>) -> bool {
    if obj
        .get("is_password")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(role) = obj.get("role").and_then(|v| v.as_str()) {
        if role.to_ascii_lowercase().contains("password") {
            return true;
        }
    }
    false
}

fn node_is_focused(obj: &serde_json::Map<String, Value>) -> bool {
    if obj
        .get("focused")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(states) = obj.get("states").and_then(|v| v.as_array()) {
        if states
            .iter()
            .filter_map(|v| v.as_str())
            .any(|s| s.eq_ignore_ascii_case("focused"))
        {
            return true;
        }
    }
    false
}

fn node_label(obj: &serde_json::Map<String, Value>) -> (String, String) {
    let text = obj
        .get("name")
        .or_else(|| obj.get("text"))
        .or_else(|| obj.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let desc = obj
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    (text, desc)
}

pub fn inspect_page_sensitivity(snap: &Value) -> PageSensitivity {
    let frame_hash = snap
        .get("frame_hash")
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_else(|| crate::compute_frame_hash(snap));

    let app_name = snap
        .get("app")
        .and_then(|v| v.as_str())
        .or_else(|| {
            snap.get("window")
                .and_then(|w| w.get("app"))
                .and_then(|v| v.as_str())
        })
        .unwrap_or("desktop")
        .to_string();

    let mut has_focused_password = false;
    let mut matched_page_rule: Option<String> = None;

    if let Some(title) = snap
        .get("window")
        .and_then(|w| w.get("title"))
        .and_then(|v| v.as_str())
    {
        let tl = title.to_lowercase();
        if let Some(kw) = first_keyword(&tl, PAGE_KEYWORDS) {
            matched_page_rule = Some(kw.to_string());
        }
    }

    fn walk(v: &Value, has_fp: &mut bool, matched: &mut Option<String>) {
        match v {
            Value::Array(arr) => {
                for item in arr {
                    walk(item, has_fp, matched);
                }
            }
            Value::Object(map) => {
                if node_is_password(map) && node_is_focused(map) {
                    *has_fp = true;
                }
                if matched.is_none() {
                    for key in ["name", "text", "title", "description", "value"] {
                        if let Some(s) = map.get(key).and_then(|x| x.as_str()) {
                            let sl = s.to_lowercase();
                            if let Some(kw) = first_keyword(&sl, PAGE_KEYWORDS) {
                                *matched = Some(kw.to_string());
                                break;
                            }
                        }
                    }
                }
                if let Some(children) = map.get("children") {
                    walk(children, has_fp, matched);
                }
            }
            _ => {}
        }
    }

    let target = snap.get("tree").unwrap_or(snap);
    walk(target, &mut has_focused_password, &mut matched_page_rule);

    PageSensitivity {
        frame_hash,
        app_name,
        has_focused_password,
        matched_page_rule,
    }
}

pub fn find_node_context_by_ref(snap: &Value, ref_id: &str) -> TargetContext {
    fn walk(v: &Value, ref_id: &str) -> Option<TargetContext> {
        match v {
            Value::Array(arr) => {
                for item in arr {
                    if let Some(found) = walk(item, ref_id) {
                        return Some(found);
                    }
                }
                None
            }
            Value::Object(map) => {
                let id = map
                    .get("ref_id")
                    .or_else(|| map.get("ref"))
                    .and_then(|x| x.as_str());
                if id == Some(ref_id) {
                    let (self_text, self_desc) = node_label(map);
                    let row_text = map
                        .get("row_text")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let is_password = node_is_password(map);
                    let summary = if !self_text.is_empty() {
                        self_text.clone()
                    } else if !self_desc.is_empty() {
                        self_desc.clone()
                    } else {
                        ref_id.to_string()
                    };
                    return Some(TargetContext {
                        self_text,
                        self_desc,
                        row_text,
                        is_password,
                        target_summary: summary,
                    });
                }
                if let Some(children) = map.get("children") {
                    return walk(children, ref_id);
                }
                None
            }
            _ => None,
        }
    }

    let target = snap.get("tree").unwrap_or(snap);
    walk(target, ref_id).unwrap_or_else(|| TargetContext {
        target_summary: ref_id.to_string(),
        ..Default::default()
    })
}

pub fn hit_test_node(snap: &Value, abs_x: f64, abs_y: f64) -> TargetContext {
    fn walk(v: &Value, x: f64, y: f64, best: &mut Option<(f64, TargetContext)>) {
        match v {
            Value::Array(arr) => {
                for item in arr {
                    walk(item, x, y, best);
                }
            }
            Value::Object(map) => {
                if let Some(b) = map.get("bounds").and_then(|v| v.as_object()) {
                    let bx = b.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let by = b.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let bw = b.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    let bh = b.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    if bw > 0.0 && bh > 0.0 && x >= bx && x <= bx + bw && y >= by && y <= by + bh {
                        let area = bw * bh;
                        let (self_text, self_desc) = node_label(map);
                        let row_text = map
                            .get("row_text")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let is_password = node_is_password(map);
                        if !self_text.is_empty() || !self_desc.is_empty() || is_password {
                            let replace = best.as_ref().map(|(a, _)| area <= *a).unwrap_or(true);
                            if replace {
                                let summary = if !self_text.is_empty() {
                                    self_text.clone()
                                } else {
                                    self_desc.clone()
                                };
                                *best = Some((
                                    area,
                                    TargetContext {
                                        self_text,
                                        self_desc,
                                        row_text,
                                        is_password,
                                        target_summary: summary,
                                    },
                                ));
                            }
                        }
                    }
                }
                if let Some(children) = map.get("children") {
                    walk(children, x, y, best);
                }
            }
            _ => {}
        }
    }

    let mut best: Option<(f64, TargetContext)> = None;
    let target = snap.get("tree").unwrap_or(snap);
    walk(target, abs_x, abs_y, &mut best);
    best.map(|(_, ctx)| ctx).unwrap_or_default()
}

pub fn check_or_err(
    snap: &Value,
    args: &Value,
    target: &TargetContext,
    failed_step_index: Option<usize>,
) -> Result<()> {
    if is_strict_escape(&target.self_text, &target.self_desc) {
        return Ok(());
    }

    let page = inspect_page_sensitivity(snap);
    let mut tier: Option<&str> = None;
    let mut matched_rule: Option<String> = None;

    if target.is_password {
        tier = Some("page");
        matched_rule = Some("password_field".to_string());
    } else if page.has_focused_password {
        tier = Some("page");
        matched_rule = Some("focused_password_field".to_string());
    } else if let Some(rule) = page.matched_page_rule {
        tier = Some("page");
        matched_rule = Some(format!("page:{rule}"));
    } else {
        let mut parts = Vec::new();
        if !target.self_text.is_empty() {
            parts.push(target.self_text.as_str());
        }
        if !target.self_desc.is_empty() {
            parts.push(target.self_desc.as_str());
        }
        if !target.row_text.is_empty() {
            parts.push(target.row_text.as_str());
        }
        let haystack = parts.join(" | ").to_lowercase();
        if let Some(kw) = first_keyword(&haystack, TARGET_KEYWORDS) {
            tier = Some("target");
            matched_rule = Some(format!("target:{kw}"));
        }
    }

    let (Some(tier), Some(matched_rule)) = (tier, matched_rule) else {
        return Ok(());
    };

    let approved_hash = args
        .get(APPROVED_HASH_KEY)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    if !approved_hash.is_empty() && approved_hash == page.frame_hash {
        return Ok(());
    }

    let raw_summary = if !target.target_summary.is_empty() {
        target.target_summary.as_str()
    } else if !target.self_text.is_empty() {
        target.self_text.as_str()
    } else {
        target.self_desc.as_str()
    };
    let summary: String = raw_summary.chars().take(120).collect();

    let is_stale = !approved_hash.is_empty();
    let mut payload = json!({
        "code": if is_stale { "guard_approval_stale" } else { "SENSITIVE_GUARD_BLOCKED" },
        "frame_hash": page.frame_hash,
        "package": page.app_name,
        "guard_tier": tier,
        "matched_rule": matched_rule,
        "target_summary": summary,
    });
    if let Some(idx) = failed_step_index {
        payload["failed_step_index"] = json!(idx);
    }
    if is_stale {
        payload["approved_hash"] = json!(approved_hash);
    }

    let prefix = if is_stale {
        ERROR_PREFIX_STALE
    } else {
        ERROR_PREFIX_BLOCKED
    };
    bail!("{prefix}{payload}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_whitelist_blocks_row_text_bypass() {
        assert!(is_strict_escape("取消", ""));
        assert!(is_strict_escape("  Cancel  ", ""));
        assert!(!is_strict_escape("立即支付", ""));
    }

    #[test]
    fn page_guard_blocks_payment_and_accepts_matching_hash() {
        let snap = json!({
            "app": "Chrome",
            "frame_hash": "abc123",
            "tree": {
                "role": "Window",
                "children": [
                    { "ref_id": "@s1:e1", "role": "Button", "name": "确认支付 ¥99" }
                ]
            }
        });
        let target = find_node_context_by_ref(&snap, "@s1:e1");
        let err = check_or_err(&snap, &json!({}), &target, None).unwrap_err();
        assert!(err.to_string().starts_with(ERROR_PREFIX_BLOCKED));

        let ok = check_or_err(&snap, &json!({ APPROVED_HASH_KEY: "abc123" }), &target, None);
        assert!(ok.is_ok());

        let stale = check_or_err(&snap, &json!({ APPROVED_HASH_KEY: "old999" }), &target, None)
            .unwrap_err();
        assert!(stale.to_string().starts_with(ERROR_PREFIX_STALE));
    }

    #[test]
    fn target_guard_uses_row_text_and_hit_test() {
        let snap = json!({
            "app": "App",
            "frame_hash": "fff111",
            "tree": {
                "role": "List",
                "children": [
                    {
                        "ref_id": "@s1:e2",
                        "role": "Button",
                        "name": "确定",
                        "row_text": "连续包月 开通会员 ¥19/月",
                        "bounds": { "x": 100.0, "y": 200.0, "width": 80.0, "height": 40.0 }
                    }
                ]
            }
        });
        let hit = hit_test_node(&snap, 120.0, 210.0);
        assert_eq!(hit.self_text, "确定");
        let err = check_or_err(&snap, &json!({}), &hit, Some(2)).unwrap_err();
        let msg = err.to_string();
        assert!(msg.starts_with(ERROR_PREFIX_BLOCKED));
        assert!(msg.contains("\"failed_step_index\":2"));
    }
}

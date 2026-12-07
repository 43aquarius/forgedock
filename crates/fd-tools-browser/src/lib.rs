use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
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

pub async fn list_tabs(debug_port: u16) -> Result<Vec<CdpTarget>> {
    let url = format!("http://127.0.0.1:{}/json/list", debug_port);
    let targets: Vec<CdpTarget> = reqwest::get(&url)
        .await
        .with_context(|| format!("Cannot connect to Chrome CDP on port {}", debug_port))?
        .json()
        .await?;
    Ok(targets.into_iter().filter(|t| t.target_type == "page").collect())
}

async fn cdp_call(ws_url: &str, method: &str, params: Value) -> Result<Value> {
    let (mut ws, _) = connect_async(ws_url).await?;
    let req = json!({ "id": 1, "method": method, "params": params });
    ws.send(Message::Text(req.to_string().into())).await?;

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
}

pub async fn browser_navigate_and_snapshot(debug_port: u16, target_url: &str) -> Result<Value> {
    let tabs = list_tabs(debug_port).await?;
    let ws_url = tabs
        .first()
        .and_then(|t| t.ws_url.as_deref())
        .context("No active browser tab found. Start Chrome with --remote-debugging-port=9222")?;

    cdp_call(ws_url, "Page.navigate", json!({ "url": target_url })).await?;
    tokio::time::sleep(std::time::Duration::from_millis(1200)).await;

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

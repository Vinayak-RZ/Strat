use futures_util::StreamExt;
use serde_json::json;
use strat_core::reasoning::PromptLayers;
use tokio_util::sync::CancellationToken;

pub fn model_id() -> String {
    std::env::var("STRAT_CLAUDE_MODEL").unwrap_or_else(|_| "claude-haiku-5-5".into())
}

pub async fn stream_card(
    api_key: &str,
    layers: &PromptLayers,
    research: bool,
    cancel: CancellationToken,
    mut on_answer: impl FnMut(&str),
) -> Result<String, String> {
    if research {
        let child = cancel.child_token();
        let kill = child.clone();
        let parent = cancel.clone();
        let watchdog = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(6)).await;
            if !parent.is_cancelled() {
                kill.cancel();
            }
        });
        let mut started = false;
        let result = stream_once(api_key, layers, true, child, |partial| {
            started = true;
            on_answer(partial);
        })
        .await;
        watchdog.abort();
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        if started {
            return result;
        }
        if let Ok(text) = &result {
            if !text.trim().is_empty() {
                return result;
            }
        }
    }
    stream_once(api_key, layers, false, cancel, on_answer).await
}

async fn stream_once(
    api_key: &str,
    layers: &PromptLayers,
    research: bool,
    cancel: CancellationToken,
    mut on_answer: impl FnMut(&str),
) -> Result<String, String> {
    let ttl = if layers.ttl == "1h" { "1h" } else { "5m" };
    let cache = |text: &str, enabled: bool| {
        if enabled {
            json!({
                "type": "text",
                "text": text,
                "cache_control": { "type": "ephemeral", "ttl": ttl }
            })
        } else {
            json!({ "type": "text", "text": text })
        }
    };
    let mut body = json!({
        "model": model_id(),
        "max_tokens": if research { 700 } else { 500 },
        "thinking": { "type": "disabled" },
        "stream": true,
        "system": [
            cache(&layers.layer_a, layers.cache_a),
            cache(&layers.layer_b, layers.cache_b)
        ],
        "messages": [{
            "role": "user",
            "content": format!("{}\n{}", layers.layer_c, layers.layer_d)
        }]
    });
    if research {
        body["tools"] = json!([{
            "type": "web_search_20250305",
            "name": "web_search",
            "max_uses": 1
        }]);
    }
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(format!("claude {status}: {text}"));
    }
    let mut stream = response.bytes_stream();
    let mut acc = String::new();
    let mut pending = String::new();
    let mut seen = String::new();
    while let Some(chunk) = stream.next().await {
        if cancel.is_cancelled() {
            return Err("cancelled".into());
        }
        let chunk = chunk.map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&chunk);
        if seen.len() < 240 {
            seen.push_str(&text);
        }
        pending.push_str(&text);
        drain_sse(&mut acc, &mut pending, &mut on_answer);
    }
    if !pending.trim().is_empty() {
        pending.push('\n');
        drain_sse(&mut acc, &mut pending, &mut on_answer);
    }
    if acc.is_empty() {
        let preview = seen.replace(['\n', '\r', '"'], " ");
        let preview = preview.chars().take(180).collect::<String>();
        Err(format!("empty claude stream: {preview}"))
    } else {
        Ok(acc)
    }
}

fn drain_sse(acc: &mut String, pending: &mut String, on_answer: &mut impl FnMut(&str)) {
    while let Some(nl) = pending.find('\n') {
        let line = pending[..nl].trim().to_string();
        pending.replace_range(..nl + 1, "");
        if let Some(data) = line.strip_prefix("data:") {
            acc.push_str(&delta_text(data.trim()));
            if let Some(answer) = partial_answer(acc) {
                on_answer(&answer);
            }
        }
    }
}

pub fn partial_answer(raw: &str) -> Option<String> {
    let key = "\"answer\"";
    let rest = raw.get(raw.find(key)? + key.len()..)?;
    let start = rest.find('"')? + 1;
    let body = rest.get(start..)?;
    let mut out = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push(' '),
                Some(next) => out.push(next),
                None => break,
            }
        } else if c == '"' {
            break;
        } else {
            out.push(c);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn delta_text(data: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(data) else {
        return String::new();
    };
    value
        .pointer("/delta/text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

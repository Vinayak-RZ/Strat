use serde_json::json;
use strat_core::decision::parse_verdict;

pub fn model_id() -> String {
    std::env::var("STRAT_DECISION_MODEL").unwrap_or_else(|_| "qwen/qwen3.8-27b".into())
}

/// One small call. `true` means the line is worth a card.
pub async fn allow(api_key: &str, line: &str) -> Result<bool, String> {
    let body = json!({
        "model": model_id(),
        "temperature": 0,
        "max_tokens": 16,
        "messages": [
            {
                "role": "system",
                "content": "You filter a live business conversation before a strategy model sees it. Reply with one word. skip means greeting, audio check, small talk, or a line with no point to answer. send means a real question, objection, claim, or work point. Reply send or skip."
            },
            {
                "role": "user",
                "content": line
            }
        ]
    });
    let client = reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(8))
        .user_agent("strat-decision/0.1")
        .build()
        .map_err(|err| err.to_string())?;
    let response = client
        .post("https://api.groq.com/openai/v1/chat/completions")
        .header("authorization", format!("Bearer {api_key}"))
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(format!("decision {status}: {text}"));
    }
    let value: serde_json::Value = response.json().await.map_err(|err| err.to_string())?;
    let content = value
        .pointer("/choices/0/message/content")
        .and_then(|item| item.as_str())
        .unwrap_or("");
    let content = if content.trim().is_empty() {
        value
            .pointer("/choices/0/message/reasoning")
            .and_then(|item| item.as_str())
            .unwrap_or("")
    } else {
        content
    };
    parse_verdict(content).ok_or_else(|| format!("decision said {content}"))
}

use serde_json::json;
use strat_core::decision::{allow_probability, parse_verdict, DEFAULT_THRESHOLD};

const WORTH_INSTRUCTIONS: &str = "True only if a glanceable strategy card would help the coached person answer or advance this live client or investor conversation right now. True for remote-party objections, buying questions, competitor comparisons, pricing pressure, risk concerns, and product-fit questions worth a short answer. False for audio checks, greetings, small talk, meeting logistics, unfinished filler, self-talk about tools or the assistant, the coached person narrating their own pitch, and anything that would only distract mid-conversation.";

const TRUE_CRITERIA: &str = "A short strategy card would raise the quality of the next reply in a live client or investor conversation.";
const FALSE_CRITERIA: &str = "The line is noise, logistics, audio/tech check, small talk, self-narration, or not worth interrupting attention.";

const RESEARCH_INSTRUCTIONS: &str = "True only if a live web lookup would make the reply more current: a named competitor, an industry statistic, a regulation, a market size, or recent news. False when the company pack alone can carry a bold reply.";

const RESEARCH_BAR: f64 = 0.6;

#[derive(Debug, Clone)]
pub struct DecisionOutcome {
    pub allow: bool,
    pub probability: f64,
    pub needs_research: bool,
    pub model: String,
    pub provider: String,
}

pub fn model_id() -> String {
    std::env::var("STRAT_DECISION_MODEL").unwrap_or_else(|_| {
        if openrouter_key().is_some() {
            "perplexity/pplx-decider-v1.3:free".into()
        } else {
            "kev-4b".into()
        }
    })
}

pub fn threshold() -> f64 {
    std::env::var("STRAT_DECISION_THRESHOLD")
        .ok()
        .and_then(|raw| raw.parse().ok())
        .filter(|value: &f64| value.is_finite() && (0.0..=1.0).contains(value))
        .unwrap_or(DEFAULT_THRESHOLD)
}

fn openrouter_key() -> Option<String> {
    session_or_env("openrouter", "OPENROUTER_API_KEY")
}

fn groq_key() -> Option<String> {
    session_or_env("groq", "GROQ_API_KEY")
}

fn session_or_env(account: &str, env_name: &str) -> Option<String> {
    crate::session::resolve_secret(account, env_name).ok()
}

fn state_for(line: &str) -> String {
    format!("Live high-stakes business conversation. Latest remote line: {line}")
}

/// Prefer a real Decisions API model. OpenRouter (Jev / free Decider) when keyed,
/// else public decider.cloud `kev-4b`. Groq chat is last-resort only.
pub async fn allow(line: &str) -> Result<DecisionOutcome, String> {
    let bar = threshold();
    if let Some(key) = openrouter_key() {
        match openrouter_decide(&key, line, bar).await {
            Ok(outcome) => return Ok(outcome),
            Err(err) => {
                if let Ok(fallback) = decider_cloud_decide(line, bar).await {
                    return Ok(fallback);
                }
                return Err(err);
            }
        }
    }
    if let Ok(outcome) = decider_cloud_decide(line, bar).await {
        return Ok(outcome);
    }
    if let Some(key) = groq_key() {
        return groq_chat_decide(&key, line).await;
    }
    Err("no decision provider available".into())
}

async fn openrouter_decide(api_key: &str, line: &str, bar: f64) -> Result<DecisionOutcome, String> {
    let model = model_id();
    let body = json!({
        "model": model,
        "state": state_for(line),
        "questions": {
            "worth_card": {
                "type": "noul",
                "instructions": WORTH_INSTRUCTIONS,
                "criteria": {
                    "true": TRUE_CRITERIA,
                    "false": FALSE_CRITERIA
                }
            },
            "needs_research": {
                "type": "noul",
                "instructions": RESEARCH_INSTRUCTIONS
            }
        }
    });
    let client = http_client()?;
    let response = client
        .post("https://openrouter.ai/api/alpha/decisions")
        .header("authorization", format!("Bearer {api_key}"))
        .header("content-type", "application/json")
        .header("http-referer", "https://strat.local")
        .header("x-title", "Strat")
        .json(&body)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(format!("openrouter decision {status}: {text}"));
    }
    let value: serde_json::Value = response.json().await.map_err(|err| err.to_string())?;
    if value
        .pointer("/answers/worth_card/type")
        .and_then(|item| item.as_str())
        == Some("refusal")
    {
        return Ok(DecisionOutcome {
            allow: false,
            probability: 0.0,
            needs_research: false,
            model,
            provider: "openrouter".into(),
        });
    }
    let probability = value
        .pointer("/answers/worth_card/noul")
        .and_then(|item| item.as_f64())
        .ok_or_else(|| format!("openrouter decision missing noul: {value}"))?;
    let research = value
        .pointer("/answers/needs_research/noul")
        .and_then(|item| item.as_f64())
        .unwrap_or(0.0);
    Ok(DecisionOutcome {
        allow: allow_probability(probability, bar),
        probability,
        needs_research: allow_probability(research, RESEARCH_BAR),
        model,
        provider: "openrouter".into(),
    })
}

async fn decider_cloud_decide(line: &str, bar: f64) -> Result<DecisionOutcome, String> {
    let model = std::env::var("STRAT_DECISION_MODEL").unwrap_or_else(|_| "kev-4b".into());
    let body = json!({
        "model": model,
        "input": state_for(line),
        "questions": [
            {
                "type": "predicate",
                "name": "worth_card",
                "instructions": WORTH_INSTRUCTIONS
            },
            {
                "type": "predicate",
                "name": "needs_research",
                "instructions": RESEARCH_INSTRUCTIONS
            }
        ]
    });
    let client = http_client()?;
    let response = client
        .post("https://api.decider.cloud/v1/decisions")
        .header("authorization", "Bearer x")
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(format!("decider.cloud {status}: {text}"));
    }
    let value: serde_json::Value = response.json().await.map_err(|err| err.to_string())?;
    let answers = value
        .get("answers")
        .and_then(|item| item.as_array())
        .cloned()
        .unwrap_or_default();
    let named = |name: &str| {
        answers.iter().find_map(|answer| {
            let matches = answer.get("name").and_then(|item| item.as_str()) == Some(name);
            if matches {
                answer.get("probability").and_then(|item| item.as_f64())
            } else {
                None
            }
        })
    };
    let probability = named("worth_card")
        .or_else(|| answers.first().and_then(|answer| answer.get("probability").and_then(|item| item.as_f64())))
        .ok_or_else(|| format!("decider.cloud missing probability: {value}"))?;
    let research = named("needs_research").unwrap_or(0.0);
    Ok(DecisionOutcome {
        allow: allow_probability(probability, bar),
        probability,
        needs_research: allow_probability(research, RESEARCH_BAR),
        model,
        provider: "decider.cloud".into(),
    })
}

async fn groq_chat_decide(api_key: &str, line: &str) -> Result<DecisionOutcome, String> {
    let model = std::env::var("STRAT_DECISION_FALLBACK_MODEL")
        .unwrap_or_else(|_| "qwen/qwen3.8-27b".into());
    let body = json!({
        "model": model,
        "temperature": 0,
        "max_tokens": 16,
        "messages": [
            {
                "role": "system",
                "content": "You are a strict gate for a live client pitch coach. Reply with one word only: send or skip. send only for high-value remote objections, buying questions, competitor or pricing pressure, or product-fit questions worth a strategy card. skip greetings, audio checks, logistics, small talk, unfinished filler, self-talk, and anything not worth interrupting attention."
            },
            {
                "role": "user",
                "content": line
            }
        ]
    });
    let client = http_client()?;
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
        return Err(format!("groq decision {status}: {text}"));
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
    let allow = parse_verdict(content).ok_or_else(|| format!("decision said {content}"))?;
    Ok(DecisionOutcome {
        allow,
        probability: if allow { 1.0 } else { 0.0 },
        needs_research: false,
        model,
        provider: "groq-chat".into(),
    })
}

fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(4))
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("strat-decision/0.2")
        .build()
        .map_err(|err| err.to_string())
}

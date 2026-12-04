use serde::Deserialize;

#[derive(Debug, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
    pub is_final: bool,
}

#[derive(Debug)]
pub enum AsrError {
    Empty,
    Provider(String),
}

/// Local and cloud engines implement this. The Windows shell owns the actual models and sockets.
pub trait AsrEngine {
    fn finalize(&mut self, pcm: &[f32]) -> Result<Transcript, AsrError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SttMode {
    MoonshineCpu,
    /// Opt-in. Never the default session.
    ParakeetDirectMl,
    DeepgramManual,
    /// Engaged only when local real-time factor stays above the budget.
    DeepgramAuto,
}

pub fn should_fallback_to_cloud(rtf: f32) -> bool {
    rtf > 0.8
}

#[derive(Debug, Deserialize)]
struct DeepgramMessage {
    #[serde(rename = "type")]
    kind: Option<String>,
    is_final: Option<bool>,
    channel: Option<DeepgramChannel>,
}

#[derive(Debug, Deserialize)]
struct DeepgramChannel {
    alternatives: Vec<DeepgramAlt>,
}

#[derive(Debug, Deserialize)]
struct DeepgramAlt {
    transcript: String,
}

pub fn parse_deepgram_message(payload: &str) -> Result<Option<Transcript>, AsrError> {
    let msg: DeepgramMessage = serde_json::from_str(payload)
        .map_err(|err| AsrError::Provider(err.to_string()))?;
    if msg.kind.as_deref() == Some("UtteranceEnd") {
        return Ok(None);
    }
    let text = msg
        .channel
        .and_then(|c| c.alternatives.into_iter().next())
        .map(|a| a.transcript)
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(Transcript {
        text,
        is_final: msg.is_final.unwrap_or(false),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_final_and_ignores_empty() {
        let raw = r#"{"type":"Results","is_final":true,"channel":{"alternatives":[{"transcript":"we need on-prem"}]}}"#;
        let parsed = parse_deepgram_message(raw).unwrap().unwrap();
        assert!(parsed.is_final);
        assert_eq!(parsed.text, "we need on-prem");
        assert!(parse_deepgram_message(r#"{"type":"Results","channel":{"alternatives":[{"transcript":"  "}]}}"#)
            .unwrap()
            .is_none());
    }

    #[test]
    fn cloud_fallback_trips_above_the_rtf_budget() {
        assert!(!should_fallback_to_cloud(0.4));
        assert!(should_fallback_to_cloud(0.81));
    }
}

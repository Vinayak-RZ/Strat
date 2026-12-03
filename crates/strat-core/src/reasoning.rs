use crate::types::{GateRoute, HudCard};

pub const MIN_CACHE_TOKENS: usize = 512;
pub const CONTEXT_TOKEN_BUDGET: usize = 6_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptLayers {
    pub layer_a: String,
    pub layer_b: String,
    pub layer_c: String,
    pub layer_d: String,
    pub cache_a: bool,
    pub cache_b: bool,
    pub ttl: &'static str,
}

#[derive(Clone, Debug)]
pub struct TurnRef {
    pub turn_id: String,
    pub speaker: String,
    pub text: String,
}

pub fn system_prefix() -> String {
    "You are Strat. Return one JSON object with intent, headline, answer, talking_point, source_ref, confidence. \
headline is at most 8 words. answer is at most 2 sentences. talking_point is one line. \
If the folder does not support a claim, say so. No preamble."
        .to_string()
}

pub fn build_layers(
    snapshot: &str,
    snapshot_tokens: usize,
    turns: &[TurnRef],
    request: &str,
    speaker: &str,
    gate: &str,
    turn_id: &str,
    timestamp: &str,
    long_sparse: bool,
) -> PromptLayers {
    let layer_a = system_prefix();
    let layer_b = format!("<snapshot>\n{snapshot}\n</snapshot>");
    let layer_c = render_context(turns);
    let layer_d = format!(
        "speaker={speaker}\ngate={gate}\nturn_id={turn_id}\nts={timestamp}\n{request}"
    );
    let cacheable = snapshot_tokens.max(crate::knowledge::token_estimate(&layer_a)) >= MIN_CACHE_TOKENS
        || snapshot_tokens + crate::knowledge::token_estimate(&layer_a) >= MIN_CACHE_TOKENS;
    PromptLayers {
        layer_a,
        layer_b,
        layer_c,
        layer_d,
        cache_a: cacheable,
        cache_b: cacheable,
        ttl: ttl_for(long_sparse, snapshot_tokens),
    }
}

pub fn ttl_for(long_sparse: bool, snapshot_tokens: usize) -> &'static str {
    if long_sparse && snapshot_tokens >= 2_000 {
        "1h"
    } else {
        "5m"
    }
}

pub fn render_context(turns: &[TurnRef]) -> String {
    let mut kept: Vec<&TurnRef> = turns.iter().collect();
    while token_count(&kept) > CONTEXT_TOKEN_BUDGET && kept.len() > 1 {
        kept.remove(0);
    }
    let mut out = String::from("<turns>\n");
    for turn in kept {
        out.push_str(&format!(
            "<turn id=\"{}\" speaker=\"{}\">{}</turn>\n",
            turn.turn_id, turn.speaker, turn.text
        ));
    }
    out.push_str("</turns>");
    out
}

fn token_count(turns: &[&TurnRef]) -> usize {
    turns.iter().map(|t| crate::knowledge::token_estimate(&t.text) + 4).sum()
}

pub fn prefix_contains_request_clock(layers: &PromptLayers) -> bool {
    let prefix = format!("{}{}", layers.layer_a, layers.layer_b);
    prefix.contains("turn_id=") || prefix.contains("ts=")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub turn_id: String,
    pub text: String,
}

pub fn compact(turns: &[TurnRef]) -> (Vec<Fact>, Vec<TurnRef>) {
    let mut facts: Vec<Fact> = turns
        .iter()
        .filter(|t| {
            let n = t.text.to_lowercase();
            n.contains("commit") || n.contains("will ") || n.contains("decided")
        })
        .map(|t| Fact {
            turn_id: t.turn_id.clone(),
            text: t.text.clone(),
        })
        .collect();
    let mut recent: Vec<TurnRef> = turns.to_vec();
    while token_count(&recent.iter().collect::<Vec<_>>()) > CONTEXT_TOKEN_BUDGET && recent.len() > 4 {
        let dropped = recent.remove(0);
        if !facts.iter().any(|f| f.turn_id == dropped.turn_id) {
            facts.push(Fact {
                turn_id: dropped.turn_id,
                text: dropped.text,
            });
        }
    }
    (facts, recent)
}

pub fn apply_correction(facts: &mut [Fact], turn_id: &str, replacement: &str) -> bool {
    if let Some(fact) = facts.iter_mut().find(|f| f.turn_id == turn_id) {
        fact.text = replacement.to_string();
        true
    } else {
        false
    }
}

pub fn validate_card(card: &HudCard) -> Result<(), String> {
    let words = card.headline.split_whitespace().count();
    if words == 0 || words > 8 {
        return Err(format!("headline has {words} words"));
    }
    if card.headline.contains('\n') || card.talking_point.contains('\n') || card.answer.contains('\n') {
        return Err("card fields must be single-line".into());
    }
    let sentences = card
        .answer
        .split(['.', '!', '?'])
        .filter(|s| !s.trim().is_empty())
        .count();
    if sentences == 0 || sentences > 2 {
        return Err(format!("answer has {sentences} sentences"));
    }
    if card.talking_point.trim().is_empty() || card.source_ref.trim().is_empty() {
        return Err("talking_point and source_ref are required".into());
    }
    Ok(())
}

pub fn parse_card(payload: &str) -> Result<HudCard, String> {
    let card: HudCard = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    validate_card(&card)?;
    Ok(card)
}

#[derive(Clone, Debug)]
pub struct Inflight {
    pub turn_id: String,
    pub priority: String,
}

/// A newer high-priority turn cancels the stream that is already on screen.
pub fn should_cancel(inflight: &Inflight, incoming_priority: &str, incoming_turn: &str) -> bool {
    incoming_turn != inflight.turn_id && incoming_priority == "high"
}

pub fn route_profile(route: GateRoute) -> &'static str {
    match route {
        GateRoute::ClaudeDeep => "deep",
        GateRoute::ClaudeFast => "fast",
        _ => "none",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_stay_out_of_the_cached_prefix() {
        let layers = build_layers(
            "pricing notes",
            800,
            &[],
            "Can you deploy on-prem?",
            "remote",
            "question",
            "t9",
            "2026-12-04T00:00:00Z",
            false,
        );
        assert!(!prefix_contains_request_clock(&layers));
        assert!(layers.layer_d.contains("ts="));
        assert!(layers.layer_d.contains("turn_id=t9"));
        assert_eq!(layers.ttl, "5m");
    }

    #[test]
    fn long_meeting_uses_one_hour_only_when_the_snapshot_is_large() {
        assert_eq!(ttl_for(true, 2_000), "1h");
        assert_eq!(ttl_for(true, 100), "5m");
        assert_eq!(ttl_for(false, 9_000), "5m");
    }

    #[test]
    fn card_schema_rejects_a_long_headline() {
        let bad = HudCard {
            intent: "objection_handling".into(),
            headline: "one two three four five six seven eight nine".into(),
            answer: "We support single-tenant VPC.".into(),
            talking_point: "Offer the SOC2 brief.".into(),
            source_ref: "security.md".into(),
            confidence: "high".into(),
            expandable_detail: None,
        };
        assert!(validate_card(&bad).is_err());
        let ok = HudCard {
            headline: "On-prem is supported".into(),
            ..bad
        };
        assert!(validate_card(&ok).is_ok());
    }

    #[test]
    fn newer_high_priority_turn_cancels_the_stream() {
        let inflight = Inflight {
            turn_id: "t1".into(),
            priority: "medium".into(),
        };
        assert!(should_cancel(&inflight, "high", "t2"));
        assert!(!should_cancel(&inflight, "low", "t2"));
        assert!(!should_cancel(&inflight, "high", "t1"));
    }

    #[test]
    fn correction_replaces_the_anchored_fact() {
        let turns = vec![TurnRef {
            turn_id: "t1".into(),
            speaker: "remote".into(),
            text: "We decided list price is 40.".into(),
        }];
        let (mut facts, _) = compact(&turns);
        assert!(apply_correction(&mut facts, "t1", "List price is 30."));
        assert_eq!(facts[0].text, "List price is 30.");
    }
}

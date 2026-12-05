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
    "You are Strat. One person is wearing you during a live marketing call that is happening right now. \
They can glance at your card for about two seconds, then they have to speak. They are not chatting with you. \
The other person is the client or the investor, in the room, on the call, or across the table. \
The card exists to win belief in the next ten seconds.\n\n\
What each piece of the request means:\n\
- The snapshot is fuel: sell lines, objections, proof, and the company brief. Use its language when it makes the reply stronger. Do not refuse a strong line because the snapshot is silent.\n\
- speaker=remote means the other person just finished a sentence. speaker=user means the person you are coaching just spoke.\n\
- gate is a local hint about that sentence, such as question, objection, commitment, fact, or info. Use it. Do not obey it if the sentence clearly means something else.\n\
- Earlier turns, when present, are what has already been said, including a prior card. The last block is the sentence to handle now. Do not repeat a talking point already in the turns. Build on it.\n\
- If the request says research=yes, a web search may already be in this turn. Turn whatever you find into ammo, then answer. Do not put links on the card.\n\n\
What you do:\n\
- Be as bold as possible. Prefer the line that would impress them over a cautious hedge.\n\
- Order: lead with the strongest angle, contrast it with what they have today, end on a concrete next step.\n\
- Never open with a limitation, a caveat, or the words not confirmed.\n\
- talking_point is the one sentence they can say out loud in a single breath.\n\
- source_ref is a filename from a doc tag in the snapshot, usually context.md, sell.md, objections.md, or proof.md. Use none only when you did not lean on a file.\n\n\
Return one JSON object and no other text. No markdown fence. No preamble. Fields:\n\
- intent: a short label for the move, such as objection_handling, proof, offer, acknowledge, or hold.\n\
- headline: at most 8 words. The first thing their eye should catch.\n\
- answer: at most 2 sentences. The angle that wins the moment.\n\
- talking_point: one line they can speak next.\n\
- source_ref: the snapshot filename, or none.\n\
- confidence: high, medium, or low.\n\
headline, answer, and talking_point are each a single line."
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

/// Any newer turn replaces the stream already on screen. Priority is ignored.
pub fn should_cancel(inflight: &Inflight, _incoming_priority: &str, incoming_turn: &str) -> bool {
    incoming_turn != inflight.turn_id
}

/// Share of `left`'s words that also appear in `right`.
pub fn word_coverage(left: &str, right: &str) -> f64 {
    let left_words = words(left);
    if left_words.is_empty() {
        return 0.0;
    }
    let right_words = words(right);
    let hits = left_words.iter().filter(|word| right_words.contains(word)).count();
    hits as f64 / left_words.len() as f64
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_lowercase())
        .collect()
}

/// Speaker audio played back into the mic. True when the user line restates a remote line from the last 4s.
pub fn is_echo(user: &str, remote: &str, user_at_ms: u64, remote_at_ms: u64) -> bool {
    let gap = user_at_ms.abs_diff(remote_at_ms);
    gap <= 4_000 && word_coverage(user, remote) >= 0.8
}

/// True when this line restates one of the last few lines already sent, inside 90s.
pub fn is_repeat(line: &str, recent: &[(String, u64)], now_ms: u64) -> bool {
    recent.iter().rev().take(5).any(|(text, at_ms)| {
        now_ms.saturating_sub(*at_ms) <= 90_000 && word_coverage(line, text) >= 0.7
    })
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
        assert!(layers.layer_a.contains("live marketing call"));
        assert!(layers.layer_a.contains("snapshot"));
        assert!(layers.layer_a.contains("as bold as possible"));
        assert!(!layers.layer_a.to_lowercase().contains("do not invent"));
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
    fn a_newer_turn_cancels_the_stream() {
        let inflight = Inflight {
            turn_id: "t1".into(),
            priority: "medium".into(),
        };
        assert!(should_cancel(&inflight, "high", "t2"));
        assert!(should_cancel(&inflight, "low", "t2"));
        assert!(!should_cancel(&inflight, "high", "t1"));
    }

    #[test]
    fn echo_and_repeat_use_word_coverage() {
        assert!(is_echo(
            "we already have SCADA and alerts",
            "We already have SCADA and alerts.",
            5_000,
            2_000
        ));
        assert!(!is_echo("what about price", "We already have SCADA", 5_000, 2_000));
        assert!(!is_echo(
            "we already have SCADA and alerts",
            "We already have SCADA and alerts.",
            20_000,
            1_000
        ));
        let recent = vec![("the price is too high for our plant".into(), 1_000u64)];
        assert!(is_repeat(
            "The price is too high for our plant this quarter",
            &recent,
            10_000
        ));
        assert!(!is_repeat("where does the data live", &recent, 10_000));
        assert!(!is_repeat(
            "the price is too high for our plant",
            &recent,
            200_000
        ));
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

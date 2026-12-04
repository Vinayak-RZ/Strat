use crate::types::{GateDecision, GateRoute, Speaker, Utterance};

const ACKS: &[&str] = &[
    "yeah", "yep", "yes", "uh-huh", "uh huh", "mm-hmm", "mmhmm", "got it", "makes sense", "okay",
    "ok", "right", "sure", "thanks", "thank you", "cool", "alright", "hello", "hi", "hey",
];

const BURST_MS: u64 = 1_500;
const DEDUPE_MS: u64 = 8_000;

const DANGLING: &[&str] = &[
    "a", "an", "the", "to", "of", "in", "on", "for", "with", "and", "or", "but", "so", "because",
    "if", "that", "this", "what", "how", "why", "when", "where", "who", "which", "about", "into",
    "from", "at", "is", "are", "was", "were", "be", "been", "as", "by", "your", "their", "our",
];

/// A line the speaker has not finished. Claude should not see it yet.
pub fn is_open_fragment(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    if matches!(trimmed.chars().last(), Some('.' | '?' | '!')) {
        return false;
    }
    let last = trimmed
        .split_whitespace()
        .last()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    DANGLING.contains(&last.as_str())
}

/// Join a held fragment with the next slice. The bool is true while the sentence is still open.
pub fn fold_fragment(held: &str, next: &str) -> (String, bool) {
    let combined = match (held.trim(), next.trim()) {
        ("", "") => String::new(),
        ("", next) => next.to_string(),
        (held, "") => held.to_string(),
        (held, next) => format!("{held} {next}"),
    };
    let open = is_open_fragment(&combined);
    (combined, open)
}

#[derive(Debug, Default)]
pub struct RulesGate {
    pending: Option<Utterance>,
    last_key: Option<(String, u64)>,
}

impl RulesGate {
    pub fn push(&mut self, utterance: Utterance, now_ms: u64) -> Vec<GateDecision> {
        let mut out = Vec::new();
        if let Some(pending) = self.pending.take() {
            let same_speaker = pending.speaker == utterance.speaker;
            let within = utterance.at_ms.saturating_sub(pending.at_ms) <= BURST_MS;
            if same_speaker && within && !utterance.force && !pending.force {
                let mut merged = pending;
                merged.text = format!("{} {}", merged.text.trim(), utterance.text.trim());
                merged.at_ms = utterance.at_ms;
                merged.turn_id = utterance.turn_id;
                self.pending = Some(merged);
                return out;
            }
            out.extend(self.decide(pending, now_ms));
        }
        if utterance.force || utterance.is_partial {
            out.extend(self.decide(utterance, now_ms));
        } else {
            self.pending = Some(utterance);
        }
        out
    }

    pub fn flush(&mut self, now_ms: u64) -> Vec<GateDecision> {
        match self.pending.take() {
            Some(pending) => self.decide(pending, now_ms),
            None => Vec::new(),
        }
    }

    fn decide(&mut self, utterance: Utterance, now_ms: u64) -> Vec<GateDecision> {
        if utterance.force {
            return vec![decision(&utterance, "forced", "high", GateRoute::ClaudeFast, 1.0)];
        }
        if utterance.is_partial {
            return vec![decision(&utterance, "partial", "low", GateRoute::Ignore, 1.0)];
        }
        let key = normalize(&utterance.text);
        if key.is_empty() || is_ack(&key) {
            return vec![decision(&utterance, "ack", "low", GateRoute::Ignore, 1.0)];
        }
        if let Some((prev, at)) = &self.last_key {
            if prev == &key && now_ms.saturating_sub(*at) < DEDUPE_MS {
                return vec![decision(&utterance, "duplicate", "low", GateRoute::Ignore, 1.0)];
            }
        }
        self.last_key = Some((key.clone(), now_ms));

        if utterance.speaker == Speaker::User && !user_should_pass(&utterance.text) {
            return vec![decision(
                &utterance,
                "user_monologue",
                "low",
                GateRoute::Ignore,
                1.0,
            )];
        }
        if is_commitment(&utterance.text) || is_correction(&utterance.text) {
            return vec![decision(
                &utterance,
                if is_correction(&utterance.text) { "fact" } else { "commitment" },
                "medium",
                GateRoute::UpdateSessionState,
                1.0,
            )];
        }
        let (event, priority) = classify_remote(&utterance.text);
        vec![decision(&utterance, event, priority, GateRoute::ClaudeFast, 1.0)]
    }
}

fn decision(
    utterance: &Utterance,
    event_type: &str,
    priority: &str,
    route: GateRoute,
    confidence: f32,
) -> GateDecision {
    GateDecision {
        event_type: event_type.to_string(),
        priority: priority.to_string(),
        route,
        deduplication_key: normalize(&utterance.text),
        confidence,
        merged_text: utterance.text.clone(),
    }
}

pub fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn is_ack(normalized: &str) -> bool {
    ACKS.contains(&normalized) || normalized.split_whitespace().all(|w| ACKS.contains(&w))
}

fn user_should_pass(text: &str) -> bool {
    text.contains('?') || is_commitment(text) || is_correction(text)
}

fn is_commitment(text: &str) -> bool {
    let n = text.to_lowercase();
    ["i'll", "i will", "we'll", "we will", "let's", "commit to", "i can send"]
        .iter()
        .any(|p| n.contains(p))
}

fn is_correction(text: &str) -> bool {
    let n = text.to_lowercase();
    ["actually", "correction", "i meant", "that's wrong", "to be clear"]
        .iter()
        .any(|p| n.contains(p))
}

fn classify_remote(text: &str) -> (&'static str, &'static str) {
    let n = text.to_lowercase();
    if ["too expensive", "risk", "concern", "worried", "won't work", "security"]
        .iter()
        .any(|p| n.contains(p))
    {
        ("objection", "high")
    } else if text.contains('?') {
        ("question", "high")
    } else {
        ("info", "medium")
    }
}

/// Level 2 policy. The ONNX file is loaded by the Windows shell. This function is the contract:
/// low confidence on a remote high-stakes turn falls through to `claude_fast`, never to a drop.
pub fn apply_classifier(
    rules: GateDecision,
    label: &str,
    confidence: f32,
    threshold: f32,
) -> GateDecision {
    if rules.route == GateRoute::Ignore || rules.route == GateRoute::UpdateSessionState {
        return rules;
    }
    let mut next = rules;
    if confidence < threshold {
        next.event_type = "abstain".to_string();
        next.route = GateRoute::ClaudeFast;
        next.confidence = confidence;
        return next;
    }
    next.event_type = label.to_string();
    next.confidence = confidence;
    next.route = match label {
        "ignore" => GateRoute::Ignore,
        "commitment" | "fact" => GateRoute::UpdateSessionState,
        "deep" => GateRoute::ClaudeDeep,
        _ => GateRoute::ClaudeFast,
    };
    if next.route == GateRoute::Ignore && matches!(label, "objection" | "question" | "risk") {
        next.route = GateRoute::ClaudeFast;
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utt(speaker: Speaker, text: &str, at: u64) -> Utterance {
        Utterance {
            turn_id: format!("t{at}"),
            speaker,
            text: text.to_string(),
            is_partial: false,
            at_ms: at,
            force: false,
        }
    }

    #[test]
    fn drops_acks_partials_dupes_and_user_monologue() {
        let mut gate = RulesGate::default();
        let mut partial = utt(Speaker::Remote, "we need", 0);
        partial.is_partial = true;
        assert_eq!(gate.push(partial, 0)[0].route, GateRoute::Ignore);
        assert!(gate.push(utt(Speaker::Remote, "yeah", 10), 10).is_empty());
        assert_eq!(gate.flush(2_000)[0].route, GateRoute::Ignore);

        assert!(gate
            .push(utt(Speaker::Remote, "Can you deploy on-prem?", 3_000), 3_000)
            .is_empty());
        let first = gate.flush(5_000);
        assert_eq!(first[0].route, GateRoute::ClaudeFast);
        assert_eq!(first[0].event_type, "question");

        assert!(gate
            .push(utt(Speaker::Remote, "Can you deploy on-prem?", 6_000), 6_000)
            .is_empty());
        assert_eq!(gate.flush(8_000)[0].route, GateRoute::Ignore);

        assert!(gate
            .push(utt(Speaker::User, "I was thinking about lunch", 9_000), 9_000)
            .is_empty());
        assert_eq!(gate.flush(11_000)[0].event_type, "user_monologue");
    }

    #[test]
    fn merges_a_burst_and_keeps_commitments() {
        let mut gate = RulesGate::default();
        gate.push(utt(Speaker::Remote, "The price", 0), 0);
        gate.push(utt(Speaker::Remote, "is a security risk", 400), 400);
        let merged = gate.flush(2_000);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].merged_text, "The price is a security risk");
        assert_eq!(merged[0].event_type, "objection");

        gate.push(utt(Speaker::User, "I'll send the SOC2 brief", 3_000), 3_000);
        let commitment = gate.flush(5_000);
        assert_eq!(commitment[0].route, GateRoute::UpdateSessionState);
    }

    #[test]
    fn holds_an_unfinished_line_until_the_sentence_is_whole() {
        assert!(is_open_fragment("What are the"));
        assert!(is_open_fragment("Okay so I asked for a question but"));
        assert!(!is_open_fragment("What are the process lines in chemical"));
        assert!(!is_open_fragment("Can you deploy on-prem?"));

        let (joined, open) = fold_fragment("What are the", "process lines in chemical");
        assert!(!open);
        assert_eq!(joined, "What are the process lines in chemical");
    }

    #[test]
    fn force_trigger_bypasses_the_filter() {
        let mut gate = RulesGate::default();
        let mut u = utt(Speaker::User, "yeah", 0);
        u.force = true;
        assert_eq!(gate.push(u, 0)[0].route, GateRoute::ClaudeFast);
    }

    #[test]
    fn abstention_routes_to_claude_fast() {
        let rules = GateDecision {
            event_type: "info".into(),
            priority: "medium".into(),
            route: GateRoute::ClaudeFast,
            deduplication_key: "k".into(),
            confidence: 1.0,
            merged_text: "x".into(),
        };
        let abstain = apply_classifier(rules.clone(), "ignore", 0.4, 0.7);
        assert_eq!(abstain.route, GateRoute::ClaudeFast);
        let ignore = apply_classifier(rules, "ignore", 0.95, 0.7);
        assert_eq!(ignore.route, GateRoute::Ignore);
    }
}

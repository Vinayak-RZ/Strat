/// Whether a finished line should reach the card model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    /// Audio check, greeting, or empty. Do not call the decision or card API.
    Skip,
    /// Force path or a decision that already approved. Reach Claude.
    Send,
    /// Every real line goes here. A Decisions API model must approve.
    Ask,
}

const CHECKS: &[&str] = &[
    "audible",
    "hear me",
    "can you hear",
    "could you hear",
    "do you hear",
    "you hear me",
    "mic check",
    "check the mic",
    "microphone",
    "sound check",
    "coming through",
    "can you see me",
    "see my screen",
    "is this on",
    "is this working",
    "are we live",
    "am i live",
    "am i on",
    "testing testing",
    "test test",
];

const SMALL_TALK: &[&str] = &[
    "are you there",
    "you there",
    "still there",
    "one sec",
    "one second",
    "hold on",
    "give me a second",
    "how are you",
    "how's it going",
    "hows it going",
    "what's up",
    "whats up",
    "nice to meet",
];

/// Local pre-filter only. Real substance always becomes `Ask` so a Decisions
/// model can refuse low-value chatter during a live pitch.
pub fn bucket(text: &str) -> Bucket {
    let normalized = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    if normalized.is_empty() {
        return Bucket::Skip;
    }
    if is_social(&normalized) {
        return Bucket::Skip;
    }
    Bucket::Ask
}

fn is_social(text: &str) -> bool {
    if CHECKS.iter().any(|phrase| text.contains(phrase)) {
        return true;
    }
    let words = text.split_whitespace().count();
    if words <= 6 && SMALL_TALK.iter().any(|phrase| text.contains(phrase)) {
        return true;
    }
    words <= 3
        && [
            "hello",
            "hi",
            "hey",
            "thanks",
            "thank you",
            "good morning",
            "good afternoon",
            "good evening",
        ]
        .iter()
        .any(|phrase| text == *phrase || text.starts_with(&format!("{phrase} ")))
}

/// Default: only high-value client/investor moments should pass.
pub const DEFAULT_THRESHOLD: f64 = 0.40;

/// True when a Decisions probability clears the bar.
pub fn allow_probability(probability: f64, threshold: f64) -> bool {
    probability.is_finite() && probability >= threshold
}

/// Read a chat-model fallback reply. `true` means send the line to the card model.
pub fn parse_verdict(raw: &str) -> Option<bool> {
    let word = raw
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|part| !part.is_empty())
        .last()?;
    match word.to_lowercase().as_str() {
        "send" => Some(true),
        "skip" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_checks_do_not_reach_the_card_model() {
        assert_eq!(bucket("am I audible"), Bucket::Skip);
        assert_eq!(bucket("Am I audible?"), Bucket::Skip);
        assert_eq!(bucket("can you hear me"), Bucket::Skip);
        assert_eq!(bucket("hello"), Bucket::Skip);
        assert_eq!(bucket("testing the microphone"), Bucket::Skip);
    }

    #[test]
    fn real_substance_always_asks_first() {
        assert_eq!(
            bucket("What are the process lines in chemical"),
            Bucket::Ask
        );
        assert_eq!(bucket("The price is a security risk"), Bucket::Ask);
        assert_eq!(
            bucket("We already have SCADA and alerts, what can you do"),
            Bucket::Ask
        );
        assert_eq!(
            bucket("how are you handling scrap on the main line today"),
            Bucket::Ask
        );
    }

    #[test]
    fn a_short_unclear_line_is_left_for_the_decision_model() {
        assert_eq!(bucket("I think so"), Bucket::Ask);
    }

    #[test]
    fn threshold_is_strict() {
        assert!(!allow_probability(0.39, DEFAULT_THRESHOLD));
        assert!(allow_probability(0.40, DEFAULT_THRESHOLD));
        assert!(allow_probability(0.57, DEFAULT_THRESHOLD));
    }

    #[test]
    fn verdict_words_parse() {
        assert_eq!(parse_verdict("skip"), Some(false));
        assert_eq!(parse_verdict("Send."), Some(true));
        assert_eq!(parse_verdict("maybe"), None);
    }
}

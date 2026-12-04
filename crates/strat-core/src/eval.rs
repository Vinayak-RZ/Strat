//! Score the rules gate on labelled turns. High-value means a remote objection, risk, or question.
//! User monologue is policy, not a miss: those rows use `split = "user_policy"`.

use crate::gate::RulesGate;
use crate::telemetry::call_reduction;
use crate::types::{GateRoute, Speaker, Utterance};

#[derive(Clone, Debug, serde::Deserialize)]
pub struct LabelledTurn {
    pub id: String,
    pub speaker: String,
    pub text: String,
    pub label: String,
    #[serde(default = "main_split")]
    pub split: String,
}

fn main_split() -> String {
    "main".into()
}

#[derive(Clone, Debug, PartialEq)]
pub struct GateScore {
    pub turns: usize,
    pub claude_calls: usize,
    pub baseline_calls: usize,
    pub high_value: usize,
    pub high_value_false_negatives: usize,
}

impl GateScore {
    pub fn reduction(&self) -> f64 {
        call_reduction(self.baseline_calls as u32, self.claude_calls as u32)
    }

    pub fn false_negative_rate(&self) -> f64 {
        if self.high_value == 0 {
            0.0
        } else {
            self.high_value_false_negatives as f64 / self.high_value as f64
        }
    }
}

pub fn is_high_value(label: &str) -> bool {
    matches!(label, "question" | "objection" | "risk")
}

pub fn score_turns(turns: &[LabelledTurn]) -> GateScore {
    let mut gate = RulesGate::default();
    let mut claude_calls = 0;
    let mut high_value = 0;
    let mut high_value_false_negatives = 0;
    let mut at = 10_000u64;
    for turn in turns {
        let speaker = if turn.speaker == "user" {
            Speaker::User
        } else {
            Speaker::Remote
        };
        let utterance = Utterance {
            turn_id: turn.id.clone(),
            speaker,
            text: turn.text.clone(),
            is_partial: false,
            at_ms: at,
            force: false,
        };
        gate.push(utterance, at);
        let decisions = gate.flush(at + 2_000);
        at += 10_000;
        let Some(decision) = decisions.first() else {
            continue;
        };
        let called = matches!(decision.route, GateRoute::ClaudeFast | GateRoute::ClaudeDeep);
        if called {
            claude_calls += 1;
        }
        if is_high_value(&turn.label) {
            high_value += 1;
            if !called {
                high_value_false_negatives += 1;
            }
        }
    }
    GateScore {
        turns: turns.len(),
        claude_calls,
        baseline_calls: turns.len(),
        high_value,
        high_value_false_negatives,
    }
}

/// Work that overlaps the utterance can finish before the silence timer.
/// The remainder is the post-endpoint wait the HUD actually feels.
pub fn post_endpoint_ms(work_ms: u64, speech_ms: u64, trailing_silence_ms: u64) -> u64 {
    work_ms.saturating_sub(speech_ms.saturating_add(trailing_silence_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipelined_decode_can_finish_before_the_endpoint() {
        assert_eq!(post_endpoint_ms(2_800, 5_160, 500), 0);
        assert_eq!(post_endpoint_ms(6_000, 5_160, 500), 340);
    }

    #[test]
    fn labelled_main_split_clears_the_p1_bars() {
        let raw = include_str!("../fixtures/turns.json");
        let turns: Vec<LabelledTurn> = serde_json::from_str(raw).expect("turns.json");
        let main: Vec<_> = turns.into_iter().filter(|t| t.split == "main").collect();
        assert!(main.len() >= 200, "labelled main turns {}", main.len());
        let score = score_turns(&main);
        assert!(
            score.reduction() >= 0.65,
            "reduction {:.3} calls {}/{}",
            score.reduction(),
            score.claude_calls,
            score.baseline_calls
        );
        assert!(
            score.false_negative_rate() < 0.05,
            "fn {:.3} misses {}/{}",
            score.false_negative_rate(),
            score.high_value_false_negatives,
            score.high_value
        );
    }
}

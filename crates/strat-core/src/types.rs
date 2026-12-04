use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Speaker {
    User,
    Remote,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Utterance {
    pub turn_id: String,
    pub speaker: Speaker,
    pub text: String,
    pub is_partial: bool,
    /// Milliseconds from session start. Callers pass this so tests stay deterministic.
    pub at_ms: u64,
    /// When true, the gate skips filtering and routes to `claude_fast`.
    pub force: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateRoute {
    Ignore,
    UpdateSessionState,
    ClaudeFast,
    ClaudeDeep,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GateDecision {
    pub event_type: String,
    pub priority: String,
    pub route: GateRoute,
    pub deduplication_key: String,
    pub confidence: f32,
    pub merged_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HudCard {
    pub intent: String,
    pub headline: String,
    pub answer: String,
    pub talking_point: String,
    pub source_ref: String,
    pub confidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expandable_detail: Option<String>,
}

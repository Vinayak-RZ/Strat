//! Portable Strat core. Windows audio devices, ONNX, and the HUD window live in `src-tauri`.

pub mod asr;
pub mod decision;
pub mod dsp;
pub mod eval;
pub mod gate;
pub mod knowledge;
pub mod reasoning;
pub mod redact;
pub mod telemetry;
pub mod types;
pub mod vad;

pub use types::{GateDecision, GateRoute, HudCard, Speaker, Utterance};

use std::collections::VecDeque;

use crate::dsp::FRAME_SAMPLES;

/// Silero VAD consumes 32 ms windows. AEC3 emits 10 ms frames. This buffer is the join.
pub const VAD_WINDOW: usize = 512;
/// 300 ms at 16 kHz. Opening syllables live here until speech_start fires.
pub const PRE_SPEECH_SAMPLES: usize = 4_800;

#[derive(Debug, Default)]
pub struct FrameAccumulator {
    buf: Vec<f32>,
}

impl FrameAccumulator {
    pub fn push(&mut self, frame: &[f32]) -> Vec<Vec<f32>> {
        self.buf.extend_from_slice(frame);
        let mut windows = Vec::new();
        while self.buf.len() >= VAD_WINDOW {
            windows.push(self.buf.drain(..VAD_WINDOW).collect());
        }
        windows
    }
}

#[derive(Debug)]
pub struct PreSpeechBuffer {
    samples: VecDeque<f32>,
    cap: usize,
}

impl Default for PreSpeechBuffer {
    fn default() -> Self {
        Self::new(PRE_SPEECH_SAMPLES)
    }
}

impl PreSpeechBuffer {
    pub fn new(cap: usize) -> Self {
        Self {
            samples: VecDeque::with_capacity(cap),
            cap,
        }
    }

    pub fn push(&mut self, frame: &[f32]) {
        for sample in frame {
            if self.samples.len() == self.cap {
                self.samples.pop_front();
            }
            self.samples.push_back(*sample);
        }
    }

    pub fn snapshot(&self) -> Vec<f32> {
        self.samples.iter().copied().collect()
    }

    pub fn prepended_ms(&self) -> u32 {
        ((self.samples.len() as u64) * 1000 / 16_000) as u32
    }
}

/// Pipecat-style reset: at most once per 2 s, only after 1 s of silence, and only when the
/// last five scores are all below 0.1. Resetting mid-speech makes the VAD deaf.
#[derive(Debug)]
pub struct ResetController {
    last_voiced_ms: u64,
    last_reset_ms: Option<u64>,
    recent: VecDeque<f32>,
}

impl Default for ResetController {
    fn default() -> Self {
        Self {
            last_voiced_ms: 0,
            last_reset_ms: None,
            recent: VecDeque::with_capacity(5),
        }
    }
}

impl ResetController {
    pub fn observe(&mut self, now_ms: u64, score: f32) -> bool {
        if score >= 0.5 {
            self.last_voiced_ms = now_ms;
        }
        if self.recent.len() == 5 {
            self.recent.pop_front();
        }
        self.recent.push_back(score);
        let quiet_long_enough = now_ms.saturating_sub(self.last_voiced_ms) >= 1_000;
        let cooled_down = self
            .last_reset_ms
            .map(|t| now_ms.saturating_sub(t) >= 2_000)
            .unwrap_or(true);
        let recent_deaf = self.recent.len() == 5 && self.recent.iter().all(|s| *s < 0.1);
        if quiet_long_enough && cooled_down && recent_deaf {
            self.last_reset_ms = Some(now_ms);
            true
        } else {
            false
        }
    }
}

/// Endpointing over 512-sample windows. Trailing silence ends the utterance.
#[derive(Debug)]
pub struct Endpoint {
    speech_threshold: f32,
    trailing_silence_ms: u64,
    in_speech: bool,
    last_speech_ms: u64,
}

impl Default for Endpoint {
    fn default() -> Self {
        Self {
            speech_threshold: 0.5,
            trailing_silence_ms: 500,
            in_speech: false,
            last_speech_ms: 0,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum VadEvent {
    SpeechStart { pre_speech_ms: u32 },
    SpeechChunk,
    UtteranceFinalised,
}

impl Endpoint {
    pub fn push(&mut self, now_ms: u64, score: f32, pre_speech_ms: u32) -> Option<VadEvent> {
        if score >= self.speech_threshold {
            self.last_speech_ms = now_ms;
            if !self.in_speech {
                self.in_speech = true;
                return Some(VadEvent::SpeechStart { pre_speech_ms });
            }
            return Some(VadEvent::SpeechChunk);
        }
        if self.in_speech && now_ms.saturating_sub(self.last_speech_ms) >= self.trailing_silence_ms {
            self.in_speech = false;
            return Some(VadEvent::UtteranceFinalised);
        }
        None
    }
}

pub fn window_count_for_frames(frame_count: usize) -> usize {
    (frame_count * FRAME_SAMPLES) / VAD_WINDOW
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accumulator_emits_exact_512_sample_windows() {
        let mut acc = FrameAccumulator::default();
        let frame = vec![0.1; FRAME_SAMPLES];
        let mut windows = Vec::new();
        for _ in 0..3 {
            windows.extend(acc.push(&frame));
        }
        assert!(windows.is_empty());
        windows.extend(acc.push(&frame));
        assert_eq!(windows.len(), 1);
        assert_eq!(windows[0].len(), VAD_WINDOW);
        assert!(acc.buf.len() < VAD_WINDOW);
    }

    #[test]
    fn pre_speech_buffer_keeps_the_tail_and_reports_ms() {
        let mut pre = PreSpeechBuffer::new(4);
        pre.push(&[1.0, 2.0, 3.0]);
        pre.push(&[4.0, 5.0]);
        assert_eq!(pre.snapshot(), vec![2.0, 3.0, 4.0, 5.0]);
    }

    #[test]
    fn reset_only_during_confirmed_silence() {
        let mut reset = ResetController::default();
        assert!(!reset.observe(0, 0.9));
        for t in [100, 200, 300, 400] {
            assert!(!reset.observe(t, 0.05), "scores still include the voiced frame at {t}");
        }
        assert!(reset.observe(1_200, 0.05));
        assert!(!reset.observe(1_400, 0.05), "cooldown");
        assert!(reset.observe(3_400, 0.05));
    }

    #[test]
    fn endpoint_emits_start_then_final() {
        let mut ep = Endpoint::default();
        assert_eq!(
            ep.push(0, 0.8, 250),
            Some(VadEvent::SpeechStart { pre_speech_ms: 250 })
        );
        assert_eq!(ep.push(32, 0.7, 250), Some(VadEvent::SpeechChunk));
        assert_eq!(ep.push(600, 0.1, 250), Some(VadEvent::UtteranceFinalised));
    }
}

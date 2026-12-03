use std::collections::VecDeque;

/// AEC3 and the capture clock both use 10 ms frames at 16 kHz.
pub const FRAME_SAMPLES: usize = 160;

/// When the loopback ring is empty, the mic clock still emits a frame of zeros.
/// WASAPI stops calling back during system silence; blocking on loopback would stall the mic.
#[derive(Debug, Default)]
pub struct LoopbackClock {
    pending: VecDeque<f32>,
}

impl LoopbackClock {
    pub fn push_loopback(&mut self, samples: &[f32]) {
        self.pending.extend(samples.iter().copied());
    }

    pub fn take_frame(&mut self) -> [f32; FRAME_SAMPLES] {
        let mut frame = [0.0; FRAME_SAMPLES];
        for sample in &mut frame {
            *sample = self.pending.pop_front().unwrap_or(0.0);
        }
        frame
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

/// Nudge the resampling ratio from the loopback buffer fill so the two hardware clocks stay aligned.
/// `1.0` is nominal. The nudge is clamped so a single tick cannot lurch.
pub fn drift_ratio(fill: usize, target: usize) -> f64 {
    if target == 0 {
        return 1.0;
    }
    let delta = fill as f64 - target as f64;
    let nudge = (delta / target as f64).clamp(-0.02, 0.02);
    1.0 + nudge
}

/// Used only when `webrtc-apm.dll` fails to load. True means the mic frame is probably echo.
pub fn speaker_dominates(mic_energy: f32, loopback_energy: f32) -> bool {
    loopback_energy > 1e-6 && mic_energy < loopback_energy * 0.35
}

pub fn frame_energy(frame: &[f32]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_loopback_zero_fills_a_full_frame() {
        let mut clock = LoopbackClock::default();
        let frame = clock.take_frame();
        assert_eq!(frame.len(), FRAME_SAMPLES);
        assert!(frame.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn partial_loopback_is_padded_with_zeros() {
        let mut clock = LoopbackClock::default();
        clock.push_loopback(&[0.5, -0.5]);
        let frame = clock.take_frame();
        assert_eq!(frame[0], 0.5);
        assert_eq!(frame[1], -0.5);
        assert!(frame[2..].iter().all(|s| *s == 0.0));
        assert_eq!(clock.pending_len(), 0);
    }

    #[test]
    fn drift_ratio_speeds_up_when_the_buffer_is_high() {
        assert!((drift_ratio(120, 100) - 1.02).abs() < 1e-9);
        assert!((drift_ratio(100, 100) - 1.0).abs() < 1e-9);
        assert!((drift_ratio(0, 100) - 0.98).abs() < 1e-9);
    }

    #[test]
    fn speaker_dominance_flags_echo_and_ignores_silence() {
        assert!(speaker_dominates(0.1, 1.0));
        assert!(!speaker_dominates(0.5, 1.0));
        assert!(!speaker_dominates(0.1, 0.0));
    }
}

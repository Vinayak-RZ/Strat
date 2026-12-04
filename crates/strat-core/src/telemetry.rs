#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SessionReport {
    pub claude_calls: u32,
    pub input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub output_tokens: u64,
    pub cancelled_stale_requests: u32,
    pub useful_insights: u32,
    pub duration_ms: u64,
}

impl SessionReport {
    pub fn cache_hit_ratio(&self) -> f64 {
        let denom = self.cache_creation_input_tokens + self.cache_read_input_tokens;
        if denom == 0 {
            0.0
        } else {
            self.cache_read_input_tokens as f64 / denom as f64
        }
    }

    pub fn calls_per_hour(&self) -> f64 {
        if self.duration_ms == 0 {
            return 0.0;
        }
        self.claude_calls as f64 / (self.duration_ms as f64 / 3_600_000.0)
    }

    /// Rough USD using cache-read at 0.05x and cache-write at 1.25x of `input_usd_per_mtok`.
    pub fn estimated_cost_usd(&self, input_usd_per_mtok: f64, output_usd_per_mtok: f64) -> f64 {
        let uncached = self.input_tokens as f64 * input_usd_per_mtok / 1_000_000.0;
        let write = self.cache_creation_input_tokens as f64 * input_usd_per_mtok * 1.25 / 1_000_000.0;
        let read = self.cache_read_input_tokens as f64 * input_usd_per_mtok * 0.05 / 1_000_000.0;
        let output = self.output_tokens as f64 * output_usd_per_mtok / 1_000_000.0;
        uncached + write + read + output
    }

    pub fn cost_per_useful_insight(&self, input_usd_per_mtok: f64, output_usd_per_mtok: f64) -> f64 {
        if self.useful_insights == 0 {
            return self.estimated_cost_usd(input_usd_per_mtok, output_usd_per_mtok);
        }
        self.estimated_cost_usd(input_usd_per_mtok, output_usd_per_mtok) / self.useful_insights as f64
    }
}

pub fn call_reduction(baseline_calls: u32, gated_calls: u32) -> f64 {
    if baseline_calls == 0 {
        return 0.0;
    }
    (baseline_calls.saturating_sub(gated_calls)) as f64 / baseline_calls as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_hit_ratio_and_reduction() {
        let report = SessionReport {
            cache_creation_input_tokens: 100,
            cache_read_input_tokens: 400,
            duration_ms: 1_800_000,
            claude_calls: 4,
            ..SessionReport::default()
        };
        assert!((report.cache_hit_ratio() - 0.8).abs() < 1e-9);
        assert!((report.calls_per_hour() - 8.0).abs() < 1e-9);
        assert!((call_reduction(100, 30) - 0.70).abs() < 1e-9);
    }
}

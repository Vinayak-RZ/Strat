use std::thread;
use std::time::{Duration, Instant};

use strat_core::vad::ResetController;

use crate::audio;

/// One hour of silence scores. Confirms the reset stays rate-limited.
pub fn vad_resets_in_one_hour() -> u32 {
    let mut reset = ResetController::default();
    let mut fires = 0u32;
    let mut t = 0u64;
    let hour = 60 * 60 * 1_000;
    while t < hour {
        if reset.observe(t, 0.05) {
            fires += 1;
        }
        t += 32;
    }
    fires
}

pub fn working_set_mb() -> f64 {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        unsafe {
            let mut counters = std::mem::zeroed::<PROCESS_MEMORY_COUNTERS>();
            counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            let ok = GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut counters,
                counters.cb,
            );
            if ok == 0 {
                return 0.0;
            }
            counters.WorkingSetSize as f64 / (1024.0 * 1024.0)
        }
    }
    #[cfg(not(windows))]
    {
        0.0
    }
}

pub fn run(minutes: u64) -> Result<(), String> {
    let resets = vad_resets_in_one_hour();
    let dump = crate::session::data_root().join("fixtures").join("endurance");
    let capture = match audio::start_capture(Some(&dump)) {
        Ok(capture) => Some(capture),
        Err(err) => {
            crate::session::append_log(&format!("{{\"event\":\"endurance_audio\",\"error\":\"{err}\"}}"));
            None
        }
    };
    let started = Instant::now();
    let mut samples = Vec::new();
    let ticks = minutes.saturating_mul(2).max(1);
    for _ in 0..ticks {
        thread::sleep(Duration::from_secs(30));
        let mb = working_set_mb();
        samples.push(mb);
        crate::session::append_log(&format!(
            "{{\"event\":\"endurance\",\"ram_mb\":{mb:.1},\"vad_resets_per_quiet_hour\":{resets}}}"
        ));
    }
    let audio_note = capture.as_ref().map(|c| {
        serde_json::json!({
            "mic": c.mic_name,
            "loopback": c.loopback_name,
            "loopback_error": c.loopback_error,
        })
    });
    drop(capture);
    let peak = samples.iter().copied().fold(0.0_f64, f64::max);
    let report = serde_json::json!({
        "minutes": minutes,
        "elapsed_s": started.elapsed().as_secs(),
        "samples": samples.len(),
        "peak_ram_mb": peak,
        "under_650": peak < 650.0,
        "vad_resets_per_quiet_hour": resets,
        "audio": audio_note,
        "ram_mb": samples,
    });
    let path = crate::session::data_root().join("logs").join("endurance.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap_or_default())
        .map_err(|e| e.to_string())?;
    println!("{report}");
    Ok(())
}

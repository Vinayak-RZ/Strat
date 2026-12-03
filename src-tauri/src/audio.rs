use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::HeapRb;
use strat_core::dsp::{frame_energy, speaker_dominates, LoopbackClock, FRAME_SAMPLES};

pub struct RunningCapture {
    stop: Arc<AtomicBool>,
    // Held so WASAPI keeps the streams open until drop.
    _mic: cpal::Stream,
    _loopback: cpal::Stream,
    worker: Option<JoinHandle<()>>,
}

pub fn input_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.input_devices()
        .map(|list| list.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub fn output_devices() -> Vec<String> {
    let host = cpal::default_host();
    host.output_devices()
        .map(|list| list.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}

pub fn default_names() -> (String, String) {
    let host = cpal::default_host();
    let mic = host
        .default_input_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_else(|| "none".into());
    let render = host
        .default_output_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_else(|| "none".into());
    (mic, render)
}

/// Opens the mic and a WASAPI loopback stream on the default render device.
/// Callbacks only push samples into ring buffers. The worker emits 16 kHz frames.
pub fn start_capture(dump_dir: Option<&Path>) -> Result<RunningCapture, String> {
    let host = cpal::default_host();
    let mic_device = host.default_input_device().ok_or("no default input device")?;
    let render = host.default_output_device().ok_or("no default output device")?;
    tracing::info!(
        mic = %mic_device.name().unwrap_or_default(),
        render = %render.name().unwrap_or_default(),
        "audio endpoints"
    );

    let mic_config = mic_device
        .default_input_config()
        .map_err(|e| e.to_string())?;
    let loop_config = render.default_input_config().map_err(|e| e.to_string())?;

    let mic_rb = HeapRb::<f32>::new(mic_config.sample_rate().0 as usize * 4);
    let loop_rb = HeapRb::<f32>::new(loop_config.sample_rate().0 as usize * 4);
    let (mut mic_prod, mic_cons) = mic_rb.split();
    let (mut loop_prod, loop_cons) = loop_rb.split();

    let mic_channels = mic_config.channels();
    let loop_channels = loop_config.channels();
    let mic_rate = mic_config.sample_rate().0;
    let loop_rate = loop_config.sample_rate().0;

    let mic_stream = mic_device
        .build_input_stream(
            &mic_config.into(),
            move |data: &[f32], _| {
                push_mono(&mut mic_prod, data, mic_channels);
            },
            |err| tracing::warn!(error = %err, "mic stream"),
            None,
        )
        .map_err(|e| e.to_string())?;
    let loop_stream = render
        .build_input_stream(
            &loop_config.into(),
            move |data: &[f32], _| {
                push_mono(&mut loop_prod, data, loop_channels);
            },
            |err| tracing::warn!(error = %err, "loopback stream"),
            None,
        )
        .map_err(|e| e.to_string())?;

    mic_stream.play().map_err(|e| e.to_string())?;
    loop_stream.play().map_err(|e| e.to_string())?;

    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = stop.clone();
    let dump_user = dump_dir.map(|d| d.join("user.wav"));
    let dump_remote = dump_dir.map(|d| d.join("remote.wav"));
    let worker = thread::spawn(move || {
        run_clock(mic_cons, loop_cons, mic_rate, loop_rate, stop_worker, dump_user, dump_remote);
    });

    Ok(RunningCapture {
        stop,
        _mic: mic_stream,
        _loopback: loop_stream,
        worker: Some(worker),
    })
}

impl Drop for RunningCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn push_mono(prod: &mut impl Producer<Item = f32>, data: &[f32], channels: u16) {
    let channels = channels.max(1) as usize;
    let mut i = 0;
    while i + channels <= data.len() {
        let mut sum = 0.0;
        for c in 0..channels {
            sum += data[i + c];
        }
        let _ = prod.try_push(sum / channels as f32);
        i += channels;
    }
}

fn run_clock(
    mut mic: impl Consumer<Item = f32> + Send,
    mut remote: impl Consumer<Item = f32> + Send,
    mic_rate: u32,
    loop_rate: u32,
    stop: Arc<AtomicBool>,
    dump_user: Option<std::path::PathBuf>,
    dump_remote: Option<std::path::PathBuf>,
) {
    let mut clock = LoopbackClock::default();
    let mut user_pcm = Vec::new();
    let mut remote_pcm = Vec::new();
    let mut mic_buf = Vec::new();
    let mut loop_buf = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        drain(&mut mic, &mut mic_buf);
        drain(&mut remote, &mut loop_buf);
        let mic_16 = to_16k(&mic_buf, mic_rate);
        let loop_16 = to_16k(&loop_buf, loop_rate);
        mic_buf.clear();
        loop_buf.clear();
        clock.push_loopback(&loop_16);
        let frames = mic_16.len() / FRAME_SAMPLES;
        for frame_i in 0..frames {
            let start = frame_i * FRAME_SAMPLES;
            let mic_frame = &mic_16[start..start + FRAME_SAMPLES];
            let remote_frame = clock.take_frame();
            if speaker_dominates(frame_energy(mic_frame), frame_energy(&remote_frame)) {
                user_pcm.extend(std::iter::repeat(0.0).take(FRAME_SAMPLES));
            } else {
                user_pcm.extend_from_slice(mic_frame);
            }
            remote_pcm.extend_from_slice(&remote_frame);
        }
        thread::sleep(Duration::from_millis(10));
    }
    if let Some(path) = dump_user {
        let _ = write_wav(&path, &user_pcm);
    }
    if let Some(path) = dump_remote {
        let _ = write_wav(&path, &remote_pcm);
    }
}

fn drain(cons: &mut impl Consumer<Item = f32>, out: &mut Vec<f32>) {
    while let Some(sample) = cons.try_pop() {
        out.push(sample);
    }
}

fn to_16k(input: &[f32], rate: u32) -> Vec<f32> {
    if input.is_empty() || rate == 0 {
        return Vec::new();
    }
    if rate == 16_000 {
        return input.to_vec();
    }
    let ratio = rate as f64 / 16_000.0;
    let out_len = (input.len() as f64 / ratio) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = input.get(idx).copied().unwrap_or(0.0);
        let b = input.get(idx + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * frac);
    }
    out
}

fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(path)?;
    let data_bytes = (samples.len() * 4) as u32;
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&3u16.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&16_000u32.to_le_bytes());
    header.extend_from_slice(&(16_000u32 * 4).to_le_bytes());
    header.extend_from_slice(&4u16.to_le_bytes());
    header.extend_from_slice(&32u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_bytes.to_le_bytes());
    file.write_all(&header)?;
    for sample in samples {
        file.write_all(&sample.to_le_bytes())?;
    }
    Ok(())
}

pub fn aec_dll_present(resource_dir: &Path) -> bool {
    resource_dir.join("webrtc-apm.dll").exists()
}

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::HeapRb;
use strat_core::dsp::{frame_energy, speaker_dominates, LoopbackClock, FRAME_SAMPLES};

pub struct RunningCapture {
    stop: Arc<AtomicBool>,
    // Held so WASAPI keeps the streams open until drop.
    _mic: Option<cpal::Stream>,
    _loopback: Option<cpal::Stream>,
    worker: Option<JoinHandle<()>>,
    recent_mic: Arc<Mutex<Vec<f32>>>,
    pub mic_chunks: Option<Receiver<Vec<f32>>>,
    pub mic_name: String,
    pub loopback_name: String,
    pub loopback_error: Option<String>,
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
        .map_err(|e| format!("mic config: {e}"))?;

    let mic_rb = HeapRb::<f32>::new(mic_config.sample_rate().0 as usize * 4);
    let loop_rb = HeapRb::<f32>::new(48_000 * 4);
    let (mut mic_prod, mic_cons) = mic_rb.split();
    let (loop_prod, loop_cons) = loop_rb.split();
    // One producer, many device attempts. try_lock skips a callback instead of blocking it.
    let loop_slot = Arc::new(Mutex::new(Some(loop_prod)));

    let mic_channels = mic_config.channels();
    let mic_rate = mic_config.sample_rate().0;

    let mic_stream = mic_device
        .build_input_stream(
            &mic_config.into(),
            move |data: &[f32], _| {
                push_mono(&mut mic_prod, data, mic_channels);
            },
            |err| tracing::warn!(error = %err, "mic stream"),
            None,
        )
        .map_err(|e| format!("mic: {e}"))?;
    let (loop_stream, loop_rate, loopback_name, loopback_error) = open_loopback(&host, &loop_slot);

    mic_stream.play().map_err(|e| format!("mic play: {e}"))?;
    if let Some(stream) = &loop_stream {
        stream.play().map_err(|e| format!("loopback play: {e}"))?;
    }

    let stop = Arc::new(AtomicBool::new(false));
    let stop_worker = stop.clone();
    let recent_mic = Arc::new(Mutex::new(Vec::<f32>::new()));
    let recent_worker = recent_mic.clone();
    let (chunk_tx, chunk_rx) = mpsc::channel::<Vec<f32>>();
    let dump_user = dump_dir.map(|d| d.join("user.wav"));
    let dump_remote = dump_dir.map(|d| d.join("remote.wav"));
    let worker = thread::spawn(move || {
        run_clock(
            mic_cons,
            loop_cons,
            mic_rate,
            loop_rate,
            stop_worker,
            dump_user,
            dump_remote,
            recent_worker,
            chunk_tx,
        );
    });

    Ok(RunningCapture {
        stop,
        _mic: Some(mic_stream),
        _loopback: loop_stream,
        worker: Some(worker),
        recent_mic,
        mic_chunks: Some(chunk_rx),
        mic_name: mic_device.name().unwrap_or_else(|_| "mic".into()),
        loopback_name,
        loopback_error,
    })
}

fn open_loopback<P>(
    host: &cpal::Host,
    slot: &Arc<Mutex<Option<P>>>,
) -> (Option<cpal::Stream>, u32, String, Option<String>)
where
    P: Producer<Item = f32> + Send + 'static,
{
    let mut errors = Vec::new();
    let mut devices = Vec::new();
    if let Some(default) = host.default_output_device() {
        devices.push(default);
    }
    if let Ok(list) = host.output_devices() {
        devices.extend(list);
    }
    for device in devices {
        let name = device.name().unwrap_or_else(|_| "output".into());
        let config = match device.default_input_config() {
            Ok(config) => config,
            Err(err) => {
                errors.push(format!("{name}: {err}"));
                continue;
            }
        };
        let channels = config.channels();
        let rate = config.sample_rate().0;
        let slot_cb = Arc::clone(slot);
        match device.build_input_stream(
            &config.into(),
            move |data: &[f32], _| {
                let Ok(mut guard) = slot_cb.try_lock() else {
                    return;
                };
                if let Some(prod) = guard.as_mut() {
                    push_mono(prod, data, channels);
                }
            },
            |err| tracing::warn!(error = %err, "loopback stream"),
            None,
        ) {
            Ok(stream) => return (Some(stream), rate, name, None),
            Err(err) => errors.push(format!("{name}: {err}")),
        }
    }
    (
        None,
        48_000,
        "none".into(),
        Some(if errors.is_empty() {
            "no output device".into()
        } else {
            errors.join("; ")
        }),
    )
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
    recent_mic: Arc<Mutex<Vec<f32>>>,
    chunk_tx: Sender<Vec<f32>>,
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
        remember_mic(&recent_mic, &mic_16);
        let _ = chunk_tx.send(mic_16.clone());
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
            // Keep the dump bounded. A full hour at 16 kHz f32 is ~440 MB for two streams.
            const DUMP_CAP: usize = 16_000 * 30;
            if user_pcm.len() > DUMP_CAP {
                let extra = user_pcm.len() - DUMP_CAP;
                user_pcm.drain(..extra);
            }
            if remote_pcm.len() > DUMP_CAP {
                let extra = remote_pcm.len() - DUMP_CAP;
                remote_pcm.drain(..extra);
            }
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

const RECENT_MIC_CAP: usize = 16_000 * 12;

fn remember_mic(recent: &Mutex<Vec<f32>>, samples: &[f32]) {
    if samples.is_empty() {
        return;
    }
    let Ok(mut buf) = recent.lock() else { return };
    buf.extend_from_slice(samples);
    if buf.len() > RECENT_MIC_CAP {
        let extra = buf.len() - RECENT_MIC_CAP;
        buf.drain(..extra);
    }
}

impl RunningCapture {
    /// Writes the last few seconds of microphone audio. Returns the sample count.
    pub fn save_recent_mic(&self, path: &Path) -> Result<usize, String> {
        let samples = self.recent_mic.lock().map_err(|err| err.to_string())?.clone();
        if samples.len() < 16_000 {
            return Err("mic has less than one second. Speak, then send again.".into());
        }
        write_wav(path, &samples).map_err(|err| err.to_string())?;
        Ok(samples.len())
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

pub fn write_live_wav(path: &Path, samples: &[f32]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    write_wav(path, samples).map_err(|err| err.to_string())
}

fn write_wav(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::File::create(path)?;
    let data_bytes = (samples.len() * 2) as u32;
    let mut header = Vec::with_capacity(44);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16u32.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&1u16.to_le_bytes());
    header.extend_from_slice(&16_000u32.to_le_bytes());
    header.extend_from_slice(&(16_000u32 * 2).to_le_bytes());
    header.extend_from_slice(&2u16.to_le_bytes());
    header.extend_from_slice(&16u16.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_bytes.to_le_bytes());
    file.write_all(&header)?;
    for sample in samples {
        let pcm = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        file.write_all(&pcm.to_le_bytes())?;
    }
    Ok(())
}

pub fn aec_dll_present(resource_dir: &Path) -> bool {
    resource_dir.join("webrtc-apm.dll").exists()
}

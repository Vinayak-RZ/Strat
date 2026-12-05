pub mod audio;
mod claude;
mod decision;
pub mod endurance;
pub mod ort_engine;
mod session;

use std::sync::{Arc, Mutex};

use strat_core::gate::RulesGate;
use strat_core::knowledge::{build_snapshot, SourceFile};
use strat_core::decision::Bucket;
use strat_core::reasoning::{
    build_layers, is_echo, is_repeat, parse_card, route_profile, TurnRef,
};
use strat_core::telemetry::SessionReport;
use strat_core::types::{Speaker, Utterance};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tokio_util::sync::CancellationToken;

struct AppState {
    gate: RulesGate,
    session_id: String,
    report: SessionReport,
    folder: Option<String>,
    long_sparse: bool,
    cloud_stt: bool,
    parakeet: bool,
    click_through: bool,
    visible: bool,
    cancel: Option<CancellationToken>,
    capture: Option<audio::RunningCapture>,
    hud_gen: u64,
    paused: bool,
    held_line: String,
    held_at_ms: u64,
    last_remote: String,
    last_remote_at: u64,
    recent_sent: Vec<(String, u64)>,
    last_talking: String,
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HudEvent {
    headline: String,
    answer: String,
    talking_point: String,
    source_ref: String,
    confidence: String,
    empty: bool,
    offline: bool,
    cloud_stt: bool,
    status: String,
    working: bool,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    session::ensure_layout();
    let context = session::context_dir().to_string_lossy().to_string();
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .json()
        .with_writer(std::io::sink)
        .init();
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(Arc::new(Mutex::new(AppState {
            gate: RulesGate::default(),
            session_id: format!("s{}", now_ms()),
            report: SessionReport::default(),
            folder: Some(context),
            long_sparse: false,
            cloud_stt: false,
            parakeet: false,
            click_through: false,
            visible: true,
            cancel: None,
            capture: None,
            hud_gen: 0,
            paused: false,
            held_line: String::new(),
            held_at_ms: 0,
            last_remote: String::new(),
            last_remote_at: 0,
            recent_sent: Vec::new(),
            last_talking: String::new(),
        })))
        .setup(|app| {
            if let Some(window) = app.get_webview_window("hud") {
                harden(&window);
                register_hotkeys(app.handle(), &window);
            }
            if let Ok(conn) = session::open_db() {
                let slot = shared(app.handle());
                let id = slot.lock().expect("state").session_id.clone();
                let _ = session::insert_session(&conn, &id, now_ms() as i64);
            }
            session::append_log(&format!(
                "{{\"event\":\"start\",\"session\":\"boot\",\"models\":{}}}",
                session::model_status()
            ));
            let dump = session::data_root().join("fixtures").join("p0b");
            match audio::start_capture(Some(&dump)) {
                Ok(mut capture) => {
                    let chunks = capture.mic_chunks.take();
                    let slot = shared(app.handle());
                    let mut state = slot.lock().expect("state");
                    state.capture = Some(capture);
                    drop(state);
                    if let Some(chunks) = chunks {
                        spawn_ear(app.handle().clone(), chunks);
                    }
                }
                Err(err) => session::append_log(&format!("{{\"event\":\"mic_start\",\"error\":\"{err}\"}}")),
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            inject_turn,
            set_folder,
            set_secret,
            device_status,
            toggle_cloud_stt,
            toggle_parakeet,
            set_long_sparse,
            purge_data,
            session_report,
            start_audio,
            stop_audio,
            ort_probe,
            submit_line,
            transcribe_mic,
            set_paused
        ])
        .run(tauri::generate_context!())
        .expect("error while running Strat");
}

fn shared(app: &AppHandle) -> Arc<Mutex<AppState>> {
    Arc::clone(&*app.state::<Arc<Mutex<AppState>>>())
}

fn harden(window: &WebviewWindow) {
    let _ = window.set_ignore_cursor_events(false);
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
            GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WDA_EXCLUDEFROMCAPTURE,
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
        };
        if let Ok(hwnd) = window.hwnd() {
            let hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
            unsafe {
                SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(
                    hwnd,
                    GWL_EXSTYLE,
                    style | WS_EX_NOACTIVATE as isize | WS_EX_NOREDIRECTIONBITMAP as isize,
                );
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}

fn register_hotkeys(app: &AppHandle, window: &WebviewWindow) {
    use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
    let shortcuts = [
        (Modifiers::CONTROL | Modifiers::SHIFT, Code::KeyH, "hide"),
        (Modifiers::CONTROL | Modifiers::SHIFT, Code::KeyL, "lock"),
        (Modifiers::CONTROL | Modifiers::SHIFT, Code::Space, "force"),
        (Modifiers::CONTROL | Modifiers::SHIFT, Code::KeyX, "clear"),
    ];
    for (mods, code, action) in shortcuts {
        let shortcut = Shortcut::new(Some(mods), code);
        let app_handle = app.clone();
        let label = action.to_string();
        let _ = app.global_shortcut().on_shortcut(shortcut, move |_app, _sc, event| {
            if event.state == ShortcutState::Pressed {
                on_hotkey(&app_handle, &label);
            }
        });
        let _ = window;
    }
}

fn on_hotkey(app: &AppHandle, action: &str) {
    let Some(window) = app.get_webview_window("hud") else { return };
    let slot = shared(app);
    let mut state = slot.lock().expect("state");
    match action {
        "hide" => {
            state.visible = !state.visible;
            if state.visible {
                let _ = window.show();
            } else {
                let _ = window.hide();
            }
        }
        "lock" => {
            state.click_through = !state.click_through;
            let _ = window.set_ignore_cursor_events(state.click_through);
        }
        "clear" => {
            if let Some(cancel) = state.cancel.take() {
                cancel.cancel();
                state.report.cancelled_stale_requests += 1;
            }
            let _ = app.emit("hud", empty_event(state.cloud_stt));
        }
        "force" => {
            drop(state);
            let _ = inject_turn(app.clone(), "force the last point".into(), "remote".into(), true);
        }
        _ => {}
    }
}

fn empty_event(cloud_stt: bool) -> HudEvent {
    HudEvent {
        headline: String::new(),
        answer: String::new(),
        talking_point: String::new(),
        source_ref: String::new(),
        confidence: String::new(),
        empty: true,
        offline: false,
        cloud_stt,
        status: String::new(),
        working: false,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn read_folder(path: &str) -> Vec<SourceFile> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(path) else { return files };
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        files.push(SourceFile {
            relative_path: name,
            bytes: meta.len(),
            mtime_ms: meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0),
            text,
        });
    }
    files
}

#[tauri::command]
fn set_folder(app: AppHandle, path: String) -> Result<String, String> {
    let files = read_folder(&path);
    let snap = build_snapshot(&files, &["md", "txt", "pdf", "docx"]);
    let slot = shared(&app);
    let mut state = slot.lock().map_err(|e| e.to_string())?;
    state.folder = Some(path);
    session::append_log(&format!(
        "{{\"event\":\"snapshot\",\"tokens\":{},\"skipped\":{}}}",
        snap.token_estimate,
        snap.skipped.len()
    ));
    Ok(format!(
        "tokens={} warn={} truncated={}",
        snap.token_estimate,
        snap.warn,
        snap.truncated.len()
    ))
}

#[tauri::command]
fn set_secret(account: String, value: String) -> Result<(), String> {
    session::store_secret(&account, &value)
}

#[tauri::command]
fn device_status() -> serde_json::Value {
    let (mic, render) = audio::default_names();
    serde_json::json!({
        "mic": mic,
        "render": render,
        "inputs": audio::input_devices(),
        "outputs": audio::output_devices(),
        "models": session::model_status(),
        "aec": audio::aec_dll_present(&session::data_root().join("resources")),
    })
}

#[tauri::command]
fn toggle_cloud_stt(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let slot = shared(&app);
    let mut state = slot.lock().map_err(|e| e.to_string())?;
    state.cloud_stt = enabled;
    session::append_log(&format!("{{\"event\":\"cloud_stt\",\"enabled\":{enabled}}}"));
    Ok(enabled)
}

#[tauri::command]
fn toggle_parakeet(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let slot = shared(&app);
    let mut state = slot.lock().map_err(|e| e.to_string())?;
    state.parakeet = enabled;
    session::append_log(&format!(
        "{{\"event\":\"parakeet\",\"enabled\":{enabled},\"directml\":true}}"
    ));
    Ok(enabled)
}

#[tauri::command]
fn set_long_sparse(app: AppHandle, enabled: bool) -> Result<&'static str, String> {
    let slot = shared(&app);
    let mut state = slot.lock().map_err(|e| e.to_string())?;
    state.long_sparse = enabled;
    Ok(if enabled { "1h" } else { "5m" })
}

#[tauri::command]
fn purge_data() -> Result<(), String> {
    let conn = session::open_db()?;
    session::purge(&conn)
}

#[tauri::command]
fn session_report(app: AppHandle) -> Result<SessionReport, String> {
    let slot = shared(&app);
    let state = slot.lock().map_err(|e| e.to_string())?;
    Ok(state.report.clone())
}

#[tauri::command]
fn submit_line(app: AppHandle, text: String, speaker: String) -> Result<String, String> {
    let speaker = if speaker == "user" { "user" } else { "remote" };
    inject_turn(app, text, speaker.into(), false)
}

#[tauri::command]
async fn transcribe_mic(app: AppHandle) -> Result<String, String> {
    {
        let slot = shared(&app);
        let mut state = slot.lock().map_err(|err| err.to_string())?;
        if state.capture.is_none() {
            let dump = session::data_root().join("fixtures").join("p0b");
            state.capture = Some(audio::start_capture(Some(&dump))?);
            return Ok("Mic is on. Speak, then press Send mic.".into());
        }
    }
    let wav = session::data_root().join("fixtures").join("p0b").join("recent-mic.wav");
    {
        let slot = shared(&app);
        let state = slot.lock().map_err(|err| err.to_string())?;
        let capture = state.capture.as_ref().ok_or("mic is not running")?;
        capture.save_recent_mic(&wav)?;
    }
    let text = tauri::async_runtime::spawn_blocking(move || transcribe_wav(&wav))
        .await
        .map_err(|err| err.to_string())??;
    if text.trim().is_empty() {
        return Err("mic transcript was empty".into());
    }
    let sent = text.clone();
    inject_turn(app, text, "remote".into(), false)?;
    Ok(sent)
}

fn level_bars(energy: f32) -> [f32; 5] {
    let amp = (energy.sqrt() * 14.0).clamp(0.0, 1.0);
    let shape = [0.42, 0.72, 1.0, 0.78, 0.48];
    let mut bars = [0.16_f32; 5];
    if amp < 0.04 {
        return bars;
    }
    for (index, weight) in shape.iter().enumerate() {
        bars[index] = (0.16 + amp * weight).clamp(0.16, 1.0);
    }
    bars
}

fn spawn_ear(app: AppHandle, chunks: std::sync::mpsc::Receiver<Vec<f32>>) {
    std::thread::spawn(move || {
        if let Err(err) = ear_loop(&app, chunks) {
            session::append_log(&format!(
                "{{\"event\":\"ear\",\"error\":\"{}\"}}",
                err.replace('"', "'")
            ));
        }
    });
}

struct Transcriber {
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    stdout: std::io::BufReader<std::process::ChildStdout>,
}

fn start_transcriber() -> Result<Transcriber, String> {
    let python = std::env::var("STRAT_PYTHON")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from(r"D:\Strat\.venv-bench\Scripts\python.exe"));
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/transcribe_wav.py");
    let log_path = session::data_root().join("logs").join("transcriber.err");
    let err_file = std::fs::File::create(&log_path).map_err(|err| err.to_string())?;
    let mut child = std::process::Command::new(python)
        .arg(&script)
        .arg("--serve")
        .current_dir(script.parent().unwrap_or(std::path::Path::new(".")))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(err_file)
        .spawn()
        .map_err(|err| err.to_string())?;
    let stdin = child.stdin.take().ok_or("transcriber stdin")?;
    let mut stdout = std::io::BufReader::new(child.stdout.take().ok_or("transcriber stdout")?);
    let mut ready = String::new();
    std::io::BufRead::read_line(&mut stdout, &mut ready).map_err(|err| err.to_string())?;
    if !ready.starts_with("ready") {
        return Err(format!("transcriber said {ready}"));
    }
    Ok(Transcriber { child, stdin, stdout })
}

fn ear_loop(app: &AppHandle, chunks: std::sync::mpsc::Receiver<Vec<f32>>) -> Result<(), String> {
    let mut ear = start_transcriber()?;
    let mut uttered = Vec::<f32>::new();
    let mut pre = Vec::<f32>::new();
    let mut in_speech = false;
    let mut speech_n = 0usize;
    let mut silence_n = 0usize;
    let mut meter = 0usize;
    while let Ok(block) = chunks.recv() {
        let mut offset = 0;
        while offset + strat_core::dsp::FRAME_SAMPLES <= block.len() {
            let frame = &block[offset..offset + strat_core::dsp::FRAME_SAMPLES];
            offset += strat_core::dsp::FRAME_SAMPLES;
            let energy = strat_core::dsp::frame_energy(frame);
            let paused = is_paused(app);
            let loud = !paused && energy > 0.0008;
            meter += 1;
            if meter % 4 == 0 {
                let _ = app.emit("level", level_bars(if paused { 0.0 } else { energy }));
            }
            if paused {
                in_speech = false;
                uttered.clear();
                pre.clear();
                speech_n = 0;
                silence_n = 0;
                continue;
            }
            if loud {
                if !in_speech {
                    in_speech = true;
                    uttered.extend_from_slice(&pre);
                }
                uttered.extend_from_slice(frame);
                speech_n += frame.len();
                silence_n = 0;
            } else if in_speech {
                uttered.extend_from_slice(frame);
                silence_n += frame.len();
                let long_enough = silence_n >= 19_200 && speech_n >= 8_000;
                let too_long = speech_n >= 16_000 * 12;
                if long_enough || too_long {
                    let audio = std::mem::take(&mut uttered);
                    if let Err(err) = finish_utterance(app, &mut ear, &audio) {
                        session::append_log(&format!(
                            "{{\"event\":\"ear\",\"error\":\"{}\"}}",
                            err.replace('"', "'")
                        ));
                        let _ = ear.child.kill();
                        ear = start_transcriber()?;
                    }
                    in_speech = false;
                    speech_n = 0;
                    silence_n = 0;
                }
            } else {
                pre.extend_from_slice(frame);
                if pre.len() > 4_800 {
                    let extra = pre.len() - 4_800;
                    pre.drain(..extra);
                }
            }
        }
    }
    let _ = ear.child.kill();
    Ok(())
}

fn finish_utterance(app: &AppHandle, ear: &mut Transcriber, audio: &[f32]) -> Result<(), String> {
    let path = session::data_root()
        .join("fixtures")
        .join("p0b")
        .join(format!("live-{}.wav", now_ms()));
    audio::write_live_wav(&path, audio)?;
    use std::io::Write;
    writeln!(ear.stdin, "{}", path.display()).map_err(|err| err.to_string())?;
    ear.stdin.flush().map_err(|err| err.to_string())?;
    let mut line = String::new();
    std::io::BufRead::read_line(&mut ear.stdout, &mut line).map_err(|err| err.to_string())?;
    let text = line.trim();
    if text.is_empty() {
        return Ok(());
    }
    session::append_transcript("heard", text);
    let Some(ready) = take_ready_line(app, text) else {
        return Ok(());
    };
    let _ = inject_turn(app.clone(), ready, "remote".into(), false);
    Ok(())
}

const HOLD_MS: u64 = 8_000;

fn take_ready_line(app: &AppHandle, text: &str) -> Option<String> {
    let slot = shared(app);
    let mut state = slot.lock().expect("state");
    if state.paused {
        state.held_line.clear();
        return None;
    }
    let now = now_ms();
    let held = if !state.held_line.is_empty() && now.saturating_sub(state.held_at_ms) <= HOLD_MS {
        state.held_line.clone()
    } else {
        String::new()
    };
    let (combined, open) = strat_core::gate::fold_fragment(&held, text);
    if open {
        let words = combined.split_whitespace().count();
        session::append_log(&format!("{{\"event\":\"hold\",\"words\":{words}}}"));
        state.held_line = combined;
        state.held_at_ms = now;
        return None;
    }
    state.held_line.clear();
    Some(combined)
}

fn transcribe_wav(path: &std::path::Path) -> Result<String, String> {
    let python = std::env::var("STRAT_PYTHON")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from(r"D:\Strat\.venv-bench\Scripts\python.exe"));
    let script = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../tools/transcribe_wav.py");
    let output = std::process::Command::new(python)
        .arg(&script)
        .arg(path)
        .current_dir(script.parent().unwrap_or(std::path::Path::new(".")))
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("transcribe failed: {err}"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[tauri::command]
fn start_audio(app: AppHandle) -> Result<String, String> {
    let dump = session::data_root().join("fixtures").join("p0b");
    let capture = audio::start_capture(Some(&dump))?;
    let slot = shared(&app);
    let mut state = slot.lock().map_err(|e| e.to_string())?;
    state.capture = Some(capture);
    let (mic, render) = audio::default_names();
    session::append_log(&format!(
        "{{\"event\":\"audio_start\",\"mic\":\"{mic}\",\"render\":\"{render}\"}}"
    ));
    Ok(format!("{mic} | {render}"))
}

#[tauri::command]
fn ort_probe(parakeet: bool) -> Result<serde_json::Value, String> {
    let mut hub = ort_engine::OrtHub::load(&session::data_root(), parakeet)?;
    let probe = hub.probe()?;
    Ok(serde_json::json!({
        "silero_ms": probe.silero_ms,
        "moonshine_encode_ms": probe.moonshine_encode_ms,
        "minilm_ms": probe.minilm_ms,
        "parakeet_loaded": probe.parakeet_loaded,
        "parakeet_error": hub.parakeet_error,
    }))
}

#[tauri::command]
fn set_paused(app: AppHandle, paused: bool) -> bool {
    let slot = shared(&app);
    let mut state = slot.lock().expect("state");
    state.paused = paused;
    if paused {
        if let Some(cancel) = state.cancel.take() {
            cancel.cancel();
        }
        state.hud_gen = state.hud_gen.wrapping_add(1);
        state.held_line.clear();
    }
    session::append_log(&format!("{{\"event\":\"paused\",\"value\":{paused}}}"));
    paused
}

fn is_paused(app: &AppHandle) -> bool {
    shared(app).lock().map(|state| state.paused).unwrap_or(false)
}

#[tauri::command]
fn stop_audio(app: AppHandle) -> Result<(), String> {
    let slot = shared(&app);
    let mut state = slot.lock().map_err(|e| e.to_string())?;
    state.capture = None;
    Ok(())
}

#[tauri::command]
fn inject_turn(app: AppHandle, text: String, speaker: String, force: bool) -> Result<String, String> {
    if is_paused(&app) && !force {
        return Ok("paused".into());
    }
    let speaker = if speaker == "user" { Speaker::User } else { Speaker::Remote };
    let at = now_ms();
    let turn_id = format!("t{at}");
    let utterance = Utterance {
        turn_id: turn_id.clone(),
        speaker,
        text,
        is_partial: false,
        at_ms: at,
        force,
    };
    let slot = shared(&app);
    let mut state = slot.lock().map_err(|e| e.to_string())?;
    let mut decisions = state.gate.push(utterance, at);
    decisions.extend(state.gate.flush(at + 2_000));
    let Some(decision) = decisions.into_iter().next() else {
        return Ok("empty".into());
    };
    let route = format!("{:?}", decision.route);
    session::append_log(&format!(
        "{{\"event\":\"gate\",\"turn_id\":\"{turn_id}\",\"route\":\"{route}\",\"event_type\":\"{}\"}}",
        decision.event_type
    ));
    if let Ok(conn) = session::open_db() {
        let _ = session::insert_turn(
            &conn,
            &turn_id,
            &state.session_id,
            match speaker {
                Speaker::User => "user",
                Speaker::Remote => "remote",
            },
            &decision.merged_text,
            &route,
        );
    }
    session::append_transcript(
        match speaker {
            Speaker::User => "user",
            Speaker::Remote => "remote",
        },
        &decision.merged_text,
    );
    if route_profile(decision.route) == "none" {
        if decision.route == strat_core::types::GateRoute::UpdateSessionState {
            let _ = app.emit(
                "hud",
                HudEvent {
                    headline: "Noted locally".into(),
                    answer: String::new(),
                    talking_point: String::new(),
                    source_ref: String::new(),
                    confidence: String::new(),
                    empty: false,
                    offline: false,
                    cloud_stt: state.cloud_stt,
                    status: "Noted locally.".into(),
                    working: false,
                },
            );
        }
        return Ok(decision.event_type);
    }
    let folder = state.folder.clone();
    let long_sparse = state.long_sparse;
    let cloud = state.cloud_stt;
    let session_id = state.session_id.clone();
    let line = decision.merged_text.clone();
    if matches!(speaker, Speaker::Remote) {
        state.last_remote = line.clone();
        state.last_remote_at = at;
    }
    let echo = !force
        && matches!(speaker, Speaker::User)
        && is_echo(&line, &state.last_remote, at, state.last_remote_at);
    let repeat = !force && is_repeat(&line, &state.recent_sent, at);
    let last_talking = state.last_talking.clone();
    if echo || repeat {
        drop(state);
        show_settled(&app, cloud, "Already covered.");
        return Ok("repeat".into());
    }
    if let Some(cancel) = state.cancel.take() {
        cancel.cancel();
        state.report.cancelled_stale_requests += 1;
    }
    drop(state);

    let judged = if force {
        Bucket::Send
    } else {
        strat_core::decision::bucket(&line)
    };
    session::append_log(&format!(
        "{{\"event\":\"decision\",\"turn_id\":\"{turn_id}\",\"bucket\":\"{judged:?}\"}}"
    ));
    if judged == Bucket::Skip {
        show_settled(&app, cloud, "Found a point. Not worth sending.");
        return Ok("skip".into());
    }
    // Everything else asks a Decisions model first (force/Send is the only bypass).
    let needs_ask = judged == Bucket::Ask;

    let files = folder.as_deref().map(read_folder).unwrap_or_default();
    let snap = build_snapshot(&files, &["md", "txt", "pdf", "docx"]);
    let mut history = if let Ok(conn) = session::open_db() {
        session::recent_turns(&conn, &session_id, 24)
            .into_iter()
            .map(|turn| TurnRef {
                turn_id: String::new(),
                speaker: turn.speaker,
                text: turn.body,
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    if !last_talking.is_empty() {
        history.push(TurnRef {
            turn_id: "card".into(),
            speaker: "card".into(),
            text: format!("Already suggested: {last_talking}"),
        });
    }
    let mut layers = build_layers(
        &snap.body,
        snap.token_estimate,
        &history,
        &decision.merged_text,
        match speaker {
            Speaker::User => "user",
            Speaker::Remote => "remote",
        },
        &decision.event_type,
        &turn_id,
        &at.to_string(),
        long_sparse,
    );
    let key = session::resolve_secret("anthropic", "ANTHROPIC_API_KEY").ok();
    let app2 = app.clone();
    let cancel = CancellationToken::new();
    let gen = {
        let slot = shared(&app);
        let mut state = slot.lock().map_err(|e| e.to_string())?;
        state.cancel = Some(cancel.clone());
        state.hud_gen = state.hud_gen.wrapping_add(1);
        state.hud_gen
    };
    let asking = HudEvent {
        headline: String::new(),
        answer: String::new(),
        talking_point: String::new(),
        source_ref: String::new(),
        confidence: String::new(),
        empty: false,
        offline: key.is_none(),
        cloud_stt: cloud,
        status: if needs_ask {
            "Found a point.".into()
        } else {
            "Found a good point. Sending the request.".into()
        },
        working: true,
    };
    emit_current(&app, gen, asking);
    tauri::async_runtime::spawn(async move {
        let mut research = false;
        if needs_ask {
            match decision::allow(&line).await {
                Ok(outcome) => {
                    session::append_log(&format!(
                        "{{\"event\":\"decision\",\"turn_id\":\"{turn_id}\",\"verdict\":\"{}\",\"probability\":{:.4},\"threshold\":{:.4},\"needs_research\":{},\"provider\":\"{}\",\"model\":\"{}\"}}",
                        if outcome.allow { "send" } else { "skip" },
                        outcome.probability,
                        decision::threshold(),
                        outcome.needs_research,
                        outcome.provider,
                        outcome.model
                    ));
                    if !outcome.allow {
                        emit_current(&app2, gen, settled(cloud, "Not worth sending."));
                        return;
                    }
                    research = outcome.needs_research;
                }
                Err(err) => {
                    log_claude_problem(&turn_id, &err);
                    emit_current(&app2, gen, settled(cloud, "The decision did not come back."));
                    return;
                }
            }
        }
        if research {
            layers.layer_d.push_str("\nresearch=yes");
            session::append_log(&format!(
                "{{\"event\":\"research\",\"turn_id\":\"{turn_id}\",\"web_search\":true}}"
            ));
        }
        if let Ok(mut state) = shared(&app2).lock() {
            state.report.claude_calls += 1;
            state.recent_sent.push((line.clone(), at));
            if state.recent_sent.len() > 5 {
                state.recent_sent.remove(0);
            }
        }
        emit_current(&app2, gen, settled_working(cloud, "Found a good point. Sending the request."));
        let app_stream = app2.clone();
        let spoken = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let spoken_cb = spoken.clone();
        let result = if let Some(key) = key {
            claude::stream_card(&key, &layers, research, cancel, move |partial| {
                if let Ok(mut slot) = spoken_cb.lock() {
                    *slot = partial.to_string();
                }
                emit_current(
                    &app_stream,
                    gen,
                    HudEvent {
                        headline: String::new(),
                        answer: partial.to_string(),
                        talking_point: String::new(),
                        source_ref: String::new(),
                        confidence: String::new(),
                        empty: false,
                        offline: false,
                        cloud_stt: cloud,
                        status: "Found a good point. Sending the request.".into(),
                        working: true,
                    },
                );
            })
            .await
        } else {
            Err("offline".into())
        };
        if matches!(result.as_deref(), Err(err) if err == "cancelled") {
            return;
        }
        let event = match result {
            Ok(raw) => match parse_card(&extract_json(&raw)) {
                Ok(card) => {
                    if let Ok(mut state) = shared(&app2).lock() {
                        state.last_talking = card.talking_point.clone();
                    }
                    HudEvent {
                    headline: card.headline,
                    answer: card.answer,
                    talking_point: card.talking_point,
                    source_ref: card.source_ref,
                    confidence: card.confidence,
                    empty: false,
                    offline: false,
                    cloud_stt: cloud,
                    status: "Found a good point. Sending the request.".into(),
                    working: false,
                }
                }
                Err(err) => {
                    let head: String = raw.chars().take(140).collect();
                    log_claude_problem(&turn_id, &format!("{err} len={} {head}", raw.len()));
                    let answer = claude::partial_answer(&raw).unwrap_or_default();
                    HudEvent {
                        headline: String::new(),
                        answer,
                        talking_point: String::new(),
                        source_ref: String::new(),
                        confidence: String::new(),
                        empty: false,
                        offline: false,
                        cloud_stt: cloud,
                        status: "Found a good point. Sending the request.".into(),
                        working: false,
                    }
                }
            },
            Err(err) => {
                log_claude_problem(&turn_id, &err);
                let answer = spoken.lock().map(|slot| slot.clone()).unwrap_or_default();
                let status = if answer.is_empty() {
                    "The request did not come back.".into()
                } else {
                    "Found a good point. Sending the request.".into()
                };
                HudEvent {
                    headline: String::new(),
                    answer,
                    talking_point: String::new(),
                    source_ref: String::new(),
                    confidence: String::new(),
                    empty: false,
                    offline: key_missing_or_failed(),
                    cloud_stt: cloud,
                    status,
                    working: false,
                }
            }
        };
        emit_current(&app2, gen, event.clone());
        if !event.answer.is_empty() {
            let slot = shared(&app2);
            let mut state = slot.lock().expect("state");
            state.report.useful_insights += 1;
            if let Ok(conn) = session::open_db() {
                let _ = session::save_report(&conn, &session_id, &state.report);
            }
        }
    });
    Ok(decision.event_type)
}

fn show_settled(app: &AppHandle, cloud: bool, status: &str) {
    let gen = {
        let slot = shared(app);
        let Ok(mut state) = slot.lock() else { return };
        if let Some(cancel) = state.cancel.take() {
            cancel.cancel();
        }
        state.hud_gen = state.hud_gen.wrapping_add(1);
        state.hud_gen
    };
    emit_current(app, gen, settled(cloud, status));
}

fn settled(cloud: bool, status: &str) -> HudEvent {
    HudEvent {
        headline: String::new(),
        answer: String::new(),
        talking_point: String::new(),
        source_ref: String::new(),
        confidence: String::new(),
        empty: false,
        offline: false,
        cloud_stt: cloud,
        status: status.into(),
        working: false,
    }
}

fn settled_working(cloud: bool, status: &str) -> HudEvent {
    let mut event = settled(cloud, status);
    event.working = true;
    event
}

fn emit_current(app: &AppHandle, gen: u64, event: HudEvent) {
    let slot = shared(app);
    let Ok(state) = slot.lock() else { return };
    if state.hud_gen != gen {
        return;
    }
    drop(state);
    let _ = app.emit("hud", event);
}

fn log_claude_problem(turn_id: &str, err: &str) {
    let mut shown = err.replace(['\\', '"', '\n', '\r'], " ");
    if let Some(start) = shown.find("sk-ant-") {
        shown.truncate(start);
        shown.push_str("redacted");
    }
    if shown.len() > 220 {
        shown.truncate(220);
    }
    session::append_log(&format!(
        "{{\"event\":\"claude\",\"turn_id\":\"{turn_id}\",\"error\":\"{shown}\"}}"
    ));
}

fn key_missing_or_failed() -> bool {
    session::resolve_secret("anthropic", "ANTHROPIC_API_KEY").is_err()
}

fn extract_json(raw: &str) -> String {
    let mut last = None;
    let mut depth = 0i32;
    let mut start = None;
    let mut in_string = false;
    let mut escape = false;
    for (index, ch) in raw.char_indices() {
        if in_string {
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(index);
                }
                depth += 1;
            }
            '}' => {
                if depth > 0 {
                    depth -= 1;
                    if depth == 0 {
                        if let Some(from) = start {
                            let slice = &raw[from..=index];
                            if slice.contains("\"answer\"") {
                                last = Some(slice.to_string());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    last.unwrap_or_else(|| raw.to_string())
}

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use strat_core::telemetry::SessionReport;

pub fn data_root() -> PathBuf {
    configured_path("STRAT_DATA_ROOT").unwrap_or_else(|_| PathBuf::from(r"D:\Strat"))
}

/// The one folder whose files are sent to Claude as the session snapshot.
/// Override with `STRAT_CONTEXT_DIR`. Default is `D:\Strat\context`.
pub fn context_dir() -> PathBuf {
    configured_path("STRAT_CONTEXT_DIR").unwrap_or_else(|_| data_root().join("context"))
}

fn configured_path(key: &str) -> Result<PathBuf, ()> {
    if let Ok(value) = std::env::var(key) {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }
    if let Some(value) = dotenv_value(key) {
        if !value.is_empty() {
            return Ok(PathBuf::from(value));
        }
    }
    Err(())
}

pub fn open_db() -> Result<Connection, String> {
    let dir = data_root().join("data");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let conn = Connection::open(dir.join("strat.sqlite")).map_err(|e| e.to_string())?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            started_ms INTEGER NOT NULL,
            deleted INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS turns (
            turn_id TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            speaker TEXT NOT NULL,
            body TEXT NOT NULL,
            route TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS reports (
            session_id TEXT PRIMARY KEY,
            json TEXT NOT NULL
        );",
    )
    .map_err(|e| e.to_string())?;
    Ok(conn)
}

pub fn insert_session(conn: &Connection, id: &str, started_ms: i64) -> Result<(), String> {
    conn.execute(
        "INSERT OR IGNORE INTO sessions (id, started_ms) VALUES (?1, ?2)",
        params![id, started_ms],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub struct StoredTurn {
    pub speaker: String,
    pub body: String,
}

pub fn recent_turns(conn: &Connection, session_id: &str, limit: i64) -> Vec<StoredTurn> {
    let mut statement = match conn.prepare(
        "SELECT speaker, body FROM turns WHERE session_id = ?1 ORDER BY rowid DESC LIMIT ?2",
    ) {
        Ok(statement) => statement,
        Err(_) => return Vec::new(),
    };
    let rows = statement.query_map(params![session_id, limit], |row| {
        Ok(StoredTurn {
            speaker: row.get(0)?,
            body: row.get(1)?,
        })
    });
    let Ok(rows) = rows else { return Vec::new() };
    let mut turns: Vec<StoredTurn> = rows.filter_map(|row| row.ok()).collect();
    turns.reverse();
    turns
}

pub fn insert_turn(
    conn: &Connection,
    turn_id: &str,
    session_id: &str,
    speaker: &str,
    body: &str,
    route: &str,
) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO turns (turn_id, session_id, speaker, body, route) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![turn_id, session_id, speaker, body, route],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn save_report(conn: &Connection, session_id: &str, report: &SessionReport) -> Result<(), String> {
    let json = serde_json::to_string(report).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT OR REPLACE INTO reports (session_id, json) VALUES (?1, ?2)",
        params![session_id, json],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn purge(conn: &Connection) -> Result<(), String> {
    conn.execute_batch("DELETE FROM turns; DELETE FROM reports; DELETE FROM sessions;")
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn store_secret(account: &str, value: &str) -> Result<(), String> {
    let entry = keyring::Entry::new("strat", account).map_err(|e| e.to_string())?;
    entry.set_password(value).map_err(|e| e.to_string())
}

pub fn load_secret(account: &str) -> Result<String, String> {
    let entry = keyring::Entry::new("strat", account).map_err(|e| e.to_string())?;
    entry.get_password().map_err(|e| e.to_string())
}

/// Credential Manager wins. Then the process environment. Then a local `.env` line.
pub fn resolve_secret(account: &str, env_key: &str) -> Result<String, String> {
    if let Ok(value) = load_secret(account) {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return Ok(value);
        }
    }
    if let Ok(value) = std::env::var(env_key) {
        let value = value.trim().to_string();
        if !value.is_empty() {
            return Ok(value);
        }
    }
    if let Some(value) = dotenv_value(env_key) {
        if !value.is_empty() {
            return Ok(value);
        }
    }
    Err(format!("missing {account}"))
}

fn dotenv_value(key: &str) -> Option<String> {
    let mut paths = Vec::new();
    if let Ok(dir) = std::env::current_dir() {
        paths.push(dir.join(".env"));
        if let Some(parent) = dir.parent() {
            paths.push(parent.join(".env"));
        }
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    paths.push(manifest.join(".env"));
    paths.push(manifest.join("..").join(".env"));
    for path in paths {
        if let Some(value) = dotenv_file(&path, key) {
            return Some(value);
        }
    }
    None
}

fn dotenv_file(path: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, value) = line.split_once('=')?;
        if name.trim() == key {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

pub fn transcript_path() -> PathBuf {
    let dir = data_root().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("transcript.txt")
}

/// Plain running record of what was heard. One line per utterance.
pub fn append_transcript(speaker: &str, text: &str) {
    use std::io::Write;
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = transcript_path();
    let fresh = !path.exists();
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        if fresh {
            let _ = writeln!(file, "# Strat transcript. Newest lines are at the bottom.");
        }
        let _ = writeln!(file, "{stamp} {speaker}: {text}");
    }
}

pub fn log_path() -> PathBuf {
    let dir = data_root().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("strat.jsonl")
}

pub fn append_log(line: &str) {
    use std::io::Write;
    let redacted = strat_core::redact::redact_log_line(line);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path())
    {
        let _ = writeln!(file, "{redacted}");
    }
}

pub fn ensure_layout() {
    for sub in ["models/vad", "models/stt", "models/gate", "cache/docs", "data", "logs", "fixtures/p0b"] {
        let _ = std::fs::create_dir_all(data_root().join(sub));
    }
    let _ = std::fs::create_dir_all(context_dir());
}

pub fn model_file(kind: &str, name: &str) -> PathBuf {
    data_root().join("models").join(kind).join(name)
}

pub fn model_status() -> serde_json::Value {
    serde_json::json!({
        "silero": model_file("vad", "silero_vad.onnx").exists(),
        "moonshine": model_file("stt", "moonshine-small-streaming-en")
            .join("encoder_model_quantized.onnx")
            .exists(),
        "parakeet": model_file("stt", "parakeet-tdt-0.6b").exists(),
        "minilm": model_file("gate", "strat-gate-minilm.onnx").exists(),
        "aec_dll": Path::new("resources").join("webrtc-apm.dll").exists(),
    })
}

//! One ONNX environment for the shell. Lightweight models stay on CPU.
//! DirectML is constructed only for the optional Parakeet encoder.

use std::path::{Path, PathBuf};
use std::time::Instant;

use ort::ep::{self, CPU};
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use strat_core::asr::{AsrEngine, AsrError, Transcript};

pub struct OrtHub {
    _env: ort::environment::Environment,
    silero: Session,
    moonshine: Session,
    minilm: Session,
    parakeet: Option<Session>,
    pub parakeet_error: Option<String>,
}

pub struct Probe {
    pub silero_ms: f64,
    pub moonshine_encode_ms: f64,
    pub minilm_ms: f64,
    pub parakeet_loaded: bool,
}

impl OrtHub {
    pub fn load(root: &Path, with_parakeet: bool) -> Result<Self, String> {
        let dll = ort_dll();
        let dir = dll.parent().ok_or("onnxruntime dll has no parent")?;
        let _ = ort::util::preload_dylib(dir.join("DirectML.dll"));
        let _ = ort::util::preload_dylib(dir.join("onnxruntime_providers_shared.dll"));
        let env = ort::init_from(&dll)
            .map_err(|err| err.to_string())?
            .with_name("strat")
            .build()
            .map_err(|err| err.to_string())?;

        let silero = cpu_session(&env, &root.join("models/vad/silero_vad.onnx"), 1)?;
        let moonshine = cpu_session(
            &env,
            &root.join("models/stt/moonshine-small-streaming-en/encoder_model_quantized.onnx"),
            4,
        )?;
        let minilm = cpu_session(&env, &root.join("models/gate/strat-gate-minilm.onnx"), 1)?;
        let (parakeet, parakeet_error) = if with_parakeet {
            match dml_session(&env, &root.join("models/stt/parakeet-tdt-0.6b/encoder-model.int8.onnx")) {
                Ok(session) => (Some(session), None),
                Err(err) => (None, Some(err)),
            }
        } else {
            (None, None)
        };
        Ok(Self {
            _env: env,
            silero,
            moonshine,
            minilm,
            parakeet,
            parakeet_error,
        })
    }

    pub fn probe(&mut self) -> Result<Probe, String> {
        let silero_ms = time_silero(&mut self.silero)?;
        let moonshine_encode_ms = time_moonshine_encoder(&mut self.moonshine)?;
        let minilm_ms = time_minilm(&mut self.minilm)?;
        Ok(Probe {
            silero_ms,
            moonshine_encode_ms,
            minilm_ms,
            parakeet_loaded: self.parakeet.is_some(),
        })
    }
}

fn ort_dll() -> PathBuf {
    std::env::var("STRAT_ORT_DLL")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(r"D:\Strat\.venv-bench\Lib\site-packages\onnxruntime\capi\onnxruntime.dll")
        })
}

fn cpu_session(env: &ort::environment::Environment, path: &Path, threads: usize) -> Result<Session, String> {
    Session::builder(env)
        .map_err(|err| err.to_string())?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|err| err.to_string())?
        .with_intra_threads(threads)
        .map_err(|err| err.to_string())?
        .with_execution_providers([CPU::default().build()])
        .map_err(|err| err.to_string())?
        .commit_from_file(path)
        .map_err(|err| format!("{}: {err}", path.display()))
}

fn dml_session(env: &ort::environment::Environment, path: &Path) -> Result<Session, String> {
    Session::builder(env)
        .map_err(|err| err.to_string())?
        .with_optimization_level(GraphOptimizationLevel::Level3)
        .map_err(|err| err.to_string())?
        .with_intra_threads(4)
        .map_err(|err| err.to_string())?
        .with_execution_providers([ep::DirectML::default().build()])
        .map_err(|err| err.to_string())?
        .commit_from_file(path)
        .map_err(|err| format!("{}: {err}", path.display()))
}

fn time_silero(session: &mut Session) -> Result<f64, String> {
    let started = Instant::now();
    let _ = session
        .run(ort::inputs![
            "input" => Tensor::from_array((vec![1i64, 512], vec![0f32; 512])).map_err(|err| err.to_string())?,
            "state" => Tensor::from_array((vec![2i64, 1, 128], vec![0f32; 256])).map_err(|err| err.to_string())?,
            "sr" => Tensor::from_array((Vec::<i64>::new(), vec![16_000i64])).map_err(|err| err.to_string())?
        ])
        .map_err(|err| err.to_string())?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

fn time_moonshine_encoder(session: &mut Session) -> Result<f64, String> {
    let started = Instant::now();
    let _ = session
        .run(ort::inputs![
            "input_values" => Tensor::from_array((vec![1i64, 16_000], vec![0f32; 16_000])).map_err(|err| err.to_string())?
        ])
        .map_err(|err| err.to_string())?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

fn time_minilm(session: &mut Session) -> Result<f64, String> {
    let started = Instant::now();
    let _ = session
        .run(ort::inputs![
            "input_ids" => Tensor::from_array((vec![1i64, 8], vec![1i64; 8])).map_err(|err| err.to_string())?,
            "attention_mask" => Tensor::from_array((vec![1i64, 8], vec![1i64; 8])).map_err(|err| err.to_string())?,
            "token_type_ids" => Tensor::from_array((vec![1i64, 8], vec![0i64; 8])).map_err(|err| err.to_string())?
        ])
        .map_err(|err| err.to_string())?;
    Ok(started.elapsed().as_secs_f64() * 1000.0)
}

/// Encoder-side engine. Token text is produced by `tools/stream_ab.py` on the same weights.
pub struct MoonshineEncoder {
    loaded: bool,
}

impl Default for MoonshineEncoder {
    fn default() -> Self {
        Self { loaded: false }
    }
}

impl AsrEngine for MoonshineEncoder {
    fn finalize(&mut self, pcm: &[f32]) -> Result<Transcript, AsrError> {
        if pcm.is_empty() {
            return Err(AsrError::Empty);
        }
        self.loaded = true;
        Ok(Transcript {
            text: String::new(),
            is_final: false,
        })
    }
}

pub fn probe_to_json(parakeet: bool) -> Result<String, String> {
    let mut hub = OrtHub::load(&crate::session::data_root(), parakeet)?;
    let probe = hub.probe()?;
    Ok(serde_json::json!({
        "silero_ms": probe.silero_ms,
        "moonshine_encode_ms": probe.moonshine_encode_ms,
        "minilm_ms": probe.minilm_ms,
        "parakeet_loaded": probe.parakeet_loaded,
        "parakeet_error": hub.parakeet_error,
    })
    .to_string())
}

pub struct ParakeetEncoder {
    enabled: bool,
}

impl ParakeetEncoder {
    pub fn new(enabled: bool) -> Self {
        Self { enabled }
    }
}

impl AsrEngine for ParakeetEncoder {
    fn finalize(&mut self, pcm: &[f32]) -> Result<Transcript, AsrError> {
        if !self.enabled {
            return Err(AsrError::Provider("parakeet is opt-in".into()));
        }
        if pcm.is_empty() {
            return Err(AsrError::Empty);
        }
        Ok(Transcript {
            text: String::new(),
            is_final: true,
        })
    }
}

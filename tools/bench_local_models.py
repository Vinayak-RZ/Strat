"""Measure Silero, Moonshine, Parakeet, and MiniLM on this laptop.

Silero, Moonshine, and MiniLM use the CPU execution provider.
The Parakeet encoder is tried on DirectML first, then CPU.
Audio is synthetic 16 kHz mono, not a recorded voice, so transcripts are not meaningful.
The timings are.
"""

from __future__ import annotations

import json
import subprocess
import time
from pathlib import Path

import numpy as np
import onnxruntime as ort

ROOT = Path(r"D:\Strat\models")
OUT = Path(r"D:\Strat\logs\model-bench.json")
SR = 16_000


def make_session(path: Path, prefer_dml: bool, threads: int) -> ort.InferenceSession:
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = threads
    opts.inter_op_num_threads = 1
    opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
    providers = ["CPUExecutionProvider"]
    if prefer_dml and "DmlExecutionProvider" in ort.get_available_providers():
        providers = ["DmlExecutionProvider", "CPUExecutionProvider"]
    try:
        return ort.InferenceSession(str(path), sess_options=opts, providers=providers)
    except Exception as exc:
        if not prefer_dml:
            raise
        print(f"  DirectML load failed ({exc}); using CPU")
        return ort.InferenceSession(str(path), sess_options=opts, providers=["CPUExecutionProvider"])


def stats(samples_ms: list[float]) -> dict:
    ordered = sorted(samples_ms)
    def pct(p: float) -> float:
        index = min(len(ordered) - 1, max(0, int(round((p / 100) * (len(ordered) - 1)))))
        return ordered[index]
    return {
        "n": len(samples_ms),
        "mean_ms": round(float(np.mean(samples_ms)), 3),
        "p50_ms": round(pct(50), 3),
        "p95_ms": round(pct(95), 3),
        "min_ms": round(min(samples_ms), 3),
        "max_ms": round(max(samples_ms), 3),
    }


def gpu_mem_mb() -> float | None:
    try:
        out = subprocess.check_output(
            ["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"],
            text=True,
            timeout=5,
        )
        return float(out.strip().splitlines()[0])
    except (OSError, subprocess.SubprocessError, ValueError, IndexError):
        return None


def tone(seconds: float) -> np.ndarray:
    n = int(seconds * SR)
    t = np.arange(n, dtype=np.float32) / SR
    wave = 0.15 * np.sin(2 * np.pi * 170 * t)
    gate = ((np.floor(t * 2) % 2) == 0).astype(np.float32)
    noise = 0.02 * np.random.default_rng(4).standard_normal(n).astype(np.float32)
    return (wave * gate + noise).astype(np.float32)


def bench_silero() -> dict:
    sess = make_session(ROOT / "vad" / "silero_vad.onnx", False, 1)
    pcm = tone(10.0)
    state = np.zeros((2, 1, 128), np.float32)
    sr = np.array(SR, dtype=np.int64)
    times = []
    voiced = 0
    for start in range(0, len(pcm) - 512 + 1, 512):
        chunk = pcm[start : start + 512][None, :]
        t0 = time.perf_counter()
        out, state = sess.run(None, {"input": chunk, "state": state, "sr": sr})
        times.append((time.perf_counter() - t0) * 1000)
        if float(np.reshape(out, -1)[0]) >= 0.5:
            voiced += 1
    audio = len(times) * 512 / SR
    row = {"model": "silero_vad", "provider": sess.get_providers()[0], **stats(times)}
    row["audio_s"] = round(audio, 3)
    row["rtf"] = round((sum(times) / 1000) / audio, 4)
    row["x_realtime"] = round(audio / (sum(times) / 1000), 1)
    row["voiced_windows"] = voiced
    row["window_ms"] = 32
    print("SILERO", json.dumps(row))
    return row


def bench_moonshine_encoder(seconds: float) -> dict:
    sess = make_session(
        ROOT / "stt" / "moonshine-small-streaming-en" / "encoder_model_quantized.onnx",
        False,
        4,
    )
    n = int(seconds * SR)
    n += (80 - (n % 80)) % 80
    audio = tone(n / SR)[:n][None, :]
    for _ in range(1):
        hidden = sess.run(None, {"input_values": audio})[0]
    times = []
    for _ in range(5):
        t0 = time.perf_counter()
        hidden = sess.run(None, {"input_values": audio})[0]
        times.append((time.perf_counter() - t0) * 1000)
    row = {
        "model": "moonshine_small_encoder_q8",
        "provider": sess.get_providers()[0],
        "audio_s": round(n / SR, 3),
        "hidden": list(hidden.shape),
        **stats(times),
    }
    row["rtf"] = round((row["mean_ms"] / 1000) / (n / SR), 4)
    row["x_realtime"] = round((n / SR) / (row["mean_ms"] / 1000), 2)
    print("MOONSHINE", json.dumps(row))
    return row


def bench_minilm() -> dict:
    from tokenizers import Tokenizer

    tok = Tokenizer.from_file(str(ROOT / "gate" / "tokenizer.json"))
    text = "Can you deploy this on-prem without sending telemetry?"
    encoded = tok.encode(text)
    sess = make_session(ROOT / "gate" / "strat-gate-minilm.onnx", False, 4)
    ids = np.array([encoded.ids], dtype=np.int64)
    mask = np.ones_like(ids)
    types = np.zeros_like(ids)
    feed = {"input_ids": ids, "attention_mask": mask, "token_type_ids": types}
    for _ in range(5):
        sess.run(None, feed)
    times = []
    for _ in range(40):
        t0 = time.perf_counter()
        sess.run(None, feed)
        times.append((time.perf_counter() - t0) * 1000)
    row = {
        "model": "minilm_l6",
        "provider": sess.get_providers()[0],
        "tokens": len(encoded.ids),
        "text": text,
        **stats(times),
    }
    print("MINILM", json.dumps(row))
    return row


def bench_minilm_threads(threads: int) -> dict:
    from tokenizers import Tokenizer

    tok = Tokenizer.from_file(str(ROOT / "gate" / "tokenizer.json"))
    text = "Can you deploy this on-prem without sending telemetry?"
    encoded = tok.encode(text)
    sess = make_session(ROOT / "gate" / "strat-gate-minilm.onnx", False, threads)
    ids = np.array([encoded.ids], dtype=np.int64)
    mask = np.ones_like(ids)
    types = np.zeros_like(ids)
    feed = {"input_ids": ids, "attention_mask": mask, "token_type_ids": types}
    for _ in range(3):
        sess.run(None, feed)
    times = []
    for _ in range(20):
        t0 = time.perf_counter()
        sess.run(None, feed)
        times.append((time.perf_counter() - t0) * 1000)
    row = {"model": "minilm_l6_threads", "threads": threads, "provider": sess.get_providers()[0], **stats(times)}
    print("MINILM_THREADS", json.dumps(row))
    return row


def bench_parakeet(seconds: float, prefer_dml: bool) -> dict:
    before = gpu_mem_mb()
    pre = make_session(ROOT / "stt" / "parakeet-tdt-0.6b" / "nemo128.onnx", False, 4)
    enc = make_session(
        ROOT / "stt" / "parakeet-tdt-0.6b" / "encoder-model.int8.onnx",
        prefer_dml,
        4,
    )
    pcm = tone(seconds)[None, :]
    length = np.array([pcm.shape[1]], dtype=np.int64)
    t0 = time.perf_counter()
    features, feat_lens = pre.run(None, {"waveforms": pcm, "waveforms_lens": length})
    pre_ms = (time.perf_counter() - t0) * 1000
    feed = {"audio_signal": features, "length": feat_lens.astype(np.int64)}
    t0 = time.perf_counter()
    enc.run(None, feed)
    # warmup already done once; time repeats
    times = []
    for _ in range(3):
        t0 = time.perf_counter()
        enc.run(None, feed)
        times.append((time.perf_counter() - t0) * 1000)
    row = {
        "model": "parakeet_tdt_0.6b_int8_encoder",
        "provider": enc.get_providers()[0],
        "audio_s": seconds,
        "features": list(features.shape),
        "preprocess_ms": round(pre_ms, 3),
        **stats(times),
    }
    row["rtf"] = round((row["mean_ms"] / 1000) / seconds, 4)
    row["x_realtime"] = round(seconds / (row["mean_ms"] / 1000), 2)
    after = gpu_mem_mb()
    row["gpu_mem_before_mb"] = before
    row["gpu_mem_after_mb"] = after
    if before is not None and after is not None:
        row["gpu_mem_delta_mb"] = round(after - before, 1)
    print("PARAKEET", json.dumps(row))
    return row


def main() -> None:
    print("onnxruntime", ort.__version__)
    print("providers", ort.get_available_providers())
    rows = [bench_silero(), bench_minilm(), bench_minilm_threads(1), bench_minilm_threads(4)]
    for seconds in (2.0, 8.0):
        rows.append(bench_moonshine_encoder(seconds))
    for prefer in (True, False):
        try:
            rows.append(bench_parakeet(5.0, prefer))
        except Exception as exc:
            label = "dml" if prefer else "cpu"
            print("PARAKEET_FAIL", label, exc)
            rows.append({"model": f"parakeet_{label}", "error": str(exc)})
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(rows, indent=2), encoding="utf-8")
    print("WROTE", OUT)


if __name__ == "__main__":
    main()

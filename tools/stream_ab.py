"""Pipeline Moonshine during the clip and compare a Parakeet encoder pass.

Post-endpoint time is compute that is still running when trailing silence ends.
A pass that finishes while the person is still talking reports 0 ms.
"""

from __future__ import annotations

import json
import sys
import time
import wave
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

from bench_local_models import gpu_mem_mb

FIXTURES = Path(r"D:\Strat\fixtures\p1")
MODELS = Path(r"D:\Strat\models")
SR = 16_000
BOS = 1
EOS = 2
TRAIL_MS = 500


def load_wav(path: Path) -> np.ndarray:
    with wave.open(str(path)) as handle:
        rate = handle.getframerate()
        raw = handle.readframes(handle.getnframes())
        pcm = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
        if handle.getnchannels() > 1:
            pcm = pcm.reshape(-1, handle.getnchannels()).mean(axis=1)
    if rate != SR:
        out_len = int(len(pcm) * SR / rate)
        pos = np.arange(out_len) * (rate / SR)
        i0 = np.floor(pos).astype(np.int64)
        i1 = np.minimum(i0 + 1, len(pcm) - 1)
        frac = (pos - i0).astype(np.float32)
        pcm = pcm[i0] * (1 - frac) + pcm[i1] * frac
    return pcm.astype(np.float32)


def pad80(audio: np.ndarray) -> np.ndarray:
    pad = (80 - (len(audio) % 80)) % 80
    if pad:
        audio = np.pad(audio, (0, pad))
    return audio.astype(np.float32)


def decode(hidden: np.ndarray, decoder, tokenizer: Tokenizer) -> tuple[str, float]:
    frames = hidden.shape[1]
    encoder_cache: dict[str, np.ndarray] = {}
    decoder_cache: dict[str, np.ndarray] = {}
    token = BOS
    pieces = [BOS]
    input_names = [item.name for item in decoder.get_inputs()]
    output_names = [item.name for item in decoder.get_outputs()]
    use_cache = False
    t0 = time.perf_counter()
    for _ in range(32):
        feed: dict[str, np.ndarray] = {
            "input_ids": np.array([[token]], dtype=np.int64),
            "encoder_hidden_states": hidden,
            "use_cache_branch": np.array([use_cache], dtype=bool),
        }
        for name in input_names:
            if name in feed:
                continue
            if "encoder" in name:
                feed[name] = encoder_cache.get(name, np.zeros((1, 8, frames, 64), np.float32))
            else:
                feed[name] = decoder_cache.get(name, np.zeros((1, 8, 0, 64), np.float32))
        outputs = decoder.run(None, feed)
        nxt = int(outputs[0][0, -1].argmax())
        pieces.append(nxt)
        for name, value in zip(output_names[1:], outputs[1:]):
            key = name.replace("present.", "past_key_values.")
            if "encoder" in key:
                if key not in encoder_cache and value.shape[0] != 0:
                    encoder_cache[key] = value
            else:
                decoder_cache[key] = value
        if nxt == EOS:
            break
        token = nxt
        use_cache = True
    text = tokenizer.decode(pieces, skip_special_tokens=True).strip()
    return text, (time.perf_counter() - t0) * 1000


def oneshot(path: Path, encoder, decoder, tokenizer: Tokenizer) -> dict:
    """One encode+decode, started when speech starts. Leftover work after silence is the HUD wait."""
    pcm = load_wav(path)
    speech_ms = len(pcm) / SR * 1000
    values = pad80(pcm)[None, :]
    t0 = time.perf_counter()
    hidden = encoder.run(None, {"input_values": values})[0]
    encode_ms = (time.perf_counter() - t0) * 1000
    text, dec_ms = decode(hidden, decoder, tokenizer)
    compute_ms = encode_ms + dec_ms
    return {
        "file": path.name,
        "mode": "oneshot_overlapped",
        "speech_ms": round(speech_ms, 1),
        "encode_ms": round(encode_ms, 1),
        "decode_ms": round(dec_ms, 1),
        "compute_ms": round(compute_ms, 1),
        "post_endpoint_ms": round(max(0.0, compute_ms - (speech_ms + TRAIL_MS)), 1),
        "transcript": text,
        "rtf": round(compute_ms / max(speech_ms, 1), 3),
    }


def pipeline(path: Path, encoder, decoder, tokenizer: Tokenizer) -> dict:
    pcm = load_wav(path)
    speech_ms = len(pcm) / SR * 1000
    chunk = int(0.8 * SR)
    cursor = 0
    compute_ms = 0.0
    text = ""
    overflow_ms = 0.0
    audio_cursor_ms = 0.0
    while cursor < len(pcm):
        cursor = min(len(pcm), cursor + chunk)
        audio_cursor_ms = cursor / SR * 1000
        values = pad80(pcm[:cursor])[None, :]
        t0 = time.perf_counter()
        hidden = encoder.run(None, {"input_values": values})[0]
        text, dec_ms = decode(hidden, decoder, tokenizer)
        step = (time.perf_counter() - t0) * 1000
        compute_ms += step
        if compute_ms > audio_cursor_ms:
            overflow_ms = compute_ms - audio_cursor_ms
    post = max(0.0, compute_ms - (speech_ms + TRAIL_MS))
    return {
        "file": path.name,
        "speech_ms": round(speech_ms, 1),
        "compute_ms": round(compute_ms, 1),
        "post_endpoint_ms": round(post, 1),
        "lag_at_last_chunk_ms": round(overflow_ms, 1),
        "transcript": text,
        "rtf": round(compute_ms / max(speech_ms, 1), 3),
    }


def parakeet_encoder(path: Path) -> dict:
    pcm = load_wav(path)[None, :]
    before = gpu_mem_mb()
    opts = ort.SessionOptions()
    opts.intra_op_num_threads = 4
    providers = ["DmlExecutionProvider", "CPUExecutionProvider"]
    pre = ort.InferenceSession(str(MODELS / "stt" / "parakeet-tdt-0.6b" / "nemo128.onnx"), providers=["CPUExecutionProvider"])
    enc = ort.InferenceSession(
        str(MODELS / "stt" / "parakeet-tdt-0.6b" / "encoder-model.int8.onnx"),
        sess_options=opts,
        providers=providers,
    )
    length = np.array([pcm.shape[1]], dtype=np.int64)
    t0 = time.perf_counter()
    features, feat_lens = pre.run(None, {"waveforms": pcm, "waveforms_lens": length})
    enc.run(None, {"audio_signal": features, "length": feat_lens.astype(np.int64)})
    t1 = time.perf_counter()
    enc.run(None, {"audio_signal": features, "length": feat_lens.astype(np.int64)})
    t2 = time.perf_counter()
    after = gpu_mem_mb()
    audio_s = pcm.shape[1] / SR
    hot_ms = (t2 - t1) * 1000
    return {
        "file": path.name,
        "provider": enc.get_providers()[0],
        "audio_s": round(audio_s, 3),
        "first_ms": round((t1 - t0) * 1000, 1),
        "hot_ms": round(hot_ms, 1),
        "rtf": round((hot_ms / 1000) / audio_s, 3),
        "gpu_mem_before_mb": before,
        "gpu_mem_after_mb": after,
        "gpu_mem_delta_mb": None if before is None or after is None else round(after - before, 1),
    }


def main() -> None:
    oneshot_only = "--oneshot" in sys.argv
    encoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "encoder_model_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    decoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "decoder_model_merged_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    tokenizer = Tokenizer.from_file(str(MODELS / "stt" / "moonshine-small-streaming-en" / "tokenizer.json"))
    clips = ["sales-short.wav", "objections.wav", "filler.wav", "fact-correction.wav"]
    rows = []
    for name in clips:
        if not oneshot_only:
            piped = pipeline(FIXTURES / name, encoder, decoder, tokenizer)
            print("MOONSHINE_CHUNKED", json.dumps(piped))
            rows.append({"engine": "moonshine_chunked", **piped})
        once = oneshot(FIXTURES / name, encoder, decoder, tokenizer)
        print("MOONSHINE_ONESHOT", json.dumps(once))
        rows.append({"engine": "moonshine_oneshot", **once})
    if oneshot_only:
        out = Path(r"D:\Strat\logs\stream-oneshot.json")
        out.write_text(json.dumps(rows, indent=2), encoding="utf-8")
        print("WROTE", out)
        return
    for name in ("sales-short.wav", "technical-excerpt.wav"):
        row = parakeet_encoder(FIXTURES / name)
        print("PARAKEET", json.dumps(row))
        rows.append({"engine": "parakeet_encoder", **row})
    out = Path(r"D:\Strat\logs\stream-ab.json")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(rows, indent=2), encoding="utf-8")
    print("WROTE", out)


if __name__ == "__main__":
    main()

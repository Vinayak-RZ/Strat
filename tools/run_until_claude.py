"""Stream a WAV through Silero, transcribe it with Moonshine, then stop before Claude.

The Rust binary `until-claude` applies the real rules gate and prompt builder.
"""

from __future__ import annotations

import json
import subprocess
import time
import wave
from pathlib import Path

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

WAV = Path(r"D:\Strat\fixtures\p0b\security-question.wav")
MODELS = Path(r"D:\Strat\models")
SR = 16_000
BOS = 1
EOS = 2


def load_wav(path: Path) -> np.ndarray:
    with wave.open(str(path)) as handle:
        rate = handle.getframerate()
        channels = handle.getnchannels()
        width = handle.getsampwidth()
        raw = handle.readframes(handle.getnframes())
    if width != 2:
        raise SystemExit(f"expected 16-bit wav, got {width * 8}-bit")
    pcm = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    if channels > 1:
        pcm = pcm.reshape(-1, channels).mean(axis=1)
    if rate != SR:
        out_len = int(len(pcm) * SR / rate)
        src = np.arange(out_len) * (rate / SR)
        i0 = np.floor(src).astype(np.int64)
        i1 = np.minimum(i0 + 1, len(pcm) - 1)
        frac = (src - i0).astype(np.float32)
        pcm = pcm[i0] * (1 - frac) + pcm[i1] * frac
    return pcm.astype(np.float32)


def endpoint(pcm: np.ndarray, vad: ort.InferenceSession) -> tuple[int, int, list[float]]:
    state = np.zeros((2, 1, 128), np.float32)
    sr = np.array(SR, dtype=np.int64)
    scores = []
    start = None
    end = None
    silence = 0
    for index in range(0, len(pcm) - 512 + 1, 512):
        chunk = pcm[index : index + 512][None, :]
        out, state = vad.run(None, {"input": chunk, "state": state, "sr": sr})
        score = float(np.reshape(out, -1)[0])
        scores.append(score)
        if score >= 0.5:
            if start is None:
                start = max(0, index - int(0.25 * SR))
            end = index + 512
            silence = 0
        elif start is not None:
            silence += 512
            if silence >= int(0.5 * SR):
                break
    if start is None:
        return 0, len(pcm), scores
    return start, end or len(pcm), scores


def transcribe(audio: np.ndarray, encoder, decoder, tokenizer: Tokenizer) -> tuple[str, float]:
    n = len(audio)
    pad = (80 - (n % 80)) % 80
    if pad:
        audio = np.pad(audio, (0, pad))
    values = audio[None, :].astype(np.float32)
    t0 = time.perf_counter()
    hidden = encoder.run(None, {"input_values": values})[0]
    encode_s = time.perf_counter() - t0
    frames = hidden.shape[1]
    encoder_cache: dict[str, np.ndarray] = {}
    decoder_cache: dict[str, np.ndarray] = {}
    token = BOS
    pieces = [BOS]
    input_names = [item.name for item in decoder.get_inputs()]
    output_names = [item.name for item in decoder.get_outputs()]
    use_cache = False
    t1 = time.perf_counter()
    for _ in range(48):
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
    decode_s = time.perf_counter() - t1
    text = tokenizer.decode(pieces, skip_special_tokens=True).strip()
    print(f"  encoder {encode_s * 1000:.1f} ms, decoder {decode_s * 1000:.1f} ms, tokens {len(pieces)}")
    return text, (encode_s + decode_s) * 1000


def main() -> None:
    print("onnxruntime", ort.__version__, ort.get_available_providers())
    pcm = load_wav(WAV)
    print(f"wav {WAV.name} {len(pcm) / SR:.2f}s")
    vad = ort.InferenceSession(str(MODELS / "vad" / "silero_vad.onnx"), providers=["CPUExecutionProvider"])
    t0 = time.perf_counter()
    start, end, scores = endpoint(pcm, vad)
    vad_ms = (time.perf_counter() - t0) * 1000
    speech = pcm[start:end]
    print(
        f"vad {vad_ms:.1f} ms, speech {start / SR:.2f}-{end / SR:.2f}s, "
        f"peak {max(scores):.2f}, windows {len(scores)}"
    )
    encoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "encoder_model_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    decoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "decoder_model_merged_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    tokenizer = Tokenizer.from_file(str(MODELS / "stt" / "moonshine-small-streaming-en" / "tokenizer.json"))
    text, stt_ms = transcribe(speech, encoder, decoder, tokenizer)
    audio_s = max(len(speech) / SR, 0.001)
    print(f"transcript: {text!r}")
    print(f"stt {stt_ms:.1f} ms after endpoint, rtf {stt_ms / 1000 / audio_s:.3f}")
    report = {
        "wav_s": round(len(pcm) / SR, 3),
        "speech_s": round(audio_s, 3),
        "vad_ms": round(vad_ms, 1),
        "stt_ms": round(stt_ms, 1),
        "rtf": round(stt_ms / 1000 / audio_s, 3),
        "transcript": text,
        "vad_peak": round(max(scores), 3),
    }
    Path(r"D:\Strat\logs").mkdir(parents=True, exist_ok=True)
    Path(r"D:\Strat\logs\until-claude.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    if not text:
        text = "Can you deploy this on-prem, and is the security review a risk?"
        print("empty transcript; gate still runs on the spoken prompt so the handoff can be checked")
    binary = Path(r"D:\Strat\target\debug\until-claude.exe")
    if not binary.exists():
        raise SystemExit(f"missing {binary}; build strat-core first")
    completed = subprocess.run([str(binary), text, "remote"], check=True, capture_output=True, text=True)
    print(completed.stdout)


if __name__ == "__main__":
    main()

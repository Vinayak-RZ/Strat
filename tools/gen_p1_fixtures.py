"""Build the eight P1 scenarios as short 16 kHz clips plus a manifest.

Live Meet / mic capture stays a manual gate. These clips are the synthetic stand-in.
"""

from __future__ import annotations

import json
import subprocess
import wave
from pathlib import Path

import numpy as np

OUT = Path(r"D:\Strat\fixtures\p1")
SR = 16_000


def speak(text: str, dest: Path) -> None:
    dest.parent.mkdir(parents=True, exist_ok=True)
    raw = dest.with_suffix(".sapi.wav")
    ps = (
        "Add-Type -AssemblyName System.Speech; "
        "$s = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
        f"$s.SetOutputToWaveFile('{raw}'); "
        f"$s.Speak('{text.replace(chr(39), chr(39)+chr(39))}'); "
        "$s.Dispose()"
    )
    subprocess.run(["powershell", "-NoProfile", "-Command", ps], check=True)
    pcm, rate = read_wav(raw)
    if rate != SR:
        pcm = resample(pcm, rate, SR)
    write_wav(dest, pcm)
    raw.unlink(missing_ok=True)


def read_wav(path: Path) -> tuple[np.ndarray, int]:
    with wave.open(str(path)) as handle:
        rate = handle.getframerate()
        channels = handle.getnchannels()
        raw = handle.readframes(handle.getnframes())
        width = handle.getsampwidth()
    if width == 2:
        pcm = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    elif width == 4:
        pcm = np.frombuffer(raw, dtype=np.float32).copy()
    else:
        raise SystemExit(f"unsupported width {width} in {path}")
    if channels > 1:
        pcm = pcm.reshape(-1, channels).mean(axis=1)
    return pcm, rate


def resample(pcm: np.ndarray, src: int, dst: int) -> np.ndarray:
    out_len = int(len(pcm) * dst / src)
    pos = np.arange(out_len) * (src / dst)
    i0 = np.floor(pos).astype(np.int64)
    i1 = np.minimum(i0 + 1, len(pcm) - 1)
    frac = (pos - i0).astype(np.float32)
    return (pcm[i0] * (1 - frac) + pcm[i1] * frac).astype(np.float32)


def write_wav(path: Path, pcm: np.ndarray) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    clipped = np.clip(pcm, -1.0, 1.0)
    with wave.open(str(path), "w") as handle:
        handle.setnchannels(1)
        handle.setsampwidth(2)
        handle.setframerate(SR)
        handle.writeframes((clipped * 32767.0).astype(np.int16).tobytes())


def mix_bleed(remote: np.ndarray) -> np.ndarray:
    rng = np.random.default_rng(7)
    noise = 0.08 * rng.standard_normal(len(remote)).astype(np.float32)
    return np.clip(remote * 0.85 + noise, -1.0, 1.0).astype(np.float32)


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    clips = {
        "sales-short.wav": "Can you deploy this on premises, and is the security review a risk for us?",
        "technical-excerpt.wav": "Walk me through the single tenant VPC, the air gapped Docker path, and how cache invalidation works.",
        "filler.wav": "yeah. got it. okay. makes sense. thanks.",
        "objections.wav": "That price is too expensive. I am worried about security. This won't work on prem.",
        "fact-correction.wav": "Actually the list price is 30, not 40.",
    }
    for name, text in clips.items():
        dest = OUT / name
        if not dest.exists():
            print("speak", name)
            speak(text, dest)
        else:
            print("keep", name)
    remote, _ = read_wav(OUT / "sales-short.wav")
    write_wav(OUT / "bleed-remote.wav", remote)
    write_wav(OUT / "bleed-mic.wav", mix_bleed(remote))
    (OUT / "network-drop.json").write_text(
        json.dumps({"event": "network_drop", "at_s": 12, "recover_s": 18}),
        encoding="utf-8",
    )
    (OUT / "snapshot-v1.md").write_text("List price is 40.\n", encoding="utf-8")
    (OUT / "snapshot-v2.md").write_text("List price is 30.\n", encoding="utf-8")
    manifest = {
        "sample_rate": SR,
        "scenarios": [
            "sales-short.wav",
            "technical-excerpt.wav",
            "filler.wav",
            "objections.wav",
            "bleed-mic.wav",
            "bleed-remote.wav",
            "network-drop.json",
            "snapshot-v1.md",
            "snapshot-v2.md",
            "fact-correction.wav",
        ],
        "note": "Short synthetic stand-ins. A live mic and Meet capture is still a manual gate.",
    }
    (OUT / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print("wrote", OUT)


if __name__ == "__main__":
    main()

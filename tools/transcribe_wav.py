"""Print one Moonshine transcript for a 16 kHz wav. Used by the HUD mic button."""

from __future__ import annotations

import sys
from pathlib import Path

import onnxruntime as ort
from tokenizers import Tokenizer

from stream_ab import MODELS, decode, load_wav, pad80


def main() -> None:
    if len(sys.argv) < 2:
        raise SystemExit("usage: transcribe_wav.py <file.wav>")
    pcm = load_wav(Path(sys.argv[1]))
    if len(pcm) < 16_000:
        raise SystemExit("audio shorter than one second")
    encoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "encoder_model_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    decoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "decoder_model_merged_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    tokenizer = Tokenizer.from_file(str(MODELS / "stt" / "moonshine-small-streaming-en" / "tokenizer.json"))
    hidden = encoder.run(None, {"input_values": pad80(pcm)[None, :]})[0]
    text, _decode_ms = decode(hidden, decoder, tokenizer)
    print(text)


if __name__ == "__main__":
    main()

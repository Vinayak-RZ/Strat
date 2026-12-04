"""Print one Moonshine transcript for a 16 kHz wav. Used by the HUD mic button."""

from __future__ import annotations

import sys
from pathlib import Path

import onnxruntime as ort
from tokenizers import Tokenizer

from stream_ab import MODELS, decode, load_wav, pad80


def load_models():
    encoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "encoder_model_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    decoder = ort.InferenceSession(
        str(MODELS / "stt" / "moonshine-small-streaming-en" / "decoder_model_merged_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )
    tokenizer = Tokenizer.from_file(str(MODELS / "stt" / "moonshine-small-streaming-en" / "tokenizer.json"))
    return encoder, decoder, tokenizer


def transcribe_file(path: Path, encoder, decoder, tokenizer) -> str:
    pcm = load_wav(path)
    if len(pcm) < 8_000:
        return ""
    hidden = encoder.run(None, {"input_values": pad80(pcm)[None, :]})[0]
    text, _decode_ms = decode(hidden, decoder, tokenizer)
    return text


def serve() -> None:
    encoder, decoder, tokenizer = load_models()
    print("ready", flush=True)
    for line in sys.stdin:
        path = Path(line.strip().strip('"'))
        text = ""
        try:
            if path.is_file():
                text = transcribe_file(path, encoder, decoder, tokenizer)
        except Exception as exc:
            print(exc, file=sys.stderr, flush=True)
        print(text.replace("\n", " ").strip(), flush=True)


def main() -> None:
    if "--serve" in sys.argv:
        serve()
        return
    if len(sys.argv) < 2:
        raise SystemExit("usage: transcribe_wav.py <file.wav>")
    encoder, decoder, tokenizer = load_models()
    print(transcribe_file(Path(sys.argv[1]), encoder, decoder, tokenizer))


if __name__ == "__main__":
    main()

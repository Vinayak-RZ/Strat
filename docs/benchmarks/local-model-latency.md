# Local model latency on LenovoSupreme

Measured 4 December 2026 with ONNX Runtime 1.24.4 (`onnxruntime-directml`). GPU is the NVIDIA GeForce RTX 3050 6 GB laptop part, driver 581.86. The audio was synthetic 16 kHz mono (a tone plus light noise), not a person talking, so these numbers are speed, not word error.

Weights live on `D:\Strat\models` and are not in git.

| Model | File | Provider | What ran | Result |
| --- | --- | --- | --- | --- |
| Silero VAD v6.3 | `vad\silero_vad.onnx` (2.1 MB) | CPU, 1 thread | 312 windows of 32 ms over 10 s | p50 0.17 ms, p95 0.33 ms, RTF 0.007, about 144x realtime |
| MiniLM L6 | `gate\strat-gate-minilm.onnx` (86 MB) | CPU, 4 threads | one sentence, 15 tokens, no padding | p50 5.1 ms, p95 13.4 ms, mean 6.4 ms |
| MiniLM L6 | same | CPU | same sentence padded to 128 tokens | p50 15.9 ms, p95 18.4 ms |
| Moonshine Small Streaming, int8 encoder | `stt\moonshine-small-streaming-en\encoder_model_quantized.onnx` (71 MB) | CPU | 2.0 s of audio | mean 39 ms, p95 41 ms, RTF 0.019, 52x realtime |
| Moonshine encoder | same | CPU | 8.0 s of audio | mean 176 ms, p95 200 ms, RTF 0.022, 45x realtime |
| Parakeet TDT 0.6B int8 encoder | `stt\parakeet-tdt-0.6b\encoder-model.int8.onnx` (622 MB) | DirectML | 5.0 s, 128-bin features, preprocess 9.5 ms | mean 117 ms, p50 114 ms, p95 123 ms, RTF 0.023, 43x realtime |
| Parakeet encoder | same | CPU | same 5.0 s features | mean 294 ms, p50 296 ms, p95 308 ms, RTF 0.059, 17x realtime |

DirectML is about 2.5 times faster than CPU for this Parakeet encoder on the 3050. Silero, Moonshine, and MiniLM stayed on CPU, which is the split in the architecture.

The synthetic tone never crossed Silero's 0.5 speech threshold (`voiced_windows` was 0). That does not change the per-window cost. Moonshine and Parakeet timings are the encoder pass. They do not include the autoregressive token loop, so a finished transcript is a bit slower than the encoder row. The encoder is already under the 250 ms local-finalisation budget for an 8 second Moonshine utterance and under a 0.5 real-time factor for every model here.

Reproduce with the Python 3.11 environment at `D:\Strat\.venv-bench` and `tools/bench_local_models.py`. The raw rows are also in `D:\Strat\logs\model-bench.json`.

## Full speech-to-text, then stop before Claude

`tools/run_until_claude.py` played a 5.16 second Windows TTS clip ("Can you deploy this on premises, and is the security review a risk for us?") through Silero, then Moonshine's encoder and greedy decoder, then `until-claude` in `strat-core`.

Moonshine returned: "Can you deploy this on premises and is the security review a risk for us".

The rules gate labeled that `objection` / high and routed it to `ClaudeFast`. The four prompt layers were built with a 5-minute cache TTL. No HTTP call was made.

| Stage | Time |
| --- | --- |
| Silero over the whole clip | 34 ms |
| Moonshine encoder, first pass | 831 ms |
| Moonshine decoder, 17 tokens | 2.01 s (first token 255 ms, later tokens about 84 ms each) |
| Gate and prompt build | under a millisecond |

After one warmup, a second pass of the same clip was not faster: the encoder took 1.86 s and the decoder 1.59 s. So a five-second sentence is becoming text about 1.6–3.5 seconds after the audio is already in memory. That is slower than the 250 ms post-endpoint budget. The encoder-only repeats earlier in this note (about 40 ms for 2 seconds once the session is hot) show the graph can be fast; the autoregressive decoder is what blows the live budget on a sentence this long.

Silero's peak score on this TTS voice was 0.03, so it never opened a speech window. The transcribe step used the whole clip. The per-window cost is still fine. Endpointing on a real microphone still has to be checked, because this voice did not cross 0.5.

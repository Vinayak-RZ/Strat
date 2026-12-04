# P1 report

Measured on this laptop (RTX 3050 6 GB, i5-13450HX) on 4 December 2026. Portable checks: `cargo test -p strat-core` (29 tests). Rust ONNX uses `ort` 2.0.0-rc.15 with `load-dynamic` against the ONNX Runtime 1.24.4 DLL in `D:\Strat\.venv-bench`.

## What closed

- **Labelled gate.** `crates/strat-core/fixtures/turns.json` has 220 main-split turns. The rules gate test requires at least a 65% cut in Claude calls and under 5% high-value false negatives. User-side objections stay on the `user_policy` split and are not counted as misses.
- **30-minute cache model.** `simulate_cache_session` covers 40 calls across 30 minutes with a 45 second gap and a 5 minute TTL. The test requires a cache-hit ratio above 80% after the first write, using the 1.25x write and 0.05x read multipliers. No live Claude call: `ANTHROPIC_API_KEY` in `.env` was empty. The shell now resolves that key after Credential Manager (`resolve_secret`).
- **Eight synthetic scenarios** under `D:\Strat\fixtures\p1` (Windows TTS, 16 kHz). Live mic, Meet, Zoom, OBS, and Nahimic on/off remain a manual gate.
- **Parakeet VRAM.** DirectML encoder load moved GPU memory by about 783–786 MB (`nvidia-smi`). CPU encoder load moved it by 0 MB. Hot encoder on 5 seconds: DirectML p50 125 ms (RTF 0.034), CPU p50 881 ms (RTF 0.184).
- **MiniLM threads.** One intra-op thread beat four on the same sentence (p50 30.8 ms vs 33.2 ms). The Rust session uses 1 thread for MiniLM and Silero, 4 for the Moonshine encoder.
- **Moonshine scheduling.** Re-decoding every 0.8 seconds ran at RTF about 3.3 and missed the budget. One encode+decode started when speech starts finished inside the utterance plus 500 ms of trailing silence on all four clips (`post_endpoint_ms` 0). Real-time factor for that single pass was 0.40–0.75. A decode that waits for endpoint still takes 2.7–3.9 seconds and does not meet 250 ms.
- **Rust `ort` link.** `ort-probe` loaded Silero, the Moonshine encoder, and MiniLM on CPU, and with `--parakeet` loaded the Parakeet encoder on DirectML (`parakeet_loaded: true`). Token text still comes from `tools/stream_ab.py`; the Rust trait adapters do not run the decoder loop.
- **NSIS.** `npx tauri build` wrote `D:\Strat\target\release\bundle\nsis\Strat_0.1.0_x64-setup.exe` (19.55 MiB). A silent install into `D:\Strat\install-test` produced `strat.exe` and was then uninstalled. That is not a clean Windows profile.
- **RAM trace, stopped at 40 minutes.** 80 samples, 30 seconds apart. Peak working set 197.6 MB, last sample 57.1 MB, under the 650 MB line. Quiet-hour VAD resets were 1786, the once-per-2-seconds cap. Summary: `D:\Strat\logs\endurance.json`.

## Still open

- Meet / Zoom / OBS capture exclusion, a 15-minute WASAPI recording with Nahimic on and off, and a live 30-minute Claude call (needs a key).
- Moonshine word error and Parakeet token decode are not in the Rust shell yet. The encoder timings above are not a finished transcript from Rust.
- The RAM trace was stopped before 60 minutes.

## Where the numbers live

- `D:\Strat\logs\model-bench.json`
- `D:\Strat\logs\stream-ab.json`
- `D:\Strat\logs\stream-oneshot.json`
- `D:\Strat\logs\endurance.json`

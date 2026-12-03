# P0 baseline

Portable checks (this run): `cargo test -p strat-core` and `npm test`.

What those prove:

- Loopback silence zero-fills a 160-sample frame.
- Drift ratio stays inside ±2%.
- VAD windows are exactly 512 samples, pre-speech is retained, and the reset waits for silence.
- Rules gate drops acks, partials, duplicates, and user monologue, and keeps objections.
- Snapshot bytes are stable, secrets are skipped, and a new version does not edit the old body.
- Prompt layers keep timestamps after the cache prefix.
- Cards over 8 words fail validation.
- Log lines lose `sk-ant-` keys and transcript fields.

What they do not prove: Meet or OBS exclusion, a 15-minute WASAPI recording, Nahimic on versus off, or a 30-minute Claude call. Those need the linked HUD on this laptop, a `webrtc-apm.dll` if AEC3 is required, model files under `D:\Strat\models`, and an Anthropic key in Credential Manager. `start_audio` writes the WAV pair when that binary runs.

# P0-C reuse note

Candidates: `silero-vad-rust`, Moonshine Small Streaming, `transcribe-rs`, DictataEngine, Deepgram Nova-3 over a WebSocket.

Decision: ADOPT the frame contract, not a live ONNX runtime in this pass. `strat-core` owns the 160-to-512 accumulator, the 300 ms pre-speech buffer, the silence-only reset, and endpointing. Those are the parts that were wrong when people wired Silero naively. Model files are expected at:

- `D:\Strat\models\vad\silero_vad.onnx`
- `D:\Strat\models\stt\moonshine-small`

`AsrEngine` is the swap point. Deepgram message parsing is implemented and tested. The HUD toggle records `cloud_stt` and is the visible indicator that audio would leave the machine. The socket itself stays behind that flag and a stored key (`deepgram` in Credential Manager).

`ort` was not added as a crate dependency. The 2.x crates are release-candidate heavy and would block the portable tests. Load them in the Windows shell once the model files are on disk and the MSVC toolchain links.

License of the intended runtimes: Silero is MIT, Moonshine is MIT.

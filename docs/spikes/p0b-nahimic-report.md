# P0-B device note

Rust: 1.100.1 (`stable-x86_64-pc-windows-gnu` until MSVC Build Tools finish; the installer exited 1602).

`cpal`: 0.16.0.

Nahimic: not toggled from this process. The shell logs the default input and render names at `audio_start` and lists both device sets from `device_status`. Pin a physical endpoint by changing the Windows default device; a picker command returns the names.

A 15-minute WAV dump is written to `D:\Strat\fixtures\p0b` when `start_audio` runs and `stop_audio` joins the worker. That run is the hardware proof. The automated proof is the zero-fill and drift-ratio tests in `crates/strat-core`.

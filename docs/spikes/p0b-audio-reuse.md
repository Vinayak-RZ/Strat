# P0-B reuse note

Candidates: `cpal` 0.16 (WASAPI loopback by opening the render device as an input stream), `ringbuf` 0.4, `rubato`, Subcue `tauri-plugin-system-audio`, bundled `webrtc-apm.dll`.

Decision: ADOPT `cpal` 0.16 and `ringbuf`. The mic callback is the master clock. Empty loopback frames are zero-filled by `strat_core::dsp::LoopbackClock`, which is unit-tested without a device. A linear resampler uses `drift_ratio` from the same module. `rubato` was not linked in this pass: its chunked API fights the 10 ms callback, and the tested contract is the ratio and the zero-fill. Swap the linear resampler for `rubato` when the MSVC build is up, without changing the core helper.

`tauri-plugin-system-audio` was not vendored. It targets the same `cpal` 0.16 loopback path; copying the plugin would add a second audio stack. The shell follows that pattern directly.

`webrtc-apm.dll` is optional. If `D:\Strat\resources\webrtc-apm.dll` is absent, capture still runs and `speaker_dominates` gates echo. Drop a BSD-licensed `webrtc-apm.dll` in that folder to enable AEC3. The DLL is gitignored.

License: cpal and ringbuf are MIT / Apache-2.0.

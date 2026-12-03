# P1-B reuse note

Parakeet TDT 0.6B on DirectML is opt-in. The shell records the toggle and expects weights at `D:\Strat\models\stt\parakeet-tdt-0.6b`. It is not loaded in the default session, and it is not on the GPU in this build because `ort` is not linked yet.

Automatic cloud fallback is `should_fallback_to_cloud` when real-time factor exceeds 0.8. The HUD cloud-STT flag is the indicator.

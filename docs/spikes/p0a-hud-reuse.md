# P0-A reuse note

Candidates: Tauri 2 `contentProtected` (calls `WDA_EXCLUDEFROMCAPTURE` in `tao`), `tauri-plugin-global-shortcut`, Win32 `WS_EX_NOACTIVATE` and `WS_EX_NOREDIRECTIONBITMAP`.

Decision: ADOPT Tauri for the window and the global shortcut plugin. The shell also sets display affinity and the no-activate / no-redirection styles after the window is created, because those flags are the actual stealth contract.

License: Tauri and the plugin are Apache-2.0 / MIT.

Not adopted: a from-scratch Win32 window, Electron overlays.

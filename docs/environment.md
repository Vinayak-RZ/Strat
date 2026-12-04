# Reference machine setup

Strat builds on this laptop with artifacts kept off `C:`.

```powershell
$env:CARGO_HOME = "D:\Strat\.cargo"
$env:RUSTUP_HOME = "D:\Strat\.rustup"
$env:CARGO_TARGET_DIR = "D:\Strat\target"
$env:PATH = "D:\Strat\.cargo\bin;C:\msys64\mingw64\bin;" + $env:PATH
```

Runtime data lives under `D:\Strat\` (`models`, `cache\docs`, `data`, `logs`, `fixtures`). Override the root with `STRAT_DATA_ROOT`.

The MSVC Build Tools installer returned exit code 1602 (cancelled before the C++ workload finished). The GNU toolchain `stable-x86_64-pc-windows-gnu` with the existing MinGW at `C:\msys64\mingw64` is what compiles `strat-core`. The Tauri shell still prefers the MSVC host once Build Tools are installed; re-run the Visual Studio Build Tools 2022 "Desktop development with C++" workload, then `rustup default stable-x86_64-pc-windows-msvc`.

`STRAT_CLAUDE_MODEL` selects the remote model. The default is `claude-sonnet-4-5`. API keys go to Windows Credential Manager under the `strat` service, not into the repo.

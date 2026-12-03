# Strat – Handover for Agents

Audience: any coding agent (or human engineer) picking up Strat after the docs were finalised.
Read this first, then the Technical Architecture doc. Everything here is a pointer; the architecture doc is the source of truth.

---

## 1. What Strat is

**Tagline:** Outthink the room live.

**One-line definition:** Strat is your real-time strategic edge in high-stakes conversations. It understands the live conversation, understands your context, and delivers glanceable strategic guidance while the moment is still happening.

Strat helps a person think through a live situation rather than merely transcribing it afterward. Target contexts: sales and discovery calls, technical negotiations, executive reviews, interviews, advisory sessions. Do not lock the product to sales calls or meetings only. Expandability beyond meetings is intentional.

**Name:** Strat (not SecondSeat, not Tact). Strat was chosen because it signals strategic thinking, is short and memorable and technology-oriented, and does not restrict the product to transcription or to sales calls. Keep the name and positioning consistent in all new docs and UI copy.

**Do not use as a tagline:** "Real-time cheating in real life" or "Real-time unfair advantage in high-stakes conversations." Cheating language was rejected for enterprise trust and moderation risk; the generic unfair-advantage line was rejected as bland. The approved hero is the single sentence above plus the subline in `README.md`.

---

## 2. Where to read

| Doc | What it is | When to open it |
| --- | --- | --- |
| `README.md` | Public-facing entry point, tagline, doc index | First 30 seconds |
| `Strat_Technical_Architecture_v1.0.md` (v1.0.1) | Finalised technical architecture. Stack, component contracts, budgets, failure modes, ADRs, 5-phase plan. | Always. This is the spec. |
| `Strat_Optimization_Architecture_Addendum_v0.2.md` | Optimisation reference: local-gated pipeline, prompt caching, resource efficiency. Retained; do not edit without bumping its version. | When tuning cost, latency, cache, or gate thresholds |

Repo state as of this handover: docs-only. There is **no `src-tauri/`, no frontend app, and no Rust code yet.** The next agent scaffolds the app. Do not assume code exists.

Git: `main` currently carries 4 local commits ahead of `origin/main` (rename SecondSeat to Strat, Markdown reformat, Technical Architecture v1.0, v1.0.1 hardening). This handover is being added on branch `docs/handover-next-steps` for PR review before merging to `main`. Prefer PR + review to merge into `main`; pushing feature branches to origin is expected. See "Git policy" (Section 9) before pushing.

---

## 3. Five non-negotiable constraints

1. **Glanceable under live pressure.** Output must be readable in under 2 seconds: headline max 8 words, answer max 2 sentences, talking point max 1 line, delivered as a strict JSON card streamed via SSE. An empty HUD during routine chatter is correct behaviour.
2. **Capture-invisible on Windows.** HUD must stay out of Google Meet, Zoom, Teams, Discord, and OBS screen shares via `WDA_EXCLUDEFROMCAPTURE`, with dynamic click-through and no-activate topmost handling.
3. **No bot in the room.** Audio is captured locally from the OS (mic + WASAPI loopback). No external bot joins the call.
4. **Native and lightweight.** No Electron bundle, no Docker, no Python sidecar at runtime. Single Tauri 2 + Rust desktop binary.
5. **Local-gated, cache-first intelligence.** Never send partial transcripts or silence to a remote LLM. Filter deterministically, gate locally, snapshot static knowledge into provider prompt caches, escalate to Claude only when reasoning adds clear value.

---

## 4. Architecture in one page

```text
Tauri 2 (WebView2, transparent, alwaysOnTop, contentProtected=true)
  |
  Rust core (src-tauri)
  [1] Audio: cpal 0.16 dual-stream (mic master clock + WASAPI loopback)
      -> ringbuf -> rubato drift compensation -> 16k mono f32, 10ms/160 frames
      -> WebRTC AEC3 (loopback = far-end ref, zero-fill on loopback silence)
  [2] VAD: Silero VAD (silero-vad-rust) per stream, CPU EP 1 thread,
      160->512 accumulator, 200-300ms pre-speech ring buffer, periodic reset
  [3] STT (AsrEngine trait, single shared ort::Environment):
      Moonshine Small Streaming on CPU (primary live)
      Parakeet TDT 0.6B on DirectML only, on VAD end-of-speech (optional final pass)
      Deepgram Nova-3 / AssemblyAI WebSocket (cloud fallback)
  [4] Local Gate: L1 deterministic rules
      -> L2 MiniLM ONNX encoder (CPU, shared ort)
      -> L2b resident llama-server Qwen3-0.6B Q4 + GBNF grammar, only on abstention
      Routes: ignore | update_session_state | local_answer
              | claude_fast | claude_deep | web_research_then_claude
  [5] Knowledge: user-selected local folder snapshot (v1, v2 ...)
      allowlist .md/.txt/.pdf/.docx, denylist .env/secrets, 20k warn / 50k cap
  [6] Reasoning: Claude API (ReasoningProvider trait) SSE, Fast/Deep/Research
      4-layer prefix-invariant prompt, cache breakpoints, cancel stale streams
  [7] HUD: streaming cards (headline/answer/talking_point/source_ref/confidence)
```

**Knowledge base decision (locked):** No vector DB, no embeddings, no Docker for MVP. One user-selected folder is parsed locally, cached on disk keyed by `(path, sha256, mtime)`, sorted deterministically (`index.md`/`README.md` first), wrapped with provenance markers, and sent once as Layer B of the Claude prompt. A mid-session file change creates Snapshot v2 and a new cache epoch; never silently mutate the active prefix. Defer `sqlite-vec`/`LanceDB` retrieval to Phase 2 only when real folders exceed 50k tokens.

**Prompt caching facts (verified Dec 2026, Claude):** Minimum cacheable prefix 512 tokens on current 5.5/5.2 models. Up to 4 breakpoints; Strat uses 2-3. 5-min TTL writes cost 1.25x and break even after 1 hit (each hit refreshes TTL from request start). 1-hr TTL writes cost 2x and break even after 2 hits. Cache reads cost 0.05x on Sonnet 5.5/Opus 5.5, 0.1x on Haiku 5.5, 0.025x on Fable 5.2. Default to 5-min; switch Layer A+B to 1-hr only for long/sparse meetings with large snapshots. No timestamps or request IDs before a breakpoint.

---

## 5. Reference hardware (verified Sep-Dec 2026 scans)

| Resource | Spec | Implication |
| --- | --- | --- |
| OS | Windows 11 Home, Build `26300`, x64 (reports as "Windows 10 Home" in some APIs) | `WDA_EXCLUDEFROMCAPTURE` and WASAPI loopback both available (need Win 10 2004+) |
| CPU | i5-13450HX (10C/16T, 6P+4E) | VAD, resampling, AEC3, CPU ONNX all fit; pin `ort` to 4-6 threads, leave headroom for Meet/Chrome |
| GPU | RTX 3050 6 GB Laptop (driver `581.86`) + Intel UHD iGPU | DirectML reserved for Parakeet only; everything else on CPU to avoid queue contention and VRAM spikes |
| RAM | 16 GB total | Default MVP resident target ~410-570 MB; never hold Moonshine + Parakeet + Qwen at once |
| Storage | `C:` 237 GB / ~29.6 GB free, `D:` 143 GB / ~58.8 GB free (re-scanned; architecture doc still shows older 2.4/23.6 numbers) | Keep models, Rust `target\`, doc caches on `D:\Strat\` anyway: `C:` stays clean for OS/IDE, D: is the stable data root |
| Audio | Realtek HD Audio (SST), NVIDIA HD, Nahimic VAD / Easy Surround / Mirroring | Nahimic can hijack the default render endpoint. Phase 1 must test loopback with Nahimic on vs off and allow explicit Realtek endpoint selection |
| Toolchains | Node `v24.14.0` present, WebView2 Runtime present, Rust **not** installed, VS Build Tools not found | Blockers to fix next: `rustup` + VS Build Tools 2022 (Desktop with C++) |

Minimum supported baseline (MVP): Windows 10 2004+ or 11 x64, 8 GB RAM (16 GB recommended), integrated GPU or CPU-only with cloud STT fallback, WebView2 runtime (pre-installed on Win 11).

---

## 6. What to do next (Phase 1 spike)

Phase 1 goal: prove the two highest-risk Windows-native primitives on the reference laptop before writing any STT or gate code.

### Step-by-step

1. **Install toolchain on D: to preserve C:.**
   - `rustup` (stable-x86_64-pc-windows-msvc), `cargo` should land under `D:\Strat\.cargo`.
   - VS Build Tools 2022 with "Desktop development with C++".
   - Set `CARGO_HOME=D:\Strat\.cargo` and `CARGO_TARGET_DIR=D:\Strat\target`; create `D:\Strat\` layout (`models/`, `cache/docs/`, `data/`, `logs/`).
   - Verify: `rustc --version`, `cargo --version`, `cargo tauri --version` (after scaffolding).

2. **Scaffold Tauri 2 app.**
   - `cargo create-tauri-app` (TypeScript + Vite + React, matching doc). Verify the scaffold builds and launches on this machine.
   - Configure the HUD window in `tauri.conf.json`:
     ```json
     {
       "transparent": true,
       "decorations": false,
       "alwaysOnTop": true,
       "contentProtected": true,
       "noRedirectionBitmap": true,
       "skipTaskbar": true,
       "shadow": false
     }
     ```
   - Add click-through hitbox (`setIgnoreCursorEvents` toggled by cursor region), `WS_EX_NOACTIVATE` + `SetWindowPos(..., HWND_TOPMOST, SWP_NOACTIVATE)` re-assertion on resize/reposition, and hotkeys `Ctrl+Shift+H` (hide/show), `Ctrl+Shift+L` (lock/unlock), `Ctrl+Shift+Space` (force trigger), `Ctrl+Shift+X` (clear/cancel). Hotkeys are Phase 3/4 work; window stealth is Phase 1.

3. **Verify stealth end-to-end.**
   - Launch HUD over a live Google Meet (or Zoom) call and screen share. Confirm the HUD is invisible in the capture; visible on your own monitor.

4. **Wire dual-stream audio with production DSP.**
   - `Cargo.toml`: `cpal = "=0.16"`, `ringbuf`, `rubato`, `tauri-plugin-system-audio` (or copy its `loopback.rs` pattern if you prefer raw cpal).
   - Open `host.default_output_device()` as input stream (cpal auto-sets `AUDCLNT_STREAMFLAGS_LOOPBACK`; no VB-Cable, no Stereo Mix). Open `host.default_input_device()` concurrently.
   - Both callbacks write only to `ringbuf` (never allocate, never block, never do I/O). A consumer thread resamples to 16 kHz mono `f32`, runs `rubato` drift compensation from buffer fill level, and emits strict 10 ms (160-sample) frames into AEC3.
   - AEC3: bundle `webrtc-apm.dll` (BSD-3) at `src-tauri/resources/webrtc-apm.dll` and register `"resources": ["resources/webrtc-apm.dll"]` in `tauri.conf.json` `bundle.resources`. If the DLL fails to load, log `WARN` and fall back to a speaker-dominance gate - never crash.
   - **Silence rule:** mic callback is master clock. Every 10 ms mic tick, pop 160 loopback samples or inject 160 zeros if loopback is empty (WASAPI emits nothing during system silence).
   - Dump 16 kHz mono WAVs for `user` and `remote` and validate: Nahimic ON vs OFF, silence + heavy speaker playback.
   - Document which endpoint you pinned (expected: Realtek HD Audio SST default render) in a short spike note.

5. **Exit criteria (Phase 1 done when all hold):**
   - [ ] HUD invisible in Meet/Zoom/OBS capture, visible on local monitor, no white flash on startup
   - [ ] Dual-stream capture stable for 15+ minutes (no stalls during silence, no echo breakthrough)
   - [ ] WAV dumps for both streams are clean and correctly attributed
   - [ ] Disk footprint on `C:` stays minimal; build artifacts and caches live under `D:\Strat\`
   - [ ] Spike note records: Rust version, `cpal` version, default devices, Nahimic setting, any driver quirks

### What NOT to do in Phase 1
- Do not install Electron or bundle Chromium.
- Do not add a Python sidecar, Docker, or a vector DB.
- Do not wire STT, gate classifier, or Claude calls yet. Prove capture + stealth first; every later phase depends on them.

---

## 7. Phases 2-5 (summary; detail in Architecture doc Section 9)

- **Phase 2 – VAD + STT (Week 2):** Single shared `ort::Environment`; `silero-vad-rust` per stream (CPU, 1 thread) behind a 160→512 accumulator + 200-300 ms pre-speech buffer + periodic reset; `AsrEngine` trait with Moonshine Small Streaming on CPU (primary) and optional Parakeet TDT on DirectML (final pass); Deepgram Nova-3 WebSocket fallback. Exit: local finalisation <250 ms p95, RTF <0.5, no clipped onsets.
- **Phase 3 – Folder snapshot + Claude HUD MVP (Week 3):** Folder picker, allowlist parser, disk cache, deterministic versioned snapshot with 20k/50k guards; `ReasoningProvider` trait + Claude SSE + 4-layer prompt + breakpoints (5-min default, 1-hr toggle); Level 1 filter + stale cancellation; strict card renderer. Exit: cache hit ratio >80% after turn 2, p50 TTFT <1.2 s.
- **Phase 4 – Gate + compaction (Week 4):** Label 200+ turns, fine-tune MiniLM ONNX encoder, add rolling context + budget-triggered compaction, benchmark rules-only vs encoder vs optional resident Qwen3 sidecar with GBNF. Exit: >=65% fewer unnecessary Claude calls with <5% high-value false negatives.
- **Phase 5 – Hardening (Week 5):** Windows Credential Manager keys, log audit (zero PII), offline/reconnect/mid-session-edit/60-min endurance tests, signed NSIS installer. Exit: 60-min call stable under 650 MB RAM, stealth verified, unit economics documented.

---

## 8. Gotchas to respect (do not rediscover these)

- **Clock drift:** mic and loopback have independent hardware clocks. Without `rubato` drift compensation, AEC3 reference and capture slip and echo cancellation fails within minutes.
- **WASAPI silence:** loopback callbacks stop when the system is silent. Feed zeros on the mic master clock; never block waiting for loopback.
- **Frame sizes:** AEC3 160 (10 ms) != Silero 512 (32 ms). The accumulator buffer is mandatory; misaligned chunks corrupt VAD scoring.
- **VAD deaf drift:** Silero state drifts after ~2.5 min on steady noise. Reset only in confirmed silence (1 s+ since voiced, last 5 frames <0.1), max once per 2 s.
- **DirectML contention:** Moonshine live + Parakeet final pass on DirectML at the same time stalls on iGPUs/6 GB GPUs. CPU for light models, exclusive DirectML for Parakeet.
- **Pre-speech padding:** Without 200-300 ms pre-roll, Parakeet clips opening syllables. Timestamp every utterance's `pre_speech_added_ms` in logs.
- **Shared ORT env:** One `ort::Environment` for VAD + STT + gate, or you pay duplicate thread pools and allocators.
- **Qwen cold starts:** `llama-server` cold start is 500 ms-1.5 s. If enabled, keep Qwen resident for the session (optional `--mlock`); in low-RAM mode disable the sidecar entirely and fall through to `claude_fast`.
- **GBNF grammar:** At 0.6B parameters, unconstrained generation drifts from the routing JSON. Always enforce GBNF matching the Local Gate contract.
- **Prefix invariance:** Sorted files, stable serialization, versioned snapshots (`v1`, `v2`), timestamps/IDs only in Layer D. Any byte change before a breakpoint kills the cache.
- **Folder secrets:** Denylist `.env`, `*.pem`, `*.key`, `*secret*`, hidden files, and >5 MB binaries before snapshot. Log every skip. Never send raw files anywhere except as prompt text to the configured provider.
- ** Nahimic:** Virtual audio devices can lie about the default endpoint. Always log the resolved `cpal` devices at startup.
- **Nahimic (reset):** If echo cancellation randomly stops working after a reboot, re-check Nahimic first - Easy Surround changes channel layout and sample rate under cpal.

---

## 9. Git and delivery policy (from repo owner rules)

- **Commits:** Commit proactively after each meaningful milestone (phase, spike, feature, fix). Use Conventional Commits: `type(scope): imperative summary` with types `feat | fix | refactor | docs | test | chore | perf`. One logical change per commit.
- **Before each commit:** run `git status`, `git diff` (staged and unstaged), and `git log -3 --oneline` to match style. Stage only relevant files. Never commit secrets, `.env` with real values, or build artifacts from `target/`.
- **Pushes:** Push when unpushed commits on the current branch reach **10** (auto-push), or when explicitly asked to push. After every commit, check `git rev-list --count @{u}..HEAD` and report it as `N/10 until auto-push`.
- **PRs:** Prefer PR + review to merge into `main`. Pushing feature branches to origin is expected. Never force-push `main`/`master`, never skip hooks (`--no-verify`), never amend pushed commits, never update git config, unless explicitly asked.
- **Reporting:** After each commit, report commit hash, message, unpushed count, and push/PR result if pushed.

---

## 10. Testing, observability, and safety

- Every session gets a `session_id`; every finalised utterance a `turn_id` propagated VAD -> STT -> gate -> Claude -> HUD. Logs are JSON Lines via `tracing` (ERROR/WARN/INFO/DEBUG), no PII, no transcript text, no API keys outside explicit local debug mode.
- Track per session: STT latency/RTF, gate filter/abstain rate, high-value false-negative rate (offline eval), Claude calls/hour, `input_tokens` / `cache_creation_input_tokens` / `cache_read_input_tokens` / `output_tokens`, cache hit ratio, cost per meeting and per useful insight, HUD TTFT and end-to-end p50/p95, cancelled stale requests, CPU/RAM/VRAM by module.
- Evaluation fixtures (Phase 2+): short sales call, long technical call, low-signal filler meeting, rapid objections, heavy speaker bleed, network drop/recovery, mid-session document edit, user corrects a stored fact. Benchmark each choice independently against the same fixtures.
- Secrets: Windows Credential Manager via `keyring` crate. Context: never log API keys. Retention: user-controlled SQLite purge (delete on close, 7-day, manual).

---

## 11. Open questions / decisions to confirm with owner

- Nahimic handling: disable permanently on dev machine, or keep enabled and support explicit endpoint picker from day one?
- Cloud STT default: Deepgram Nova-3 (fastest final) vs AssemblyAI (lowest WER) as the single async fallback behind `AsrEngine`?
- Qwen sidecar default: enabled resident for all sessions, or opt-in per profile when RAM allows?
- Folder allowlist final: is `.pdf`/`.docx` parsing in MVP scope, or Markdown/TXT-only first?
- Installer appetite: NSIS unsigned for internal testing vs signed from the start?

Answer these in the PR thread; do not guess in code.

---

## 12. First commands for the next agent

```powershell
git status
git log -5 --oneline
git branch -vv
rustc --version; cargo --version
nvidia-smi
Get-CimInstance Win32_LogicalDisk
```

Then read `Strat_Technical_Architecture_v1.0.md` Sections 1-4 and 9, and start Phase 1 Step 1 (toolchain on `D:\Strat\`) in this file.

Good luck. Build the stealth overlay and the audio DSP first; everything else is leverage on top of them.

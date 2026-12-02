# Strat – Technical Architecture

**Outthink the room live.**
Strat is your real-time strategic edge in high-stakes conversations.

| Field | Value |
| --- | --- |
| **Document version** | 1.0.1 |
| **Date** | 2 December 2026 |
| **Status** | Finalised for MVP implementation |
| **Target platform** | Windows 11 native desktop (Windows 10 2004+ compatible) |
| **Architecture style** | Local-first native Rust core + Tauri 2 stealth HUD + cloud reasoning |
| **Supersedes / Consolidates** | `Strat_Optimization_Architecture_Addendum_v0.2.md` (retained as optimisation reference) |
| **Changelog** | v1.0.1: Hardened audio DSP (clock drift via `ringbuf` + `rubato`, WASAPI silence zero-fill), 160→512 VAD alignment, CPU/DirectML split, pre-speech padding, shared `ort::Environment`, resident `llama-server` + GBNF grammar. |

---

## 1. Product Positioning and Design Constraints

Strat helps a person think through a live, high-stakes conversation while it is happening rather than merely transcribing it afterward. It is designed for sales calls, technical negotiations, executive reviews, interviews, and advisory sessions without locking the product to a single meeting type.

The architecture is governed by five non-negotiable constraints:

1. **Glanceable under live pressure:** Output must be short, structured, and readable in under two seconds so the user can absorb it and speak naturally without losing eye contact or flow. An empty HUD during routine chatter is a feature.
2. **Capture-invisible on Windows:** The HUD must stay out of Google Meet, Zoom, Microsoft Teams, Discord, and OBS screen shares using native OS window affinity (`WDA_EXCLUDEFROMCAPTURE`), with click-through control so the underlying call remains usable.
3. **No bot in the room:** Audio is captured locally from the OS (dual-stream microphone + WASAPI loopback). No external bot joins the call.
4. **Native, lightweight footprint:** No Electron bundle, no Docker containers, and no Python sidecar required at runtime. Single Tauri 2 + Rust desktop binary.
5. **Local-gated, cache-first intelligence:** Never stream every audio frame or partial transcript to a remote LLM. Filter deterministically, gate locally, snapshot static knowledge into provider prompt caches, and escalate to Claude only when reasoning adds clear value.

---

## 2. Target Hardware and Environment Constraints

### 2.1 Reference Development Machine

The initial build and benchmark suite target this verified Windows 11 hardware profile:

| Resource | Specification | Architectural Implication |
| --- | --- | --- |
| **OS** | Windows 11 Home (Build `10.0.26300`, 64-bit) | Full support for `WDA_EXCLUDEFROMCAPTURE` (requires Win 10 2004+) and WASAPI loopback. |
| **CPU** | Intel Core i5-13450HX (10 cores / 16 threads) | Plenty of headroom for Silero VAD, resampling, AEC3, and CPU ONNX classifiers. |
| **GPU** | NVIDIA GeForce RTX 3050 6 GB Laptop + Intel UHD iGPU | Reserve **DirectML** strictly for the optional heavy pass (`Parakeet TDT 0.6B`) so GPU acceleration works across NVIDIA, AMD, and Intel GPUs without CUDA packaging bloat or DirectML queue contention. Lightweight models (VAD, Moonshine, MiniLM) stay on CPU. |
| **RAM** | 16 GB total | Tight under multitasking (browser + Meet + IDE). Keep resident memory lean; never hold multiple large models loaded at once. |
| **Storage** | `C:` ~2.4 GB free; `D:` ~23.6 GB free | Install Rust build artifacts, ONNX/GGUF model weights, and document/session caches on `D:\Strat\`. Keep `C:` usage minimal. |
| **Audio stack** | Realtek HD Audio (SST), NVIDIA HD Audio, Nahimic VAD / Easy Surround / Mirroring | Nahimic virtual audio enhancements can intercept or alter the default render endpoint. Spike 1 must validate WASAPI loopback with Nahimic enabled and disabled. |

### 2.2 Minimum Supported User Baseline (MVP)

- Windows 10 (Version 2004 / Build 19041+) or Windows 11, x64
- 8 GB RAM (16 GB recommended for local STT + local classifier)
- Integrated GPU or CPU-only fallback (cloud STT fallback engages automatically when local RTF exceeds budget)
- WebView2 runtime (pre-installed on Windows 11)

---

## 3. System Architecture and Boundaries

Dependencies point inward: the HUD renders state and emits user actions, the Rust core owns orchestration and policy, and concrete adapters (audio hardware, ONNX runtime, file system, Claude HTTP/SSE) sit at the outer boundary behind traits.

```text
+------------------------------------------------------------------------------+
|  TAURI 2 DESKTOP APP (Windows Native Binary ~4-10 MB)                        |
|                                                                              |
|  +------------------------------------------------------------------------+  |
|  | Presentation Layer: WebView2 Stealth HUD (React + TypeScript)          |  |
|  |  - transparent, decorations=false, alwaysOnTop, contentProtected=true  |  |
|  |  - Dynamic click-through hitbox (setIgnoreCursorEvents)                |  |
|  |  - Streaming insight cards, folder picker, hotkey controls, telemetry  |  |
|  +-----------------------------------^------------------------------------+  |
|                                      | Tauri IPC / Event Stream              |
|  +-----------------------------------v------------------------------------+  |
|  | Application Core (Rust - src-tauri)                                    |  |
|  |                                                                        |  |
|  |  [1] Audio Capture & DSP (cpal 0.16 + ringbuf + rubato + WebRTC AEC3)  |  |
|  |       Mic (master clk) -> ringbuf -> 16k f32 (10ms/160) -> AEC3 -> YOU |  |
|  |       WASAPI Loopback -> ringbuf + rubato/0-fill -------> ref -> THEM  |  |
|  |                                                                        |  |
|  |  [2] VAD & Speech-to-Text (Shared ort::Environment + ASR trait)        |  |
|  |       160->512 Accumulator -> Silero VAD (CPU 1T, periodic reset)      |  |
|  |       + 200-300ms Pre-Speech Ring Buffer (preserves onset syllables)   |  |
|  |       -> Local Live: Moonshine Small Streaming ONNX (CPU)              |  |
|  |       -> Optional Final Pass: Parakeet TDT 0.6B (DirectML exclusive)   |  |
|  |       -> Cloud Fallback: Deepgram Nova-3 / AssemblyAI WebSocket        |  |
|  |                                                                        |  |
|  |  [3] Three-Level Local Gate                                            |  |
|  |       L1: Deterministic rules (speaker, dedupe, acks, cooldowns)       |  |
|  |       L2: Compact ONNX encoder classifier (MiniLM, shared ort CPU)     |  |
|  |       L2b: Resident llama-server (Qwen3-0.6B Q4 + GBNF) on abstention  |  |
|  |                                                                        |  |
|  |  [4] Context & Folder Snapshot Manager                                 |  |
|  |       Local Folder -> Allowlist Parser -> Disk Cache (D:\Strat\cache)  |  |
|  |       -> Versioned Deterministic Snapshot (v1, v2...) + Token Budget   |  |
|  |       -> Rolling Hierarchical Conversation State + Compaction          |  |
|  |                                                                        |  |
|  |  [5] Reasoning Provider Client (Provider Trait)                        |  |
|  |       Prefix-invariant prompt builder + Cache breakpoints              |  |
|  |       -> Claude API SSE Stream (Fast / Deep / Research profiles)       |  |
|  |       -> Strict schema validator + Stale-task cancellation             |  |
|  |                                                                        |  |
|  |  [6] Persistence & Observability                                       |  |
|  |       SQLite (sessions, transcripts, telemetry) + Windows Credential   |  |
|  |       Manager (API keys) + Structured JSON logs                        |  |
|  +------------------------------------------------------------------------+  |
+------------------------------------------------------------------------------+
                                       | HTTPS / WSS (outbound only)
                                       v
              +------------------------------------------------+
              | External Cloud Providers (Behind Traits)       |
              |  - Anthropic Claude API (primary reasoning)    |
              |  - Deepgram Nova-3 / AssemblyAI (optional STT) |
              |  - Web Search API (only on research route)     |
              +------------------------------------------------+
```

---

## 4. Component Design

### 4.1 Native Desktop Shell and Stealth HUD (Tauri 2 + Win32)

The HUD is a frameless, transparent WebView2 window backed by a Rust core. Using Tauri 2 avoids bundling Chromium and Node.js (~4 MB on disk vs ~350 MB for Electron) and places audio capture and ONNX inference on dedicated native threads with no garbage-collection pauses.

**Window configuration (`tauri.conf.json`):**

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

**Windows native behaviours:**

- **Screen-capture exclusion:** Tauri's `contentProtected: true` calls `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` in `tao`. Windows omits the window entirely from Meet, Zoom, Teams, Discord, and OBS captures while rendering it normally on the user's monitor.
- **No white flash:** `noRedirectionBitmap: true` sets `WS_EX_NOREDIRECTIONBITMAP` so the transparent window does not flash white during WebView2 initialisation.
- **Click-through with interactive cards:** The HUD runs click-through (`setIgnoreCursorEvents(true)`) everywhere except over active cards or the drag bar. A lightweight hitbox check (or explicit lock/unlock hotkey) toggles `setIgnoreCursorEvents(false)` only when the cursor enters an interactive region.
- **No-activate topmost guard:** On resize or reposition, re-apply `WS_EX_NOACTIVATE` and `SetWindowPos(..., HWND_TOPMOST, SWP_NOACTIVATE)` so appearing cards never steal keyboard focus from Google Meet or a shared document.
- **Global hotkeys:**
  - `Ctrl+Shift+H`: Toggle HUD visibility instantly.
  - `Ctrl+Shift+L`: Lock/unlock click-through mode.
  - `Ctrl+Shift+Space`: Manual force-trigger reasoning on the last utterance (bypasses Local Gate).
  - `Ctrl+Shift+X`: Clear active card / cancel in-flight generation.

### 4.2 Dual-Stream Audio Capture and Echo Cancellation

Audio capture runs on a dedicated Rust thread using **cpal 0.16** (either directly or via `tauri-plugin-system-audio`).

- **System audio (remote party):** On Windows, opening a cpal input stream on `host.default_output_device()` automatically sets `AUDCLNT_STREAMFLAGS_LOOPBACK`. No Stereo Mix and no virtual cable drivers (VB-Cable) are required.
- **Microphone (local user):** Opened simultaneously as an independent input stream on `host.default_input_device()`.
- **Signal path and 10 ms AEC3 framing:** Both streams run at their native hardware sample rate and channel count, write into lock-free ring buffers (`ringbuf`), and resample to **16 kHz mono `f32`** in strict **10 ms frames (160 samples)** for WebRTC AEC3. Keeping `f32` end-to-end avoids precision loss from repeated `i16` conversions.
- **Clock drift compensation:** Because `cpal` opens the microphone and WASAPI loopback on two independent hardware clocks, the streams inevitably drift apart over time. Even a few milliseconds of slip breaks AEC3 echo cancellation. Use an adaptive resampler (`rubato`) that dynamically adjusts the resampling ratio slightly based on ring-buffer fill levels so both streams stay phase-aligned into AEC3's 160-sample ticks.
- **Windows WASAPI loopback silence quirk:** On Windows, WASAPI loopback streams stop emitting callbacks whenever no system audio is playing. Never block the DSP loop waiting for a loopback frame to pair with a mic frame, or mic audio will stall during silence. **Treat the microphone callback as the master clock:** on every 10 ms mic tick, pop 160 samples from the loopback `ringbuf` if available, or feed 160 zero-filled samples (silence) into AEC3's far-end render stream when empty.
- **Echo cancellation:** The loopback stream feeds WebRTC **AEC3** (`webrtc-apm.dll`, bundled in `src-tauri/resources/`) as the far-end reference, subtracting speaker bleed from the microphone before VAD/STT. If the DLL is unavailable, capture degrades gracefully with a logged warning and a software speaker-dominance gate.
- **Deterministic attribution:** Because streams stay separated (`source: "user"` vs `source: "remote"`), Strat knows who spoke without running an expensive diarisation model.
- **Non-blocking rule:** Audio callbacks write only into bounded lock-free ring buffers (`ringbuf`) and never allocate, block on network I/O, or wait for inference.

### 4.3 Voice Activity Detection (Silero VAD)

Audio passes from AEC3 into **Silero VAD** (`silero-vad-rust`) running inside a **single process-wide `ort::Environment`** shared across VAD, local STT, and the local gate classifier (avoiding duplicate ONNX Runtime thread pools and memory allocators).

- **160 → 512 sample frame alignment:** AEC3 emits strict **10 ms (160-sample)** frames at 16 kHz, whereas Silero VAD expects strict **32 ms (512-sample)** chunks. Place a lightweight per-stream **accumulator buffer** between AEC3 output and Silero VAD input so every VAD forward pass receives exact 512-sample windows without distortion or drops.
- **CPU execution provider pinned to 1 thread:** Pin Silero VAD strictly to the **CPU execution provider** (`ort` configured with **1 intra-op thread**). At ~2 MB, PCIe transfer overhead to DirectML is slower than running 512 floats directly on CPU.
- **Per-stream state:** Maintain two separate Silero VAD instances (one for `user`, one for `remote`) because recurrent state cannot be shared across streams.
- **Endpointing:** Emit `speech_start`, `speech_chunk`, and `utterance_finalised` events based on configurable speech/silence thresholds (default: speech threshold `0.5`, trailing silence `400–600 ms`).
- **Pre-speech onset buffer (200–300 ms):** Maintain a rolling **200–300 ms pre-speech ring buffer** per stream ahead of the VAD trigger. When `speech_start` fires, prepend those 200–300 ms to the utterance audio so opening syllables are never clipped (critical for Parakeet TDT accuracy).
- **State-drift mitigation:** Long-running Silero VAD sessions on noisy microphones can drift into a "deaf" state after ~2.5 minutes. Implement a Pipecat-style periodic reset: call `reset_states()` at most once every 2 seconds, only when at least 1 second has passed since the last voiced frame and the last 5 frames (160 ms) all scored below `0.1`.

### 4.4 Real-Time Speech-to-Text (Local-First + Cloud Fallback)

Define an internal `AsrEngine` trait so local and remote engines can be swapped or compared cleanly without touching downstream code. All local ONNX models share the single `ort::Environment`.

| Mode | Engine | Runtime / Execution Provider | Role in Strat |
| --- | --- | --- | --- |
| **Primary Local (Live)** | **Moonshine Small Streaming** (123M, MIT) | Rust `ort` (`transcribe-rs` / `dictata-engine`) on **CPU** | Low-latency streaming transcription. Runs faster-than-real-time on CPU, caches incremental encoder state while the speaker talks, and avoids DirectML GPU contention with Parakeet TDT. |
| **Optional Local (High Accuracy Final Pass)** | **NVIDIA Parakeet TDT 0.6B** (ONNX) | Rust `ort` on **DirectML (exclusive)** | Higher-accuracy punctuated final transcription triggered on VAD end-of-speech (fed with the 200–300 ms pre-speech padded utterance). Reserving DirectML strictly for Parakeet avoids GPU command-queue contention and VRAM spikes on iGPUs / 6 GB GPUs. |
| **Cloud Fallback (Fastest)** | **Deepgram Nova-3** | WebSocket (`tokio-tungstenite`) | ~86–103 ms median final latency (~137–155 ms p95). Used when user enables Cloud STT, on weak CPUs, or under heavy background noise / accents. |
| **Cloud Fallback (Highest Accuracy)** | **AssemblyAI Universal-3.6 Pro** | WebSocket (`tokio-tungstenite`) | ~91–111 ms median final latency with lowest WER (~2.2–2.7%). Configurable alternative behind the same trait. |

**Audio privacy rule:** In Local STT mode, raw audio never leaves the device. Cloud STT is an explicit user-selectable mode (or auto-fallback with visible indicator).

### 4.5 Three-Level Local Intelligence Pipeline (Local Gate)

Strat never sends partial transcripts or silence to Claude. Finalised utterances pass through three stages:

#### Level 1 – Deterministic Event Filter (Rust, <1 ms)

Filters out events that need no ML:
- Partial / interim transcript revisions (suppressed from remote LLM).
- Low-information acknowledgements ("yeah", "uh-huh", "got it", "makes sense", "okay").
- Duplicate or near-duplicate events within a rolling cooldown window.
- User-side monologue unless it contains an explicit self-question, commitment, or fact correction (most strategic triggers come from `remote`).
- Burst coalescing: if multiple short utterances arrive within a 1.5 s window from the same speaker, merge them into one turn before routing.

#### Level 2 – Local Decision Model (ONNX Classifier + Optional Small LLM)

1. **Primary router (Encoder Classifier):** A compact MiniLM / DistilBERT-class encoder fine-tuned on Strat event labels, exported to ONNX and executed via the shared `ort::Environment` on CPU (<50 ms, ~25–50 MB RAM). Classifies each turn into event type and route with calibrated confidence.
2. **Escalation router (Optional Small Generative Model):** Only invoked when the encoder classifier abstains (low confidence / ambiguous context-dependent turn). Runs `Qwen3-0.6B` (Q4 GGUF) via a managed `llama-server` Tauri sidecar over localhost HTTP / named pipe.
   - **Resident lifecycle (no cold-start spikes):** When enabled for a session, start `llama-server` at session start and keep `Qwen3-0.6B` resident in RAM (`--mlock` optional when RAM headroom allows) until the session ends. Cold-starting on an abstain adds 500 ms–1.5 s right on an ambiguous live turn. In low-RAM mode, disable the sidecar completely and route MiniLM abstentions straight to `claude_fast`.
   - **Strict GBNF grammar:** Every `Qwen3-0.6B` request enforces a **GBNF grammar** in `llama.cpp` matching the exact Local Gate JSON schema so a 0.6B model cannot drift into malformed JSON or prose.

**Local Gate Output Contract:**

```json
{
  "event_type": "objection",
  "priority": "high",
  "route": "claude_fast",
  "deduplication_key": "deployment-risk",
  "needs_web": false,
  "confidence": 0.91
}
```

**Allowed routes:**
- `ignore` – discard without LLM call
- `update_session_state` – record fact, decision, or commitment locally only
- `local_answer` – reuse validated session cache for repeated factual question
- `claude_fast` – concise real-time card via fast Claude profile
- `claude_deep` – complex technical, commercial, or strategic reasoning (async)
- `web_research_then_claude` – fetch concise search evidence asynchronously, then synthesise via Claude

**Abstention rule:** If confidence falls below a calibrated threshold (determined on the evaluation set, never arbitrary), route conservatively (`claude_fast` for high-stakes remote turns) rather than silently dropping a critical objection or risk.

#### Level 3 – Remote Reasoning Provider (Claude API)

Defined behind a `ReasoningProvider` Rust trait so Strat is never locked to a single vendor. Model identifiers, pricing tables, and cache limits are externalised in configuration rather than hard-coded.

| Profile | Purpose | Latency Target (TTFT) | Output Style |
| --- | --- | --- | --- |
| **Fast** | Routine high-value questions, objections, risks | < 700 ms | 1 compact HUD card, strict schema |
| **Deep** | Multi-step commercial, architectural, or negotiation trade-offs | Asynchronous (1.5–4 s) | Compact card + optional expandable rationale |
| **Research synthesis** | Live external facts (competitor pricing, recent announcements, docs) | Asynchronous | Compact card grounded strictly in fetched snippets |

### 4.6 Minimalist Knowledge Base: Local Folder Snapshot

For MVP, Strat deliberately omits vector databases, local embedding pipelines, and Docker services (`sqlite-vec` / `LanceDB` are deferred to Phase 2). Instead, Strat treats a single user-selected local folder as the session's knowledge base and relies on provider prompt caching to make it fast and cheap.

**Ingestion and Caching Flow:**

1. **Folder selection:** User assigns one local folder in Settings (persisted in app config). Different profiles/folders can be switched before a call (for example, `Sales-Enterprise`, `Fundraising`, `Hiring`).
2. **Allowlist & security denylist:**
   - **Included extensions:** `.md`, `.txt`, `.pdf`, `.docx`.
   - **Always skipped:** `.git/`, `node_modules/`, hidden dotfiles (`.env`, `.env.*`, `.ssh`), credentials/key patterns (`*.pem`, `*.key`, `*secret*`), binary/media files, and files larger than **5 MB**.
   - Every skipped file and reason is logged in the folder diagnostics view so the user knows exactly what Strat did and did not read.
3. **Local parsed text cache:** Extracted plain text is stored under `D:\Strat\cache\docs\` keyed by `(relative_path, sha256_hash, mtime)`. Unchanged PDFs/DOCX files are never re-parsed between sessions.
4. **Deterministic snapshot assembly:**
   - If `index.md` or `README.md` exists at the folder root, place it first; sort all remaining files deterministically by relative path (UTF-8 lexicographical order).
   - Wrap each file with explicit provenance markers (`<doc path="pricing.md" hash="a1b2c3">...</doc>`) so the model can cite exact filenames.
5. **Hard token budget:**
   - Estimate tokens locally before session start.
   - **Soft warning at 20,000 tokens** (UI warns user that folder size increases initial cache-write cost).
   - **Hard cap at 50,000 tokens** (configurable ceiling). If exceeded, prioritise `index.md` + most recently modified files and display a clear truncation list before the session begins. Never silently drop documents or silently transmit unbounded context.
6. **Mid-session updates (Prefix Invariance):**
   - A lightweight file watcher (`notify` crate) monitors the assigned folder.
   - If a file changes mid-call, Strat does **not** silently mutate the active cached prefix. It prepares **Snapshot v2** and prompts (or switches on next cache epoch) so prefix invalidation is explicit and measurable.

### 4.7 Prompt Architecture, Caching Strategy, and Rolling Context

Anthropic prompt caching matches exact prefixes in the fixed order `tools` → `system` → `messages`. Any byte change before a `cache_control` breakpoint invalidates everything after it.

#### Four-Layer Prefix-Invariant Prompt Layout

| Layer | Content | Mutability | Cache Breakpoint |
| --- | --- | --- | --- |
| **Layer A: Stable System Prefix** | Tool definitions, Strat system instructions, strict HUD output schema, grounding and uncertainty rules. No timestamps or random IDs. | Static across sessions | Breakpoint 1 |
| **Layer B: Folder Snapshot (vN)** | Deterministic concatenation of parsed knowledge folder documents + optional session objective. | Static for entire session (unless vN increments) | Breakpoint 2 |
| **Layer C: Rolling Conversation Context** | Compact session summary + verified facts/commitments + append-only recent finalised turns. | Append-only between compactions | Breakpoint 3 (moves forward periodically or via top-level auto-cache) |
| **Layer D: Current Request Suffix** | Latest finalised utterance, speaker tag (`remote`/`user`), Local Gate classification, request timestamp, and any fresh web snippets. | Changes every request | Uncached |

#### Provider Cache Limits and TTL Policy (Verified Dec 2026)

- **Minimum cacheable prefix:** 512 tokens on current Claude 5.5 / 5.2 models (1,024–2,048 tokens on older models). If Layer A + Layer B falls below the model minimum, skip cache markers rather than padding artificially.
- **Breakpoint limit:** Up to 4 explicit `cache_control` breakpoints per request (Strat uses 2–3, leaving headroom).
- **Pricing multipliers (relative to base input price):**
  - **5-minute TTL (default):** 1.25× write, breaks even after **1 cache read**. Every hit refreshes the 5-minute TTL at no write cost. Note: TTL is measured from request start, not response completion.
  - **1-hour TTL (`"ttl": "1h"`):** 2.0× write, breaks even after **2 cache reads**.
  - **Cache reads:** 0.05× base input on Claude Sonnet 5.5 / Opus 5.5 (95% discount), 0.1× on Haiku 5.5 and legacy models, 0.025× on Fable 5.2.
- **Strat TTL selection policy:**
  - Use **5-minute TTL** by default for active meetings where high-value turns recur within 5 minutes.
  - Switch Layer A + B to **1-hour TTL** when the user selects "Long / Sparse Meeting" mode (30–60+ min sessions with >5 min gaps between LLM triggers) and the folder snapshot is ≥ 2,000 tokens.
  - Never send artificial keep-alive pings unless telemetry proves they lower total session cost.

#### Rolling Hierarchical Context and Compaction

The complete raw transcript lives locally in SQLite and is never sent in full on every turn. When Layer C exceeds its active token budget (default: 6,000 tokens of recent turns):
1. Generate a compact structured state snapshot (key facts with turn IDs, open questions, commitments, objections raised).
2. Avoid summarising already-summarised text repeatedly; anchor summaries to transcript turn IDs so the user can correct any stored fact.
3. Roll Layer C to a new prompt-cache epoch while keeping Layers A and B cached intact.

### 4.8 Live HUD Output Contract and Streaming UX

Responses must be engineered for reading while speaking, not reading like a chatbot transcript.

**Strict Structured Output Schema:**

```json
{
  "intent": "objection_handling",
  "headline": "Deployment risk: on-prem option",
  "answer": "We support single-tenant VPC and air-gapped Docker deployment with zero external telemetry. Typical security sign-off takes under two weeks.",
  "talking_point": "Offer to share our SOC2 architecture brief right after this call.",
  "source_ref": "security-faq.md",
  "confidence": "high",
  "expandable_detail": "Optional deeper context shown only if user clicks Expand."
}
```

**UX rules:**
- Stream tokens via SSE; render `headline` and `answer` immediately as they arrive.
- Hard constraints enforced in system prompt and schema validator: `headline` ≤ 8 words, `answer` ≤ 2 sentences, `talking_point` ≤ 1 concise line.
- **Cancellation:** If the conversation moves on to a new high-priority event while an older request is still streaming, abort the stale HTTP stream immediately (`AbortController` / Tokio `CancellationToken`) so the HUD never flashes outdated advice.
- **Offline resilience:** When the network drops, the HUD continues showing local transcript events, cached facts, and folder keyword matches with a subtle offline indicator.

---

## 5. Resource, Storage, and Latency Budgets

### 5.1 Memory and VRAM Budget (Reference Machine: 16 GB RAM / 6 GB VRAM)

All local ONNX sessions share a single `ort::Environment` to prevent duplicate allocators and thread pools.

| Component | Resident RAM | VRAM (DirectML) | Lifecycle Policy |
| --- | --- | --- | --- |
| Tauri 2 + WebView2 HUD (1 window) | ~140–210 MB | Shared | Always resident while running |
| Rust Core (`cpal` + `ringbuf` + `rubato` + AEC3 + SQLite + HTTP) | ~35–50 MB | 0 MB | Always resident |
| Silero VAD (2 ONNX instances, CPU 1T) | ~15 MB | 0 MB (CPU) | Resident during active session |
| Moonshine Small Streaming ONNX (CPU) | ~180–250 MB | 0 MB (CPU) | Loaded at session start; unloaded on session stop |
| MiniLM Local Gate Classifier ONNX (CPU) | ~40–60 MB | 0 MB (CPU) | Loaded at session start; unloaded on session stop |
| Parakeet TDT 0.6B (optional final pass) | ~350 MB | ~300 MB (DirectML) | Opt-in only; exclusive DirectML consumer on VAD end-of-speech |
| Qwen3-0.6B Q4 (`llama-server` sidecar, optional) | ~450 MB | 0 MB (CPU RAM, optional `--mlock`) | Resident for active session when enabled to avoid 500 ms–1.5 s cold starts; disabled in low-RAM mode |
| **Total Active Session (Default MVP)** | **~410–570 MB** | **0 MB** | Leaves GPU untouched; comfortably fits 16 GB RAM alongside Chrome/Meet |
| **Total Active Session (Full Local: Parakeet + Qwen3)** | **~1.2–1.4 GB** | **~300 MB** | Fits 16 GB RAM + 6 GB VRAM with zero DirectML contention |

### 5.2 Storage Layout (Preserving Constrained `C:` Drive)

All mutable data and model weights default to a configurable data root (set to `D:\Strat\` on the reference machine):

```text
D:\Strat\
├── models\
│   ├── vad\silero_vad_v6.onnx
│   ├── stt\moonshine-small-streaming-en\
│   ├── gate\strat-gate-minilm.onnx
│   └── llm\qwen3-0.6b-q4_k_m.gguf        (optional)
├── cache\
│   └── docs\                             (parsed text keyed by sha256)
├── data\
│   └── strat.sqlite                      (sessions, transcripts, telemetry)
└── logs\
    └── strat-YYYY-MM-DD.jsonl            (structured logs, rotated)
```

### 5.3 End-to-End Latency Budget (Fast Path: End of Speech → Readable HUD)

| Stage | Target (p50) | Target (p95) | Notes |
| --- | --- | --- | --- |
| Audio capture + `rubato` resample + AEC3 + 160→512 accum | 32 ms | 45 ms | 10 ms AEC3 framing accumulated to 32 ms (512-sample) Silero VAD chunks |
| Silero VAD endpointing | 400 ms | 600 ms | Tunable silence window (trade-off vs premature cuts) |
| Local STT finalisation (Moonshine Streaming) | 70 ms | 200 ms | Incremental encoding runs during speech |
| Level 1 + Level 2 Local Gate (ONNX CPU) | 30 ms | 75 ms | Skips LLM on ~70–85% of turns |
| Claude API TTFT (warm prompt cache, Fast profile) | 350 ms | 750 ms | Network + cached prefix processing |
| First readable line streamed to HUD | 200 ms | 400 ms | `headline` + first sentence |
| **Total (post-endpointing to actionable text)** | **~650 ms** | **~1,425 ms** | **~1.05 s p50 from actual silence start** |

---

## 6. Failure Modes, Resilience, and Security Baseline

### 6.1 Failure Modes and Graceful Degradation

| Failure Mode | Detection | Automatic Mitigation |
| --- | --- | --- |
| **Nahimic / driver blocks WASAPI loopback** | Zero energy frames or `cpal` stream open error on default render device | Surface explicit audio-source picker in HUD; log active render endpoint; support selecting physical Realtek endpoint directly; document Nahimic bypass. |
| **WASAPI loopback stops callbacks during silence** | Loopback `ringbuf` empty while mic frames arrive | Mic callback acts as master clock; feed 160 zero-filled samples into AEC3 far-end render stream so mic capture never stalls. |
| **Mic vs loopback hardware clock drift** | Loopback `ringbuf` fill level drifts above/below target watermark | Adaptive `rubato` resampling ratio nudged smoothly from buffer fill level to keep AEC3 reference phase-locked. |
| **`webrtc-apm.dll` missing or fails to load** | Dynamic library load check at startup | Degrade gracefully to capture without AEC3, log `WARN`, enable software speaker-dominance gate to reduce mic echo re-transcription. |
| **Silero VAD drifts deaf on long calls** | Stateful degradation after ~2.5 min steady noise | Periodic Pipecat-style `reset_states()` during confirmed silence windows. |
| **Local STT falls behind real time (RTF > 0.8)** | Rolling queue depth & processing-time monitor | Drop stale interim frames, warn user in HUD, offer 1-click switch to Cloud STT (Deepgram Nova-3). |
| **Claude API 429 / 5xx / timeout (> 8 s)** | Explicit per-request timeout + HTTP status check | Bounded retry (max 1 retry with jitter on Fast path; cancel if newer turn arrives); show concise error pill without freezing audio or HUD. |
| **Network drops mid-call** | Request failure / WebSocket disconnect | Continue local capture, local transcript, and local folder keyword lookup; reconnect automatically when online. |
| **Oversized knowledge folder (> 50k tokens)** | Pre-session token estimator | Block blind upload; show ranked file list with token counts and allow user to deselect files or accept deterministic truncation. |
| **User puts secrets (`.env`, private keys) in folder** | Denylist filename + basic secret pattern scan before snapshot | Auto-exclude denylisted paths; flag suspected secret strings before sending to remote LLM. |

### 6.2 Security and Privacy Baseline

- **Zero hardcoded secrets:** Anthropic, Deepgram, and search API keys are stored exclusively in **Windows Credential Manager** (via Rust `keyring` crate), never in plaintext config files or logs.
- **No PII in logs:** Structured logs record event types, latencies, token counts, and error codes, never raw transcript text, document contents, or API keys unless explicit local debug mode is enabled by the developer.
- **Explicit outbound boundaries:** Only finalised, gated turns + versioned folder snapshots leave the machine over TLS. No telemetry phone-home.
- **Local retention controls:** Sessions and transcripts stored in local SQLite with user-controlled retention (delete on close, 7-day, or manual purge).

---

## 7. Observability, Telemetry, and Evaluation

### 7.1 Structured Logging and Correlation

Every session receives a `session_id`; every finalised utterance receives a `turn_id` propagated from VAD → STT → Local Gate → Claude Request → HUD Render. Logs are emitted as JSON Lines (`tracing` + `tracing-subscriber` in Rust) with `ERROR / WARN / INFO / DEBUG` levels.

### 7.2 Diagnostics Metrics (Per Session)

| Metric | Purpose |
| --- | --- |
| `stt_latency_ms` (p50 / p95) & RTF | Verify local STT keeps pace with live speech |
| `gate_filter_rate` & `gate_abstain_rate` | Measure how much noise is blocked locally |
| `high_value_false_negative_rate` | Safety metric: missed objections/risks (offline eval) |
| `claude_calls_per_hour` | Remote API invocation frequency |
| `input_tokens`, `cache_creation_input_tokens`, `cache_read_input_tokens`, `output_tokens` | Direct prompt-caching economics |
| `cache_hit_ratio` & `cached_token_fraction` | Verify prefix invariance is working |
| `cost_per_meeting` & `cost_per_useful_insight` | Real unit economics |
| `hud_ttft_ms` & `end_to_end_latency_ms` (p50 / p95) | Live responsiveness |
| `cancelled_stale_requests` | Measure wasted in-flight generation |
| `cpu_percent`, `ram_mb`, `vram_mb` by module | Hardware footprint compliance |

### 7.3 Evaluation Suite (Required Before Tuning Thresholds)

Build a local replay harness using recorded dual-stream audio fixtures covering:
1. Short 1:1 sales / discovery call (15 min)
2. Long technical customer call (60 min, sparse complex questions)
3. Low-signal meeting full of filler and acknowledgements
4. Rapid-fire objections and follow-up questions
5. Call with heavy speaker bleed (stress-testing AEC3)
6. Call with network drop and recovery
7. Call where user edits a document in the knowledge folder mid-session
8. Call where user corrects a previously stated fact

Benchmark independently:
- Rules-only Gate vs MiniLM ONNX Gate vs MiniLM + Qwen3-0.6B fallback
- Moonshine Small Streaming vs Parakeet TDT (DirectML) vs Deepgram Nova-3
- 5-minute TTL vs 1-hour TTL across 15-min and 60-min fixtures
- Uncached vs Folder-Snapshot cached cost and TTFT

---

## 8. Architecture Decision Records (ADRs)

| ID | Decision | Rationale | Status |
| --- | --- | --- | --- |
| **ADR-001** | **Tauri 2 (Rust + WebView2)** instead of Electron | ~85× smaller installer (~4 MB vs ~350 MB), native Rust audio/ONNX threads without Node GC, first-class `contentProtected` (`WDA_EXCLUDEFROMCAPTURE`). | Accepted |
| **ADR-002** | **Windows-first native capture via `cpal 0.16` WASAPI loopback + `ringbuf` + `rubato` drift compensation + WebRTC AEC3 (mic master clock)** | Zero virtual drivers; adaptive resampling prevents AEC3 echo breakdown from hardware clock drift; zero-filling empty loopback frames prevents WASAPI silence stalls. | Accepted |
| **ADR-003** | **Silero VAD (ONNX, CPU 1T) per stream with 160→512 accumulator, 200–300 ms pre-speech buffer, and periodic state reset** | Aligns 10 ms AEC3 output to 32 ms VAD frames, avoids GPU PCIe overhead on 2 MB model, preserves speech onset syllables, and prevents long-call VAD deaf drift. | Accepted |
| **ADR-004** | **Local-first streaming STT (Moonshine Small Streaming on CPU, optional Parakeet TDT on DirectML) with Deepgram/AssemblyAI cloud fallback behind `AsrEngine` trait** | Sub-100ms local latency without Whisper's 30 s window; CPU/DirectML split prevents GPU command-queue contention and VRAM spikes on iGPUs / 6 GB GPUs. | Accepted |
| **ADR-005** | **Single shared `ort::Environment`; CPU EP for lightweight models (VAD, Moonshine, MiniLM) and DirectML reserved for heavy pass (Parakeet)** | Eliminates duplicate ONNX thread pools/allocators and keeps DirectML uncontended across NVIDIA, AMD, and Intel GPUs without CUDA packaging bloat. | Accepted |
| **ADR-006** | **Three-level Local Gate (Deterministic Rules → ONNX Encoder Classifier → Optional resident `llama-server` Qwen3-0.6B with GBNF grammar on abstention)** | Maximises filtering efficiency; keeping the optional 0.6B sidecar resident (optional `--mlock`) avoids 500 ms–1.5 s cold starts; GBNF guarantees valid routing JSON. | Accepted |
| **ADR-007** | **Minimalist Local Folder Snapshot + Provider Prompt Caching for MVP KB** | Eliminates vector DB, local embeddings, and chunking complexity for MVP. Deterministic, inspectable, and leverages 90–95% prompt cache read discounts. | Accepted |
| **ADR-008** | **Defer local vector RAG (`sqlite-vec` + FTS5 / `LanceDB`) to Phase 2** | Only introduce retrieval infrastructure when real user folders consistently exceed the 50k-token snapshot cap. | Accepted |
| **ADR-009** | **Claude API as primary remote reasoning provider behind a `ReasoningProvider` trait** | Strongest live reasoning + native 5m/1h prompt caching; trait prevents permanent vendor lock-in and keeps model IDs/pricing configurable. | Accepted |
| **ADR-010** | **Prefix-invariant 4-layer prompt layout with versioned snapshots** | Guarantees cache hits by keeping timestamps and request IDs strictly after breakpoints; mid-session edits create explicit new cache epochs (`v2`). | Accepted |
| **ADR-011** | **Strict glanceable card schema + SSE streaming + stale-request cancellation** | Live conversations require 2-second scanability; cancelling obsolete streams prevents conflicting HUD flashes. | Accepted |
| **ADR-012** | **Store models, parsed doc caches, and SQLite DB under configurable data root (`D:\Strat\`)** | Respects constrained `C:` system partitions and simplifies clean backup/uninstall. | Accepted |

---

## 9. Phased Implementation Plan

Introduce each subsystem independently against measurable baselines. Do not build every optimisation at once.

### Phase 1 – Native Shell & Audio Capture Spike (Week 1)
- **Objective:** Prove the two highest-risk Windows native primitives on the target hardware.
- **Work items:**
  1. Install Rust toolchain (`rustup`, MSVC Build Tools) with Cargo target/cache configured on `D:`.
  2. Scaffold Tauri 2 app with `contentProtected: true`, transparent HUD, `noRedirectionBitmap`, `WS_EX_NOACTIVATE`, and dynamic click-through toggle.
  3. Verify HUD invisibility in live Google Meet, Zoom, and OBS captures.
  4. Integrate `cpal 0.16` WASAPI loopback + mic dual-stream capture using `ringbuf`, adaptive `rubato` clock-drift compensation, mic-as-master-clock zero-fill during loopback silence, and 10 ms (160-sample) `webrtc-apm.dll` AEC3 processing.
  5. Test capture on Realtek SST with Nahimic enabled and disabled; verify clean 16 kHz mono `f32` WAV dumps for both `user` and `remote` across both silence and heavy speaker playback.
- **Exit criteria:** HUD invisible in Meet screen share; dual-stream audio never stalls during loopback silence; echo cancellation stays phase-locked over 15+ minute continuous run.

### Phase 2 – VAD & Real-Time Streaming STT Pipeline (Week 2)
- **Objective:** Achieve reliable, low-latency finalised utterances locally and via cloud fallback.
- **Work items:**
  1. Initialise a single shared `ort::Environment` for all ONNX models.
  2. Wire `silero-vad-rust` (two instances, CPU EP with 1 intra-op thread) behind a 160→512 sample accumulator buffer, 200–300 ms pre-speech onset ring buffer, and Pipecat-style periodic state-reset logic.
  3. Implement `AsrEngine` trait with Moonshine Small Streaming ONNX on CPU (primary), optional Parakeet TDT 0.6B exclusively on DirectML, and Deepgram Nova-3 WebSocket (fallback).
  4. Record 5–10 representative dual-stream audio fixtures for deterministic offline replay.
  5. Benchmark latency (p50/p95), onset syllable accuracy, WER, CPU %, RAM, and VRAM on the reference machine.
- **Exit criteria:** Local STT finalises speech in < 250 ms p95 with RTF < 0.5, zero clipped opening syllables, and clean cloud fallback with zero audio drop.

### Phase 3 – Folder Snapshot Manager & Cached Claude Streaming HUD (Week 3)
- **Objective:** End-to-end working Strat MVP (audio → transcript → folder-grounded Claude card streamed into stealth HUD).
- **Work items:**
  1. Build local folder picker, allowlist parser (`.md`, `.txt`, `.pdf`, `.docx`), denylist guard, `D:\Strat\cache\docs` cache, and deterministic versioned snapshot builder with 20k/50k token guardrails.
  2. Implement `ReasoningProvider` trait with Claude SSE client, 4-layer prefix-invariant prompt builder, and `cache_control` breakpoints (5m default + 1h toggle).
  3. Implement Level 1 deterministic filter + stale-request cancellation + manual hotkey trigger.
  4. Build minimal HUD card renderer enforcing the strict 2-sentence / 1-talking-point schema.
  5. Log full cache telemetry (`cache_read_input_tokens`, `cache_creation_input_tokens`, TTFT, cost per session).
- **Exit criteria:** Live 30-minute test call runs end-to-end; cache hit ratio > 80% after turn 2; p50 post-endpointing TTFT < 1.2 s; cards readable in < 2 seconds.

### Phase 4 – Local Gate Classifier & Rolling Context Compaction (Week 4)
- **Objective:** Cut unnecessary Claude calls without missing high-value conversational events.
- **Work items:**
  1. Label 200+ turns from Phase 2 fixtures across Strat event types (`ignore`, `objection`, `question`, `commitment`, `fact`, `risk`, `info_gap`).
  2. Fine-tune and export compact ONNX encoder classifier (MiniLM/DistilBERT); integrate as Level 2 Gate with calibrated confidence thresholds and abstention routing.
  3. Implement rolling hierarchical context + budget-triggered compaction with transcript turn provenance.
  4. Benchmark rules-only vs ONNX encoder (shared `ort::Environment`) vs optional resident `llama-server` sidecar (`Qwen3-0.6B` Q4 with GBNF grammar and optional `--mlock`) on false-negative rate, latency, and cost per useful insight.
- **Exit criteria:** ≥ 65% reduction in unnecessary Claude calls compared to Phase 3 baseline with < 5% false-negative rate on high-value objections/questions.

### Phase 5 – Hardening, Packaging & Phase 2 Readiness (Week 5)
- **Objective:** Ship a reliable Windows installer ready for daily real-world calls.
- **Work items:**
  1. Migrate API key storage to Windows Credential Manager; audit logs to confirm zero PII/secret leakage.
  2. Test offline degradation, network reconnect, mid-session folder edits (Snapshot v2), and 60-minute memory stability (no leaks, VAD never goes deaf).
  3. Build signed NSIS installer via Tauri bundler; verify fresh install footprint and model download flow to user-selected directory.
- **Exit criteria:** 60-minute endurance call completes with stable RAM (< 650 MB), zero crashes, verified stealth on Meet/Zoom, and documented unit economics.

---

## 10. References

1. **Tauri 2 Window API & Content Protection:** https://v2.tauri.app/reference/javascript/api/namespacewindow/
2. **Tauri `tao` Windows `WDA_EXCLUDEFROMCAPTURE` Implementation:** https://github.com/tauri-apps/tao/blob/dev/src/platform_impl/windows/window.rs
3. **Microsoft Win32 `SetWindowDisplayAffinity`:** https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity
4. **Subcue `tauri-plugin-system-audio` (cpal 0.16 WASAPI Loopback + WebRTC AEC3):** https://github.com/Subcue/tauri-plugin-system-audio
5. **cpal WASAPI Loopback Implementation:** https://github.com/RustAudio/cpal/blob/master/src/host/wasapi/device.rs
6. **Silero VAD Rust ONNX (`silero-vad-rust`):** https://github.com/sheldonix/silero-vad-rust
7. **Moonshine Voice Streaming ASR (MIT):** https://github.com/moonshine-ai/moonshine
8. **Rust ASR Orchestration (`transcribe-rs` / `dictata-engine`):** https://github.com/cjpais/transcribe-rs and https://github.com/AntoineChatry/DictataEngine
9. **Anthropic Prompt Caching Documentation:** https://platform.claude.com/docs/en/build-with-claude/prompt-caching
10. **Anthropic API Pricing:** https://platform.claude.com/docs/en/about-claude/pricing
11. **Deepgram Streaming Latency Guide:** https://developers.deepgram.com/docs/measuring-streaming-latency
12. **AssemblyAI Streaming Benchmarks:** https://www.assemblyai.com/docs/streaming/benchmarks
13. **Qwen3-0.6B Model Card:** https://huggingface.co/Qwen/Qwen3-0.6B
14. **llama.cpp Server Documentation:** https://github.com/ggml-org/llama.cpp/tree/master/tools/server

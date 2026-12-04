# P0-F reuse note

Candidates: `reqwest` with `eventsource-stream`, an Anthropic Rust SDK.

Decision: ADOPT `reqwest` (rustls) and parse SSE `data:` lines. The official SDK was not required for cache breakpoints: the request body sets `cache_control` on layer A and layer B. Layer D holds `turn_id` and the timestamp. Tests assert those never appear in A or B.

The card schema (8 words, 2 sentences, one talking-point line) is validated in `strat-core` before the HUD will treat a payload as a card. A newer high-priority turn cancels via `CancellationToken`.

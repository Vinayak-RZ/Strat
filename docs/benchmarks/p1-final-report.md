# P1 report

The daily-driver logic that can run without a GPU or a live call is in `strat-core`:

- PDF literal and DOCX text extraction.
- Snapshot version bump for a mid-session edit.
- MiniLM policy: confidence under the threshold routes to `claude_fast` (`apply_classifier`).
- Call reduction helper. A 100-to-30 example is 70%, which clears the 65% bar; the real rate still has to be measured on labeled turns.
- 1-hour TTL only when the long-meeting flag is on and the snapshot is at least 2,000 tokens.
- Fact correction replaces the text anchored to a turn id.
- Session cost uses the 1.25x cache write and 0.05x cache read multipliers.

Not measured on hardware in this run: Parakeet VRAM, a 60-minute RAM trace under 650 MB, the NSIS install on a clean machine, and the eight live audio fixtures. Anonymized behavior is covered by the unit tests instead of storing voice. The unsigned NSIS target is set in `src-tauri/tauri.conf.json`.

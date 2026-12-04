# P0-E reuse note

Candidates: `walkdir`, `sha2`, a token estimator, `pdf-extract`, `docx-rs`.

Decision: ADOPT `sha2` for content hashes. The walker is a single-directory read in the shell for P0 (one selected folder, no recursion into `node_modules`). Token estimate is characters divided by 4, which is stable and local. PDF literals and DOCX `w:t` runs are extracted with `zip` plus a small scanner so the portable crate stays free of native PDF engines. That is INSPIRE from the usual parsers, not a full layout engine. P1 profiles and snapshot versions sit in the same module: a file change builds version N+1 and leaves the previous body untouched.

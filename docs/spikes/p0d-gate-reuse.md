# P0-D reuse note

Candidates: small string-distance crates (`strsim`) for near-duplicate suppression.

Decision: WRITE the rules. The product policy (acknowledgements, user monologue, 1.5 s burst merge, 8 s duplicate cooldown, force-trigger) is Strat-specific. Normalization is whitespace and case, which does not need a crate. `strsim` would fuzzy-match different objections into one drop. That is the wrong failure.

Tests cover acks, partials, duplicates, bursts, commitments, and classifier abstention. Abstention routes to `claude_fast`.

# Strat

**Outthink the room live.**

Strat is your real-time strategic edge in high-stakes conversations. It understands the live conversation, understands your context, and delivers glanceable strategic guidance while the moment is still happening.

## Context file

Strat reads one folder, `D:\Strat\context`, and sends those files to Claude with the live turn. Put a single `context.md` there. Give the prompt below to an agent that already knows the business, the deal, or the room this product is being used in. It should write that file and nothing else.

```text
You know this business, this deal, or this room. Write one Markdown file and save it as D:\Strat\context\context.md. Strat will attach that file to a live conversation and must answer in one short card. If a fact is not in the file, Strat is required to say the folder does not support the claim. Do not invent.

Write stable prose. No secrets, passwords, API keys, customer lists, or private message dumps. No "cheating" or "unfair advantage" framing. If you do not know a number, write "unknown" and what would confirm it.

Use these headings, in this order, and keep each one short enough to scan:

# context.md
One line on what this file is for, and the date you wrote it.

## Offer
What is being sold or decided, who it is for, and what "done" looks like.

## Facts you may say out loud
Prices, timelines, deployment options, security proof, limits, and named commitments. One fact per bullet. Include the unit and the condition. Example: "List price is 30 per seat per month, annual contract."

## Objections and the true reply
The pushes a buyer, interviewer, or counterparty is likely to make, and the reply that is actually true. One objection per bullet, then the reply in the same bullet.

## Do not claim
Statements that would be false, premature, or out of policy.

## Open
Questions still unanswered, and who owns the answer.

The file name must stay context.md. Strat cites that name on the card.
```

## Documentation

- [Handover for Agents](HANDOVER.md) – Start here if picking up Strat. What to do next, how to do it, what to avoid, and open decisions.
- [Technical Architecture v1.0](Strat_Technical_Architecture_v1.0.md) – Finalised Windows-native architecture (Tauri 2, Rust, cpal WASAPI loopback, local-first STT, Local Gate, minimalist folder-snapshot prompt caching, and Claude streaming HUD).
- [Optimization Architecture Addendum v0.2](Strat_Optimization_Architecture_Addendum_v0.2.md) – Detailed cost, latency, prompt-caching, and local gating optimisation reference.

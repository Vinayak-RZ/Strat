# Strat

**Outthink the room live.**

Strat is your real-time strategic edge in high-stakes conversations. It understands the live conversation, understands your context, and delivers glanceable strategic guidance while the moment is still happening.

## Context file

Strat reads one folder, `D:\Strat\context`, and sends those files with the live turn. Put a single `context.md` there. Give the prompt below to an agent that already knows the business. The file it writes is the master document: long enough that another agent can understand the company and walk into a room ready to impress.

```text
You already know this business. Write its master document and save it as D:\Strat\context\context.md. Nothing else.

Write it the way a sharp marketer writes the one document they want every seller, founder, interviewer, or advisor to have memorized. The reader of this file should come away wanting to tell someone else about the company. Lead with the strongest true version of every point. Show the advantage. Make the offer feel inevitable for the right person. Prefer lines a human could say out loud and sound proud, specific, and prepared.

This is a general business. Do not assume an industry, a product shape, or a meeting type. Sell, raise, hire, advise, negotiate, or teach, whichever this company actually does. Use the company's own names, buyers, numbers, and proof.

Tie every boast to something real. If you were not given a number, a customer, or a proof point, do not invent one. Write "not confirmed" and what would confirm it. Leave out secrets, passwords, keys, raw customer lists, and private message dumps.

Write the full document, not a one-page teaser. Under each heading, write enough that a stranger understands that part of the business. Several short paragraphs or a dense set of bullets. Aim for a master doc a new teammate could study, roughly 2,000 to 6,000 words, and stop before it becomes a dump of everything ever written.

Use these headings, in this order:

# context.md
The company name, the date you wrote this, and one boastful sentence a person could open with.

## The promise
The single claim this company wants the world to remember. Then the longer version: what changes for the customer, the candidate, the investor, or the room when this company is the one they choose.

## Who we are
What the company is, where it came from, why it exists, and why the people behind it are the ones who should be trusted with this problem. Make the origin feel like an advantage.

## Who it is for
The buyer, user, or counterparty. The situation they are in when they need this. Who gets the most from it. Who it is not for, said in a way that makes the right person feel chosen.

## The problem, in their words
How the person across the table describes the pain, the risk, the missed chance, or the status quo. Then why the usual alternatives leave that pain in place.

## What we do
The offer in plain language, then the fuller picture: what the customer actually gets, how it shows up in their work, and what "this worked" looks like.

## Why we win
The advantage, stated hard. What this company does that the alternatives do not. Speed, proof, taste, access, price, risk removed, status conferred, or whatever the real edge is. Write the contrast so a listener can repeat it.

## Proof
Numbers, names, before-and-afters, quotes, timelines, and artifacts that make the advantage believable. One proof point per bullet. Include the unit and the condition. Skip any proof you cannot stand behind.

## How it works
The path from first conversation to a result. Steps, time, who does what, and where the experience feels unusually good.

## The offer and the commercial terms
Packages, price, timeline, what is included, what is extra, and the terms a person should be ready to say. If price is unconfirmed, say so and give the strongest confirmed framing around value.

## The story we tell
The narrative in the order a great marketer would tell it: the world before, the break, the company, the result, the reason to act now.

## Lines worth saying
Short sentences, claims, and answers that sound impressive and are true. These are the lines a person should be able to lift into a live conversation.

## Objections and the strongest reply
The pushes a skeptical listener will make. For each one, the reply that keeps the advantage and answers the real fear. One objection and one reply per bullet.

## Against the alternatives
How a confident person should talk about competitors, substitutes, or doing nothing. The difference, the reason it matters, and the line that closes the comparison without sounding petty.

## The people
Who a listener meets, why they are credible, and what they personally stand behind.

## What we will not pretend
Only the claims that would be false. Keep this list short. The rest of the document should spend its energy on what the company can proudly say.

## Still open
Facts the room may ask for that are not confirmed yet, and who can confirm them.

The file name must stay context.md.
```

## Documentation

- [Handover for Agents](HANDOVER.md) – Start here if picking up Strat. What to do next, how to do it, what to avoid, and open decisions.
- [Technical Architecture v1.0](Strat_Technical_Architecture_v1.0.md) – Finalised Windows-native architecture (Tauri 2, Rust, cpal WASAPI loopback, local-first STT, Local Gate, minimalist folder-snapshot prompt caching, and Claude streaming HUD).
- [Optimization Architecture Addendum v0.2](Strat_Optimization_Architecture_Addendum_v0.2.md) – Detailed cost, latency, prompt-caching, and local gating optimisation reference.

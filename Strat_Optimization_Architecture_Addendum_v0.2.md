# Strat --- Optimization Architecture Addendum

## Local Decision Model, Claude API, Prompt Caching, and Resource Efficiency

**Document version:** 0.2 addendum\
**Date:** 1 December 2026\
**Status:** Proposed architecture; requires benchmarking\
**Applies to:** Product & Technical Source of Truth v0.1\
**Changelog:** Product rename SecondSeat → Strat; positioning updated to strategic decision support for high-stakes conversations.

This addendum extends the Strat source of truth. It does not
replace the product thesis or MVP scope. It refines the intelligence
pipeline around aggressive cost, latency, bandwidth, and local-resource
optimization.

Strat is positioned as strategic thinking support: it helps someone
think through a live situation rather than merely transcribing it. The
optimization architecture below must serve that job — selective
reasoning under time pressure — without restricting the product to
sales calls or meetings as its only domain.

------------------------------------------------------------------------

# 1. Optimization thesis

Strat should not be implemented as a continuously running pipeline
that sends every transcript update to a large language model.

It should be a **local-gated, cache-first, event-driven intelligence
system**.

The core rule is:

> Use the cheapest reliable mechanism that can complete the current
> task. Escalate to a larger model only when the expected value of
> additional reasoning justifies its cost and latency.

The optimization goals are:

1.  Minimize unnecessary Claude API calls.
2.  Reuse stable context across calls through provider prompt caching.
3.  Avoid repeated retrieval and repeated answers through local caches.
4.  Keep local inference small, selective, and interruptible.
5.  Avoid processing partial transcripts and silence unnecessarily.
6.  Keep all queues, buffers, and context windows bounded.
7.  Preserve answer quality and avoid missing high-value conversational
    events.

Optimization must not be measured only by the percentage of requests
filtered. A missed high-stakes objection, risk, or decision point may
be more costly than an unnecessary model call.

# 2. Revised intelligence architecture

## 2.1 Three-level pipeline

### Level 1 --- Deterministic event filtering

No generative model is required for: - Voice activity and utterance
completion signals. - Partial transcript suppression. - Duplicate
transcript detection. - Source attribution when microphone and loopback
are distinct. - Cooldowns and event deduplication. - Obvious
low-information acknowledgements. - Queue management and cancellation.

### Level 2 --- Local decision model

A small local model or classifier determines: - Whether a finalized
utterance is meaningful. - Whether it is a question, objection,
commitment, new fact, opportunity, or information gap. - Whether local
retrieval is sufficient. - Whether Claude is required. - Whether current
web information is needed. - Which context categories should be
retrieved. - Whether an existing answer may be reusable.

### Level 3 --- Claude API

Claude is used for tasks where language understanding and reasoning add
meaningful value: - Nuanced objection analysis. - Complex technical or
commercial questions. - Strategic response recommendations. - Multi-step
reasoning. - Synthesis of retrieved evidence. - Research synthesis. -
Ambiguous or high-stakes conversational turns.

Claude should not receive every audio frame or every partial transcript.

## 2.2 Local Gate output contract

The local decision component should return a compact, schema-constrained
object. For example:

``` json
{
  "event_type": "objection",
  "priority": "high",
  "route": "claude_fast",
  "context_categories": [
    "product_capabilities",
    "customer_history"
  ],
  "web_search": false,
  "deduplication_key": "deployment-risk",
  "confidence": 0.91
}
```

This is illustrative. Confidence must be calibrated against an
evaluation set before being used as a hard routing threshold.

Suggested route values: - `ignore` - `update_session_state` -
`local_retrieval` - `local_answer` - `claude_fast` - `claude_deep` -
`web_research_then_claude`

The Local Gate must support abstention. If it is uncertain, it should
route conservatively rather than silently discard a potentially
important event.

## 2.3 Recommended cascade

Use three stages:

1.  Deterministic rules and cheap signal processing.
2.  A compact encoder classifier for frequent event classification.
3.  A small generative model only for ambiguous or context-dependent
    routing decisions.

A generative model should not be loaded and invoked continuously merely
because it is local. Its CPU, memory, thermal, and battery costs must be
measured.

# 3. Local model candidates

These are candidates for experiments, not final selections.

## 3.1 Qwen3-0.6B

A small generative model worth testing for: - Structured event
classification. - Routing decisions. - Ambiguous intent resolution. -
Strict JSON output.

Potential runtime: llama.cpp with a GGUF quantized model.

The model card documents a 0.6B parameter model and support in local
inference ecosystems including llama.cpp. Model quality on Strat's
actual routing tasks remains unverified.

Reference: https://huggingface.co/Qwen/Qwen3-0.6B

## 3.2 Phi-4-mini-instruct

A larger candidate for comparison where more nuanced language
understanding may justify additional resource usage.

Reference: https://huggingface.co/microsoft/Phi-4-mini-instruct

## 3.3 Small encoder classifier

Benchmark a MiniLM/DistilBERT-class encoder fine-tuned on Strat
event labels. An encoder classifier may be materially cheaper than
autoregressive generation for frequent classification.

Possible deployment: ONNX Runtime with CPU execution and quantization,
subject to compatibility and performance testing.

## 3.4 Runtime recommendation

Prototype llama.cpp as an optional local inference sidecar or native
library integration. Its server supports CPU/GPU inference, quantized
models, schema-constrained JSON, and monitoring endpoints.

Reference:
https://github.com/ggml-org/llama.cpp/tree/master/tools/server

Keep the Local Gate interface independent of the selected runtime. The
rest of Strat should not know whether routing was performed by
rules, ONNX, llama.cpp, or another engine.

## 3.5 Evaluation criteria

Compare candidates on: - Event classification precision and recall. -
False negatives on high-value events. - False positives per meeting
hour. - Routing accuracy. - Structured output validity. - Median and p95
inference latency. - RAM footprint. - CPU utilization. - Battery
impact. - Model load and unload time.

The preferred model is the smallest model that meets the required
quality threshold. Do not select a model based on general benchmark
rankings alone.

# 4. Claude API as the primary remote reasoning provider

Claude API is the proposed primary remote reasoning provider.

The architecture should still define a provider abstraction so that the
product is not permanently coupled to one API.

Use different reasoning profiles: - **Fast:** concise analysis and
recommendations for routine high-value events. - **Deep:** complex
technical, commercial, or strategic reasoning. - **Research synthesis:**
combine retrieved web sources with the conversation and company context.

Choose actual Claude model IDs after checking current API availability,
price, latency, context limits, and quality. Model identifiers and
pricing should be configuration, not hard-coded product assumptions.

# 5. Prompt caching strategy

## 5.1 Important distinction

Anthropic prompt caching is provider-managed prefix reuse. The client
still sends a request containing the prompt history. The API recognizes
a matching prefix and reuses cached processing, billing cache-read
tokens at a reduced rate.

It does not mean the client can literally transmit only the newly
appended tokens. It reduces repeated input processing and input-token
cost; it does not automatically eliminate request payload transmission
or context-window usage.

Official documentation: -
https://platform.claude.com/docs/en/build-with-claude/prompt-caching -
https://platform.claude.com/docs/en/about-claude/pricing

## 5.2 Prompt layout

Structure requests in this order:

### Layer A --- Stable system prefix

-   Strat system instructions.
-   Output schemas.
-   Grounding and uncertainty rules.
-   Tool definitions.
-   General conversational analysis framework.

### Layer B --- Session context snapshot

-   Meeting objective.
-   Relevant company/product context.
-   Customer profile.
-   Relevant retrieved documents.
-   Applicable constraints.

### Layer C --- Conversation history

-   Prior finalized turns.
-   Important decisions.
-   Compact meeting summary.
-   Relevant assistant outputs.

### Layer D --- Current request suffix

-   Latest finalized utterance.
-   Local Gate decision.
-   Current task.
-   Newly retrieved evidence that is specific to this request.

Place cache breakpoints at stable boundaries. Keep changing values such
as timestamps, request IDs, and current utterances after the relevant
cache breakpoint.

## 5.3 Prefix invariance

Prompt caching relies on exact prefix matching. Any change before a
breakpoint can invalidate later cached prefixes.

Implementation requirements: - Deterministic serialization. - Stable
ordering of tools and prompt blocks. - Stable system instructions. - No
per-request timestamps in the stable prefix. - No random identifiers in
cached content. - Versioned context snapshots. - Append-only
conversation history wherever practical. - Explicit cache breakpoint
management. - Cache usage telemetry.

A session-context change should create a new context version rather than
silently mutating earlier prompt content.

## 5.4 TTL strategy

Anthropic documents 5-minute and 1-hour prompt cache TTLs.

Initial policy: - Use 5-minute TTL for continuously active meetings
where requests recur inside the cache window. - Consider 1-hour TTL for
workloads where requests sharing a prefix are expected to be separated
by more than 5 minutes but less than an hour. - Do not cache one-off
prompts without a reusable prefix. - Do not send artificial keep-alive
requests until telemetry proves that they are economical.

The 5-minute cache write premium and 1-hour cache write premium differ.
Cache reads are discounted, with the exact multiplier depending on the
model and current pricing. Recheck the official pricing page before
release.

## 5.5 Cache economics

For a simplified example, suppose a request has 10,000 stable cached
tokens and 100 new tokens.

If cache reads cost 0.1 times normal input pricing: - Uncached input
equivalent: 10,100 tokens. - Warm-cache input equivalent: 1,000 + 100 =
1,100 tokens.

This is approximately an 89.1% reduction in input-token-equivalent cost
for that request.

This example excludes cache writes, cache misses, output tokens, other
API calls, and model-specific pricing differences. It is not an estimate
of total meeting cost.

## 5.6 Cache telemetry

Capture from each Claude response: - `input_tokens` -
`cache_read_input_tokens` - `cache_creation_input_tokens` - Cache
creation breakdown by TTL, when supplied. - `output_tokens` - Model
ID. - Request latency. - Session ID. - Context version. - Cache
strategy.

Calculate: - Cache hit ratio. - Cached-token fraction. - Cache-write
cost. - Cache-read cost. - Cost per meeting. - Cost per useful
insight. - Cost per session minute.

Do not optimize cache hit ratio in isolation. A high hit ratio with an
unnecessarily huge prompt can still be expensive.

# 6. Local caching architecture

Prompt caching is one layer. Strat should also maintain local
caches.

## 6.1 Session context cache

Stores: - Current meeting objective. - Compact conversation state. -
Important facts and constraints. - Open questions and commitments. -
Relevant participant and company context.

Use versioned snapshots. Update incrementally rather than reconstructing
the entire state from the transcript on every turn.

## 6.2 Retrieval cache

Cache retrieval results using: - Query representation. - Source
identifier. - Source content hash or version. - Connector identity. -
Permission scope. - Retrieval configuration.

Invalidate or refresh results when the source changes or permissions are
revoked.

## 6.3 Semantic response cache

Reuse previous answers only when the new request is sufficiently similar
and the relevant context remains equivalent.

A cache key should account for: - Normalized question. - Relevant
conversation context. - Company/product knowledge version. -
Customer-specific constraints. - Source versions. - Intended answer
type.

Do not use semantic similarity alone as proof that two questions have
the same answer.

Prefer caching stable factual answers over dynamic strategic
recommendations.

## 6.4 Local model cache

Keep model weights on disk and load them only when needed or when the
user's hardware and settings justify keeping them resident.

Avoid loading multiple local models unnecessarily. Consider an explicit
unload policy after an idle interval, informed by measured load latency
and memory pressure.

# 7. Rolling hierarchical meeting context

The complete transcript should be stored locally according to retention
settings. It should not be sent in full to Claude on every turn.

Maintain:

1.  Full session history, locally.
2.  Compact meeting summary.
3.  Recent finalized turns.
4.  Important facts and constraints.
5.  Decisions and commitments.
6.  Relevant retrieved context.
7.  Current request.

The context builder should select only the material relevant to the
current task.

## 7.1 Context compaction

When the active conversation context becomes too large: - Create a new
compact state snapshot. - Preserve important facts and their
provenance. - Preserve unresolved questions and commitments. - Retain
transcript references for traceability. - Start a new prompt-cache
epoch. - Avoid repeatedly summarizing already summarized content.

Compaction should be triggered by context budget and relevance, not by
arbitrary short timers.

The local transcript remains the source of truth for what was said. A
generated summary is a derived representation and must be correctable.

# 8. Revised end-to-end runtime flow

``` text
OS audio capture
      |
      v
VAD + bounded buffers
      |
      v
Streaming transcription
      |
      v
Finalized transcript event
      |
      v
Deterministic filter
      |
      v
Local classifier / Local Gate
      |
      +---- Ignore low-value event
      |
      +---- Update local session state
      |
      +---- Local retrieval / cached answer
      |
      +---- Claude fast reasoning
      |
      +---- Web research + Claude synthesis
      |
      +---- Claude deep reasoning
                    |
                    v
             Insight validation
                    |
                    v
               Private HUD
                    |
                    v
           Local session and memory update
```

Important runtime rules: - Do not block audio capture on any downstream
operation. - Do not invoke Claude for partial transcript revisions. -
Cancel stale reasoning tasks when the conversation has materially moved
on. - Deduplicate repeated events. - Use bounded queues and timeouts. -
Keep deep reasoning asynchronous. - Make the HUD useful even when the
network is unavailable.

# 9. Additional cost and latency optimizations

## 9.1 Reduce output tokens

-   Request concise structured output.
-   Use a strict schema.
-   Avoid long explanations in live mode.
-   Generate expanded explanations only when requested.

## 9.2 Selective retrieval

-   Retrieve only the relevant documents.
-   Limit excerpt sizes.
-   Deduplicate overlapping excerpts.
-   Cache stable retrieval results.
-   Preserve source references rather than repeatedly embedding entire
    documents in prompts.

## 9.3 Request coalescing

If several transcript events occur in quick succession: - Merge related
events. - Avoid launching multiple equivalent Claude requests. -
Prioritize the newest meaningful state. - Cancel obsolete requests where
safe.

## 9.4 Speculative preparation

The system may prefetch likely context locally while the user is
speaking. It should not automatically spend significant Claude tokens on
speculative answers.

For example, if the Local Gate detects a product integration question,
it can retrieve relevant integration documentation before deciding
whether Claude is required.

## 9.5 Separate research from reasoning

Search results should be retrieved asynchronously. Claude should receive
a small, relevant evidence set rather than entire web pages.

## 9.6 Avoid unnecessary model initialization

-   Keep the inference runtime optional.
-   Avoid loading local models during idle periods unless warm-start
    latency justifies it.
-   Use a single small routing model where possible.
-   Do not load an embedding model and a generative model if a simpler
    index lookup will suffice.

# 10. Performance and cost evaluation

Add the following measurements to the diagnostics subsystem.

  Metric                             Purpose
  ---------------------------------- -------------------------------
  Claude calls per meeting hour      API usage frequency
  Claude input/output tokens         Direct token consumption
  Cache read/write tokens            Prompt-cache economics
  Cache hit ratio                    Prefix reuse effectiveness
  Local Gate precision/recall        Routing quality
  High-value event false negatives   Safety of filtering
  Useful insights per meeting hour   Product utility
  Cost per useful insight            Economic efficiency
  Median and p95 insight latency     Responsiveness
  Retrieval cache hit ratio          Repeated retrieval efficiency
  CPU and RAM by module              Resource footprint
  Network bytes per meeting hour     Bandwidth
  Cancelled/stale requests           Wasted work

## 10.1 Required evaluation scenarios

-   A short one-on-one sales call.
-   A long technical customer call.
-   A meeting with frequent acknowledgements and little substantive
    content.
-   A meeting with repeated questions.
-   A meeting with multiple objections.
-   A meeting requiring current web research.
-   A meeting with changing customer requirements.
-   A meeting with network interruptions.
-   A meeting with long pauses.
-   A meeting where the user corrects a previously stored fact.

Compare: - No Local Gate versus Local Gate. - Rules-only versus encoder
classifier versus small generative model. - No prompt cache versus
5-minute cache versus 1-hour cache. - Full transcript context versus
rolling context. - No semantic cache versus validated semantic cache.

The winner must be selected on overall quality, cost, latency, and
resource consumption.

# 11. Revised architectural decisions

  -------------------------------------------------------------------------
  ID                      Decision                  Status
  ----------------------- ------------------------- -----------------------
  O-001                   Use a local-first         Proposed
                          event-driven intelligence 
                          pipeline                  

  O-002                   Add a deterministic       Proposed
                          filtering stage before    
                          any LLM                   

  O-003                   Add a small local         Proposed
                          decision component        

  O-004                   Benchmark an encoder      Proposed
                          classifier before         
                          defaulting to a           
                          generative local model    

  O-005                   Evaluate Qwen3-0.6B as a  Experiment
                          local routing candidate   

  O-006                   Use Claude API as the     Proposed
                          primary remote reasoning  
                          provider                  

  O-007                   Abstract the reasoning    Proposed
                          provider to avoid         
                          permanent vendor lock-in  

  O-008                   Implement Anthropic       Proposed
                          prompt caching with       
                          stable prefix boundaries  

  O-009                   Use 5-minute cache by     Proposed
                          default for active        
                          meeting traffic, subject  
                          to telemetry              

  O-010                   Add local session,        Proposed
                          retrieval, and semantic   
                          response caches           

  O-011                   Store full transcript     Proposed
                          locally and send only     
                          relevant context          

  O-012                   Maintain versioned        Proposed
                          context snapshots and     
                          append-only turn history  

  O-013                   Add                       Proposed
                          cost-per-useful-insight   
                          and cache telemetry       

  O-014                   Keep local model          Proposed
                          inference optional and    
                          resource-aware            
  -------------------------------------------------------------------------

# 12. Implementation sequence for optimization

1.  Build the audio-to-transcript pipeline and establish a baseline.
2.  Add deterministic filtering and event deduplication.
3.  Record representative conversation fixtures.
4.  Implement a rules-only Local Gate.
5.  Benchmark an encoder classifier and Qwen3-0.6B against the same
    fixtures.
6.  Integrate Claude behind a provider interface.
7.  Implement stable prompt construction and prompt-cache telemetry.
8.  Add session context snapshots and rolling context.
9.  Add retrieval caching.
10. Add carefully validated semantic response caching.
11. Profile CPU, RAM, network, latency, and cost.
12. Tune routing thresholds using actual false-positive and
    false-negative results.

Do not implement every optimization at once. Establish a measurable
baseline and introduce each optimization independently so its effect is
attributable.

------------------------------------------------------------------------

# 13. References

1.  Anthropic --- Prompt caching:
    https://platform.claude.com/docs/en/build-with-claude/prompt-caching
2.  Anthropic --- Pricing:
    https://platform.claude.com/docs/en/about-claude/pricing
3.  Qwen --- Qwen3-0.6B model card:
    https://huggingface.co/Qwen/Qwen3-0.6B
4.  Microsoft --- Phi-4-mini-instruct model card:
    https://huggingface.co/microsoft/Phi-4-mini-instruct
5.  llama.cpp --- Server documentation:
    https://github.com/ggml-org/llama.cpp/tree/master/tools/server

All model choices, performance targets, and cost expectations require
validation on the actual target hardware and current provider pricing.

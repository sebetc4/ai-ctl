# Measuring the LLM Stack

How ai-ctl's LLM stack is measured: what a comparison holds fixed, the measures and how
`ai-ctl bench run` takes them through the gateway, and how its GPU and memory readings read. The
engine, the models and their settings are in [stack.md](stack.md); the command's arguments, its
output and its saved runs in [commands.md](commands.md#bench). What the models and engines compared in
December 2026 gave is in [bench-results.md](bench-results.md).

---

## What Is Compared

Compare **engine + model + quantization** pairs, never engines alone: a Q4_K_M GGUF and an NVFP4
checkpoint are neither the same weights nor the same quality. The same goes for runtimes: compare a
native build and an image on the same model and flags.

## The Measures

| Measure | How | Why |
|---|---|---|
| Generation, 1 request | tok/s at 8K, 32K and 64K of context and at the context's limit | The real sequential case |
| Prefill | tok/s on a fresh 40K prompt | The cost of a new agent |
| Cache effect | TTFT at turn 1 against turns 5–10 of one session | Checks the reuse (`timings.cache_n`) |
| MTP | Throughput with `spec-draft-n-max` from 1 to 4, acceptance rate | Find the best setting |
| VRAM | Peak from NVML + `--fit` logs | Nothing may be moved to the CPU |
| Stability | 1 h of continuous agentic session | Laptop thermals, leaks, crashes |
| Quality | Success rate on 10–20 real tasks, % of valid tool calls and JSON | The only criterion that counts in the end |

`/metrics` needs llama-server to run with `--metrics`, which ai-ctl adds to every entry; Basalt always
serves it, in Prometheus's format when asked `?format=prometheus`, as the bench asks both. Through the
gateway, it is reached at `/upstream/<model>/metrics`, like `/tokenize`, `/detokenize` and `/slots`.

## What the Bench Takes

`ai-ctl bench run` measures the first five through the gateway, the MTP setting being an edit of
the inventory and one run per value; the `--fit` logs are read in the gateway's log. A request that
must miss the prompt cache sends `cache_prompt: false`, which makes llama-server evaluate the prompt
whole (`n_past = 0` in `tools/server/server-context.cpp`), so that two runs can send the same
prompts. Such a request comes after an unmeasured one, the same prompt cut to a quarter. With
`--cache-ram`, a slot given a prompt that keeps less than half of its context first saves that
context into the RAM cache, unless it is there already, and one given a prompt that shares no more
than 10 % with its own (`--slot-prompt-similarity`) also saves it and may load a cached context in
its place (`get_available_slot` in the same file). Left in the measure, the save cost 0.9 to 2.6 s
to the first repetition of a scenario on the 27B and nothing to the next ones. The quarter pays it,
and leaves in the slot a prompt the fresh one shares a quarter with and keeps whole, so that the
fresh request neither saves nor loads a context. Stability and quality are outside the bench.

The prompts are cut from the corpus by the model's own tokenizer: `/tokenize` gives the corpus's
ids, and `/detokenize` the text of the ids a prompt takes, on llama-server as on Basalt, which give
the same ids and the same text (probes of 2026-12-20, roadmap `basalt-adoption`). A fresh request
that takes a token from the cache, its `timings.cache_n` above 0, fails the run: its measure would
be another request's.

## Basalt

Basalt is measured with the same scenarios and the same prompts, through the same routes, but reads
neither `cache_prompt` nor `ignore_eos` (v0.10.0), which its requests leave out. Two things differ,
decided on 2026-12-20 (roadmap `basalt-adoption`) on probes of both models through the gateway.

- **A fresh prompt.** Basalt takes a prompt from its cache only when it continues a conversation it
  holds: the one in its slot, or the one it parked in RAM when a prompt that continued neither
  displaced it. A prompt that shares only the system prompt, or the beginning of the slot's, reads
  whole. So the request before a fresh one sends the agent's bare prompt, 631 tokens on the 27B,
  which pays the parking of the conversation before it, about 7 ms per 1K tokens; then
  `POST /v1/cache/clear` empties the parked conversations, in RAM and on disk, of every model Basalt
  has loaded, from which the fresh prompt would be restored; the fresh request then parks the bare
  prompt alone. Set
  aside: a first line of its own on each fresh prompt, which would send the two engines different
  prompts; llama-server's quarter as the request before, whose 10K tokens would park within a fresh
  40K prompt's measure.
- **A reply's end.** Basalt has no `ignore_eos`, and refuses a `logit_bias` on the 27B's end tokens
  ("not supported beside other slots on this model"), its engine running one batch slot even under
  `max-running = 1`; v0.10.0 takes one on Qwen4-35B-A3B, which the bench leaves out so that both
  models are measured alike: a reply ends where the model ends it, and its decode is measured on the
  tokens it generated, which each sample records. On the bench's prompts, many stop before the 512
  tokens asked. On the 27B, Basalt also parses a tool call out of a reply's text, though the request
  offers no tools, where Qwen4-35B-A3B's stays text on v0.10.0, and the session sends back the
  reply's content and reasoning alone: the turn after a reply that made one reads that reply again,
  which its `timings.cache_n` shows. Set aside: reading the calls from the stream and sending them
  back, whose rendering by the template is unproven to give the model's own tokens. A session's
  replies follow its first ones: over six seeds on the 27B, some sessions kept to 10 to 40 tokens a
  reply and others to about 300, on v0.8.0 as on v0.10.0 (probe of 2026-12-21). Two runs' sessions
  compare on their TTFT, not on their replies.

Its engine also keeps 8 tokens of the context free beside a request's prompt and tokens to generate
(`CTX_SLACK` in `serve/prompt.py`, v0.10.0), where llama-server needs 1. A request that leaves fewer
is refused or, with `fit-max-tokens`, which the inventory sets, gets a shorter reply and no error,
unless its prompt alone leaves no room. So on Basalt, the depth at the context's limit, and the prefill prompt on a context too small for 40K,
are 7 tokens shorter.

Its counts of drafts disagree with one another (v0.10.0). The totals of `/metrics`,
`basalt_draft_tokens_total` and `basalt_draft_tokens_accepted_total`, and the drafts of each
request's `timings` leave out part of a run's: over the runs of 2026-12-21, the accepted total holds
46 and 51 % of what its counters by position add up to, and those agree with the tokens the replies
hold. The tokens per decoding step are counted by position, on both engines. The share of drafts
accepted rests on the totals: on Basalt, it is not to be compared with llama.cpp's.

## Reading the GPU

The GPU's readings keep NVML's clock-event reasons whole. On this machine (driver 615.78.08,
run `20261016T194820Z-qwen3.8-27b`, 1,742 readings), every reading holds one reason: SwPowerCap
(0x4) or Reliability (0x400), never both, and never BoardLimit (0x200), heat or the hardware.
Reliability is what NVML reports when the power limit does not hold the clocks: at idle (4.5 W,
no gateway), between requests (below 80 W), and for about half a second at a time under load,
at 150 to 171 W where the capped readings reach 173 W, the SM clock then at 0.98 of the capped
readings around it (0.83 to 1.07). So "slowed by" leaves it out, and the "policy limit" column
gives its share apart: 3 to 8 % of the depth, prefill and session scenarios, 35 % of the
overhead scenario, whose short requests leave the GPU waiting.

The memory read is the device's, every process on the GPU included. A browser whose GPU process
runs on the NVIDIA GPU adds its own: on 2026-11-14, Firefox's started during a run of the 27B and
took 93 to 250 MiB, the run's peak 21669 MiB where the 27B alone held 21422. `nvidia-smi` lists
the processes; a model's budget is its peak measured with no other process on the GPU but the
desktop's few MiB.

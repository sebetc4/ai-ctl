# Measuring the LLM Stack

What `ai-ctl bench run` measures of a chat model, through the gateway, how it takes each measure so
that two runs compare, what differs on Basalt, and how to read a run, with one of an RTX 5090 Laptop
as the example. The bench measures speed and memory: what a model's answers are worth is outside
it. The command's arguments, its output and its saved runs are in
[commands.md](commands.md#bench); the engines in [llm/](llm/README.md).

---

## What Is Compared

Compare **engine + model + quantization** pairs, never engines alone: a Q4_K_M GGUF and an NVFP4
checkpoint are neither the same weights nor the same quality. The same goes for runtimes: compare a
native build and an image on the same model and flags. One setting against another is an edit of
the inventory, `ai-ctl down` and `ai-ctl up`, then one run each, which `bench compare` sets side by
side.

## The Measures

| Scenario | Measure | Why |
|---|---|---|
| `depth` | Generation, tokens a second, on a context filled to 8K, 32K and 64K tokens and to the context's limit; the time to the first token there; the speed of each fill | One request at a time on a long context is what an agent does |
| `prefill` | The speed of a fresh prompt of 40K tokens, and the time to its first token | The cost of a new agent, or of a conversation the cache no longer holds |
| `session` | Sessions of 10 turns that send the history back at each: the time to the first token, and the tokens taken from the cache, turn by turn | Whether the prompt cache is reused (`timings.cache_n`) |
| `overhead` | The same short request through the gateway and straight to the model's server, 50 times each way | What llama-swap adds |
| Every scenario | The card every 250 ms: memory, temperature, clock, power, and what slowed the clocks; the drafts of speculative decoding, proposed and accepted | A model's `vram_mib` is read from the card's peak, the other programs taken off it ([models.md §6](models.md#6-measure-its-vram-and-ram)); a laptop's heat shows in its clocks |

A context shorter than a depth leaves that depth out, the limit taking its place, and the fresh
prompt is cut to the context. One scenario does not run on every model: `session` needs a context
of about 23K tokens, which the inventory's llama.cpp example, at its 8192, lacks.
[commands.md](commands.md#bench-run) says how it ends a run; `--scenario` names the others.

`/metrics` needs llama-server to run with `--metrics`, which ai-ctl adds to every entry; Basalt
always serves it, in Prometheus's format when asked `?format=prometheus`, as the bench asks both.
Through the gateway, it is reached at `/upstream/<model>/metrics`, like `/tokenize`, `/detokenize`
and `/slots`.

## How a Measure Is Taken

**The same tokens in every run.** The prompts are a coding agent's at work on ai-ctl's own code,
frozen at one commit, and cut by the model's own tokenizer: `/tokenize` gives the corpus's ids, and
`/detokenize` the text of the ids a prompt takes, on llama-server as on Basalt.

**A fresh prompt that is fresh.** A request that must miss the prompt cache sends
`cache_prompt: false`, which makes llama-server evaluate the prompt whole. It comes after an
unmeasured request: the same one with the cache allowed, and 16 tokens asked at the most. With
`--cache-ram`, llama-server v1.2.0 may do three things as a request starts, inside the time to its
first token and outside the prefill's speed, which is the server's own:

- given a prompt that keeps less than half of its slot's context, or that shares no more than
  10 % with any slot's (`--slot-prompt-similarity`), it saves the slot's context into the RAM cache;
- when the RAM cache holds a context closer to the prompt than the slot's, it saves the slot's and
  loads that one, even for a prompt it then evaluates whole (`has_better`, at the end of
  `server_slot_sched::select`);
- by default (`--cache-idle-slots`), it saves the context of every other slot that is idle, and
  empties those slots when they share one KV cache, as the four slots of a model with no
  `parallel` do.

It saves no context the RAM cache already holds, and none whose state is larger than
`--cache-ram`, which it therefore never loads: the 8190 tokens of the prefill of the inventory's
llama.cpp example take 1152 MiB, over its `cache-ram` of 1024.

The unmeasured request pays the three, and leaves the prompt whole in its slot, the idle slots
saved: no cached context is closer to the prompt, and the fresh request starts on neither a save
nor a load. As an example, on an RTX 5090 Laptop, with a `cache-ram` of 4096, that context of
8190 tokens of Qwen3-4B in 8 bits is saved in 0.33 to 0.54 s and loaded in 0.13 to 0.25 s. A fresh
request that takes a token from the cache all the same, its `timings.cache_n` above 0, fails the
run: its measure would be another request's.

The unmeasured request evaluates what the slot does not hold of the prompt yet, the whole of it at
the most. The prompts all begin alike, a longer one going further into the same code: over its
depths, a run evaluates the deepest prompt once more, and a scenario run alone its own prompt once
more. The overhead's requests come after an unmeasured one too, the same short request, which
puts their prompt in the slot.

**A first token the stream does not show.** The time to the first token is the time to the first
streamed delta that carries content or reasoning. A server may send no delta for a token:
llama-server v1.2.0 streams the differences of the message it parses, and none for Qwen3's
`<think>` nor for the line end after it, on which that model's replies open. The `prefill`
scenario asks one token: when its stream shows none, the token's time is the stream's end, which
follows it. A reply of several tokens whose stream shows none fails the run, with `the stream ends
without a token`: nothing then tells when the first one came.

**What a run records**: the model's inventory entry, its source, the build or the image and its
digest, its command line, and the machine. A run refuses to start unless the gateway runs the
configuration this ai-ctl gives from the inventory and the current builds, so that what it records
is what it measured.

## Basalt

Basalt is measured with the same scenarios and the same prompts, through the same routes, but reads
neither `cache_prompt` nor `ignore_eos` (v0.11.0), which its requests leave out. Two things differ.

- **A fresh prompt.** Basalt takes a prompt from its cache only when it continues a conversation it
  holds: the one in its slot, or the one it parked in RAM when a prompt that continued neither
  displaced it. A prompt that shares only the beginning of one reads whole, unless a checkpoint
  lies in what they share: Basalt keeps one at each of a conversation's last two turns, one at the
  end of a system prompt of `prompt-cache-root` tokens or more, 2048 by default, which the bench's
  does not reach, and, with `prompt-cache-every`, off by default, some inside a long message. So
  the request before a fresh one sends the agent's bare prompt, which pays the parking of
  the conversation before it; then `POST /v1/cache/clear` empties the parked conversations, in RAM
  and on disk, of every model Basalt has loaded, from which the fresh prompt would be restored;
  the fresh request then parks the bare prompt alone.
- **A reply's end.** Basalt has no `ignore_eos`, and can refuse a `logit_bias` on a model's end
  tokens ("not supported beside other slots on this model"), which the bench therefore never
  sends: a reply ends where the model ends it, and its decode is measured on the tokens it
  generated, which each sample records. On the bench's prompts, many stop before the 512 tokens
  asked, and a session's replies follow its first ones, some sessions keeping to tens of tokens a
  reply and others to hundreds: two runs' sessions compare on their time to the first token, not
  on their replies.

Its engine also keeps 8 tokens of the context free beside a request's prompt and the tokens to
generate (`CTX_SLACK` in `serve/prompt.py`), where llama-server needs 1. A request that leaves fewer
is refused or, with `fit-max-tokens`, gets a shorter reply and no error, unless its prompt alone
leaves no room. So on Basalt, the depth at the context's limit, and the prefill prompt on a context
too small for 40K, are 7 tokens shorter.

Its counts of drafts cover every completed pass of a reply, its thinking and its answer (v0.11.0):
the drafts of each request's `timings`, and the totals of `/metrics`, `basalt_draft_tokens_total`
and `basalt_draft_tokens_accepted_total`, which add them up. The tokens per decoding step are
counted by position, on both engines, and the share of drafts accepted rests on the totals.

## Reading a Run

The example is one run of every scenario, 5 repetitions, made by ai-ctl 0.4.2 on an RTX 5090
Laptop with 24 GB, on mains power and the profile `performance`: llama.cpp v1.2.0's native build, a
dense model of 27B parameters in 4 bits with its MTP head, a context of 98,304 tokens, two tokens
drafted a step.
`±` is the standard deviation, over the repetitions, and over the card's readings for its power.
`bench run` prints:

```text
qwen3.8-27b-llama at 2026-12-20T20:23:07Z: context of 98304 tokens, 5 repetitions
Source: llama.cpp v1.2.0

Generation by context depth, 512 tokens asked per request
  depth          prefill     generation      TTFT        drafts
  8192           1768.3 t/s  82.3 ± 0.0 t/s  80 ± 1 ms   85.4%
  32768          1575.2 t/s  68.9 ± 0.3 t/s  100 ± 1 ms  85.9%
  65536          1350.1 t/s  57.2 ± 0.2 t/s  125 ± 5 ms  89.3%
  97791 (limit)  1179.3 t/s  47.1 ± 0.2 t/s  144 ± 2 ms  85.2%

Prefill of fresh prompts, 40960 tokens each
  prefill           TTFT
  1501.2 ± 5.9 t/s  27.50 ± 0.21 s

Agent sessions: 5 of 10 turns, 512 tokens asked per reply
  turn  TTFT           cached  evaluated
  1     4.69 ± 0.02 s  0       8192
  2     755 ± 10 ms    8703    1053
  3     762 ± 6 ms     10267   1048
  …
  10    849 ± 4 ms     21192   1050
  The cache grew at every turn of every session.
  Drafts accepted: 90.2%

Gateway overhead: 50 requests each way
         gateway   direct    added
  TTFT   72.6 ms   72.3 ms   +0.3 ms
  total  228.8 ms  228.4 ms  +0.4 ms

Drafts: 89.4% of 28338 accepted, 2.79 tokens per decoding step
  position  1      2
  accepted  93.3%  85.3%
  The requests account for every draft the server counted.

GPU: 3791 readings
            peak memory  max temp  SM clock            power       slowed by  policy limit
  depth     20876 MiB    83 °C     1657 MHz, min 1515  151 ± 22 W  power 99%  1%
  prefill   20874 MiB    83 °C     2010 MHz, min 1507  170 ± 16 W  power 98%  2%
  session   20876 MiB    83 °C     1620 MHz, min 1590  143 ± 12 W  power 99%  1%
  overhead  20876 MiB    73 °C     1762 MHz, min 1590  127 ± 2 W   power 86%  14%
  run       20876 MiB    83 °C     1642 MHz, min 1507  150 ± 20 W  power 99%  1%
```

- **Depth.** The `prefill` column is the speed of each fill, `generation` and `TTFT` those of the
  512 tokens asked on the filled context. Generation slows as the context fills, here by 43 % from
  8K tokens to the limit: the speed that counts is the one at the depth a client works at.
- **Prefill.** A fresh prompt of 40K tokens waits 27.5 s for its first token, a quarter of a
  second of it, from the second repetition on, spent by llama-server on saving its slot's context
  and loading a cached one, which ai-ctl 0.4.2 leaves in the measure. A client that keeps its
  system prompt stable and its variable content at the end pays the wait once.
- **Sessions.** The first turn evaluates 8K tokens; each turn after it sends the whole history back
  and waits under a second, `cached` holding all but the new turn, about 1K tokens `evaluated`. A
  time that climbs back to the first turn's, or a `cached` that stops growing, which the line under
  the table says, means the cache is missed: a prompt that changes at its beginning, or a template
  that renders the history differently from one turn to the next.
- **Overhead.** The gateway adds under a millisecond to a request.
- **Drafts.** With two tokens drafted a step, 89 % are accepted and a step yields 2.79 tokens; the
  second position is accepted less than the first. Whether one more drafted token pays is read
  in the generation's speed, one run a value. The last line checks the requests' own counts against
  the server's `/metrics`.

### Reading the GPU

- **Peak memory** is the card's, every program on it included: a browser whose GPU process runs on
  the NVIDIA card adds its own, 93 to 250 MiB when one started during a run of that laptop.
  `nvidia-smi` lists the programs; a model's budget is its peak measured with no other program on
  the card but the desktop, whose few MiB are taken off it
  ([models.md §6](models.md#6-measure-its-vram-and-ram)).
- **SM clock** is the median, with the lowest reading; **power** the mean and its spread.
- **Slowed by** gives the share of the readings NVML marks as slowed, and by what: the power limit,
  heat or the hardware. The readings keep NVML's clock-event reasons whole.
- **Policy limit** gives apart the readings NVML puts down to a limit of the board or to a
  reliability policy. On that laptop, reliability is what NVML reports when the power limit does
  not hold the clocks: at idle, between requests, and for about half a second at a time under load,
  the clock then at 0.98 of the capped readings around it, from 0.83 to 1.07. So "slowed by"
  leaves it out: here 1 to 2 % of the depth, prefill and session scenarios, and 14 % of the
  overhead scenario, whose short requests leave the card waiting.

A reading holds the card's memory, temperature, clock, power and clock reasons together: on a card
that does not give one of them, the run goes on with a warning and without the card's table.

---

## Sources

- [llama.cpp — the slot's choice and the prompt cache, `tools/server/server-slot-sched.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-slot-sched.cpp), [`cache_prompt` and a slot's context, `tools/server/server-context.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-context.cpp), [a streamed chunk's deltas, `tools/server/server-task.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-task.cpp), [`--cache-ram`, `--cache-idle-slots` and `--kv-unified`, `common/arg.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/common/arg.cpp), at v1.2.0
- [Basalt — the conversation cache, its checkpoints, a request's draft counts and `/v1/cache/clear`, `docs/running.md`](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/running.md), [`prompt-cache-root` and `prompt-cache-every`, its configuration reference](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/configuration/index.md), [`CTX_SLACK`, `serve/prompt.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/prompt.py), [`logit_bias`, `serve/api/logit_bias.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/api/logit_bias.py), [the passes a request counts, `serve/service_finish.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/service_finish.py), [`/metrics` in Prometheus's format, `docs/metrics.md`](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/metrics.md), [its two counters of drafts, `serve/prometheus.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/prometheus.py), at v0.11.0

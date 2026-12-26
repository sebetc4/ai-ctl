# LLM: Basalt

[Basalt](https://github.com/jesdga95/basalt) is an inference engine for NVIDIA's Blackwell cards,
compute capability 12.0: among the cards ai-ctl supports, the RTX 50 series alone. A CUDA engine
runs under a server written in Python, `basalt serve`, which reads one file per model, its `.basalt`
pack: the weights, NVFP4 among their formats, with the tokenizer, the chat template, the drafter and
the vision projector inside. Its server speaks the APIs of OpenAI and Anthropic,
`/v1/chat/completions`, `/v1/responses` and `/v1/messages` among them.

ai-ctl builds it, `ai-ctl build basalt`, and the gateway serves the inventory's `basalt` models
with it; on another card, `build`, `doctor`, `gateway config` and `up` refuse it. This document
says how it builds, runs, loads and fails, and its arguments and settings behind the gateway. The
gateway's common settings and the clients are in [stack.md](../stack.md), llama.cpp in
[llama-cpp.md](llama-cpp.md), the GPU's sharing in [gpu/llama-swap.md](../gpu/llama-swap.md), and
a pack's way into the inventory in [models.md](../models.md). What it says of Basalt is read at
v0.11.0.

---

## 1. The Engine

- **Its build.** `ai-ctl build basalt` builds it at its releases `vX.Y.Z`, for its architectures
  `qwen35`, Qwen3.8-27B's, and `qwen4exp`, Qwen4-35B-A3B's, with inside the build the Python its
  server runs on and the packages its `uv.lock` pins by hash ([builds.md](../builds.md#build),
  [security.md §7](../security.md#build-sources)). The gateway runs that build alone: the inventory
  takes an image for `llama-server` only.
- **One process per model**, as for llama.cpp: llama-swap starts `basalt serve` with the model's
  pack and context (§2), and its `ttl` stops it. Basalt's own loading and unloading of models is
  refused in the inventory, so that llama-swap alone swaps
  ([security.md §2](../security.md#2-what-listens)).
- **Its memory.** The KV cache is `fp16` by default; `--kv int8` and `--kv nvfp4` take less, 33 and
  18 KiB per position on the 27B, `nvfp4` adding 2 KiB per position of the context (Basalt's guide
  of the 27B). The slots take their KV from one pool. The 27B refuses to start when that pool
  cannot hold one conversation of the whole context, with the amounts needed and free; Qwen4-35B-A3B
  warns and starts, a conversation then running out of room before the context's end. The vision
  tower, with `--vision dynamic`, borrows VRAM for the image it reads and holds none between images.
  `--mmap-experts`, for `qwen4exp` alone, reads Qwen4-35B-A3B's experts from the pack's file rather
  than from a copy in RAM, the first rounds after a start running slower while its pages are read
  in; its n-gram table, most of the file, is read from the disk either way. The conversation a
  prompt displaces stays in RAM, one at a time by default, which a model's `ram_mib` counts
  ([models.md §6](../models.md#6-measure-its-vram-and-ram)).
- **An image after a full context.** On the 27B, the encoder takes its memory beside the
  conversation the card holds: a context sized to fill the card leaves it none, and the request is
  refused, `no device memory for the image encoder`. On Qwen4-35B-A3B it borrows slots of the
  expert cache, and a request they cannot serve is refused as needing them. So a model that reads
  images is given a `ctx_size` that leaves the encoder its room, and its `vram_mib` is read while
  it reads an image at the end of a full conversation.
- **While it loads and when it fails.** With `--health-loading 503`, which ai-ctl gives, `/health`
  answers 503 while the model loads, then 200 with `"loaded": true`. A start Basalt refuses ends the
  server: with 2 for its settings or its pack; with 1 for a first load that fails, 2 to 3 s after
  the failure, `/health` answering 200 with `"loaded": false` in between. llama-swap sees the exit,
  and the model is stopped. A load refused after the start, such as the engine's restart after it
  stopped, leaves the server up, `/health` answering 200 with `"loaded": false` and each request
  503 with the reason, which `ai-ctl status` reports ([commands.md](../commands.md#status)). Its
  engine ended during a request: a request whose answer has not started gets a 503 that says so,
  a streamed chat under way gets an error then `[DONE]`; its Python server lives on, so llama-swap
  keeps the model ready, and the next request starts the engine again. Its server killed with its
  engine: the stream stops, without an error or `[DONE]`, and llama-swap sees the exit.
- **Its connections.** Its server answers in HTTP/1.0 and closes each connection after its answer,
  so llama-swap never writes to a connection the server closed, and its entry needs no
  `disableKeepAlives` ([llama-cpp.md §3](llama-cpp.md#3-arguments-behind-the-gateway)).
- **An idle conversation** of these two models stays in VRAM until another prompt displaces it into
  RAM, one kept at a time while the RAM allows, or a running request needs its room, or the `ttl`
  stops the server. `--conversation-idle-seconds`, off by default, moves it to RAM after its delay,
  or drops it when the RAM cannot take it.

## 2. Arguments Behind the Gateway

ai-ctl writes each `basalt` model's command as below, after its own guard
([gpu/ram.md](../gpu/ram.md)), `<model flags>` holding the flags of `[defaults.basalt]`, when the
inventory has one, overlaid with the model's own:

```
<build>/bin/basalt serve --python python/bin/python3 --host 127.0.0.1 --port ${PORT}
  --alias <model id> --api-key-file <key file> --model <pack> --max-context <ctx_size>
  --health-loading 503 --image-remote-only <model flags>
```

Basalt runs on the build's own Python, which `basalt serve` reads from the build's directory; its
`/health` answers 503 while the model loads, where it answers 200 by default, and
`--image-remote-only` treats every request as a remote one's: an image or a document comes inside
the request, as a `data:` URL, never as a file of the machine nor from a host, but for those the
inventory opens with `image-dir` and `image-url-host`
([security.md §2](../security.md#2-what-listens)). It reads the gateway's key from the first line
of the file `up` keeps it in, by its own `--api-key-file`, and its entry passes no key in its
environment ([security.md §3](../security.md#3-the-api-key)). Basalt's entry sets
`env: ["PYTHONNOUSERSITE=1", "PYTHONPATH=", "PYTHONHOME="]`, as its build's smoke test runs it: its
Python imports none of the packages the user installed for a Python of their own, which would come
before those the build pins, and the two empty variables take out those llama-swap would pass on
from its own environment.

The inventory refuses the flags ai-ctl sets or that would move or open the server: `model`,
`python`, `engine-bin`, `host`, `port`, `listen-fd`, `alias`, `api-key`, `api-key-file`,
`max-context`, `health-loading`, `image-remote-only`, `config`, `web-host`, `web-port`,
`idle-unload`, `idle-sleep`, `lazy`, `model-cache-mib`, `max-loaded-models` and `mock-engine`, and
any flag written with `=`. A flag that is none of the long options `basalt serve` reads at v0.11.0,
its launcher's, its server's and its engine's, is not refused: `doctor` and `up` warn of it
([commands.md](../commands.md#doctor)).

## 3. Settings Not to Miss

ai-ctl sets none of them by itself: each is Basalt's default until a model's `[models.flags]`, or
a `[defaults.basalt]` table, says otherwise. The inventory's example sets one, `kv`.

- **`kv`**, `fp16` by default: `"int8"` and `"nvfp4"` take about a half and a third of it, which
  lets a longer context fit the card. `nvfp4` is the one Basalt's guide of Qwen4-35B-A3B calls
  opt-in, for a small loss against `int8`. Should a model's answers turn incoherent at long
  contexts on it, `kv = "int8"` changes that model alone, at the gateway's next `down` then `up`, nothing built again;
  its `ctx_size` is then lowered to what the card holds, and its `vram_mib` and `ram_mib` measured
  again.
- **`max-running`**, 1 by default: one request at a time, which gets the whole context.
- **`vision`**, `"off"` by default, which reads no image; `"dynamic"` reads them, and the model's
  declared capabilities follow the setting
  ([gpu/llama-swap.md](../gpu/llama-swap.md#what-each-model-can-do)). The inventory takes
  `"dynamic"`, `"off"` or the boolean `false` alone: Basalt's modes `cpu` and a GPU number need a
  `basalt-vision` program the recipe does not build.
- **`fit-max-tokens`**, off by default: with `fit-max-tokens = true`, a request whose `max_tokens`
  runs past the context gets an answer cut to the room left, not a 400, unless its prompt alone
  leaves none. Clients send a large `max_tokens` by habit.
- **`reasoning-effort`**, unset by default, which leaves the template's own: the 27B's is its
  longest, `xhigh`, where `"medium"` or `"low"` answer sooner; Qwen4-35B-A3B's encoder reasons at
  `high`, and takes `xhigh`, `low` or none, `"medium"` being read as `high`.
- **Idle unload**: the gateway's `ttl` stops an idle model's server, which frees the card. Basalt's
  own `idle-unload` and `idle-sleep` are refused in the inventory: the first ends the engine and
  keeps the server, which loads the model again at the next request, whatever else holds the card
  by then; the second keeps the process and its RAM.
- **Three warnings of its log name no fault of the stack** (`ai-ctl logs <model>`). `this CPU has
  no AVX-512: the expert kernels run on AVX-2`, at the start of a model whose experts run on the
  processor: its engine takes the kernels the processor has. `/v1/responses ignores hosted tools
  web_search`: a client offered a tool its provider hosts, which Basalt does not run, and the
  request is answered without it. `max tokens reached while thinking, no answer`: a request's
  `max_tokens` ended the reply inside its reasoning. By default, `answer-room = "auto"`, Basalt
  closes the thinking in time to keep a part of `max_tokens` for the answer: a quarter, 512 tokens
  at least and half at most. The warning then comes mostly of a request of fewer than 32 tokens,
  such as a warm-up's, which is not split, of one whose own `reasoning_budget_tokens` is 0 or
  less, which takes no limit, or of `answer-room = 0`. `reasoning-budget-tokens`, 0 by default,
  which sets no budget, closes the thinking earlier, at the number given, and a request's own
  `reasoning_budget_tokens` holds over it.

---

## Sources

- [Basalt](https://github.com/jesdga95/basalt), at v0.11.0: its [README](https://github.com/jesdga95/basalt/blob/v0.11.0/README.md), [API](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/api.md), [configuration reference](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/configuration/index.md), [running guide](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/running.md), its guides of [Qwen3.8-27B](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/models/qwen38-27b.md) and [Qwen4-35B-A3B](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/models/qwen4-35b-a3b.md), for how a start and a request fail, [`serve/server.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/server.py) and [`serve/handler.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/handler.py), and, for the options `basalt serve` reads, [`data/flags.toml`](https://github.com/jesdga95/basalt/blob/v0.11.0/data/flags.toml), its launcher, [`src/program/cli/serve.cpp`](https://github.com/jesdga95/basalt/blob/v0.11.0/src/program/cli/serve.cpp), and its server's parser, [`serve/config.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/config.py)

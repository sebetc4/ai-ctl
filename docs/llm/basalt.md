# LLM: Basalt

[Basalt](https://github.com/jesdga95/basalt) is an inference engine for NVIDIA's Blackwell cards: a
CUDA engine under a server written in Python, `basalt serve`, which reads one file per model, its
`.basalt` pack, the weights in NVFP4 with their drafters and vision tower inside. Its server speaks
the APIs of OpenAI and Anthropic, `/v1/chat/completions`, `/v1/responses` and `/v1/messages` among
them (`docs/api.md` at v0.10.0). At 8K it decodes the 27B at 154 tokens a second, where llama.cpp
gives 79, and Qwen4-35B-A3B at 320 ([bench-results.md](../bench-results.md)).

ai-ctl builds it, `ai-ctl build basalt`, and the gateway serves the inventory's `basalt` models
with it: `qwen3.8-27b-basalt`, loaded when the gateway starts, and `qwen4-35b-a3b-basalt`
([stack.md](../stack.md#decisions), 2026-12-15). This document says how it builds, runs, loads
and fails, and its arguments and settings behind the gateway. The models and their packs, their
budgets and the clients are in [stack.md](../stack.md), llama.cpp in [llama-cpp.md](llama-cpp.md),
the GPU's sharing in [gpu/llama-swap.md](../gpu/llama-swap.md).

---

## 1. The Engine

- **Its build.** `ai-ctl build basalt` builds it at its releases `vX.Y.Z`, for its architectures
  `qwen35`, the 27B's, and `qwen4exp`, Qwen4-35B-A3B's, with inside the build the Python its server
  runs on and the packages its `uv.lock` pins by hash ([builds.md](../builds.md#build),
  [security.md §7](../security.md#build-sources)). The gateway runs that build alone: the inventory
  takes an image for `llama-server` only.
- **One process per model**, as for llama.cpp: llama-swap starts `basalt serve` with the model's
  pack and context (§2), and its `ttl` stops it. Basalt's own loading and unloading of models is
  refused in the inventory, so that llama-swap alone swaps
  ([security.md §2](../security.md#2-what-listens)).
- **Its memory.** The KV cache in 4 bits, `--kv nvfp4`: 18 KiB per position for the 27B, against
  33 in `int8` (Basalt's guide of the 27B at v0.10.0). Its slots share one pool of KV pages, which
  always holds one conversation of the whole context. The vision tower, with `--vision dynamic`,
  borrows VRAM for the image it reads and holds none between images. Qwen4-35B-A3B's experts are
  read from the pack's file rather than copied into RAM, `--mmap-experts`: 10 GiB of RAM given
  back for a third of the prefill at 8K, and its n-gram table, most of the file, is read from the
  SSD (probes of 2026-12-17, roadmap `basalt-adoption`). Past conversations stay in RAM: with their
  contexts filled again and again, the 27B levels off at 8415 MiB and Qwen4-35B-A3B at 7972, and an
  image takes them to 8896 and 8125
  ([gpu/ram.md](../gpu/ram.md#measuring-a-models-ram)).
- **An image after a full context.** The encoder borrows 1,651 MiB for a 2048×2048 image beside
  the conversation the card holds. An image read earlier lets a later one move another conversation
  into RAM; the first image since the engine started, or one within the conversation itself, finds
  no room past about 148K tokens of the 27B and gets a 400,
  `no device memory for the image encoder (1651 MiB)`. At its 147,456 tokens the 27B read it after
  a conversation of 147,087, by some 30 MiB, nothing else on the GPU; after 140K tokens the GPU
  peaked at 23,893 MiB while it read, its `vram_mib` (the refusal probed on 2026-12-20 on v0.8.0, the
  rest on 2026-12-21 on v0.10.0, roadmap
  `basalt-adoption`; [stack.md](../stack.md#decisions)). Qwen4-35B-A3B read it after 521K.
- **While it loads and when it fails.** `/health` answers 503 until the model is loaded, without a
  `loaded` key while Basalt checks the model's flags, then 200 with `"loaded": true`. A load Basalt
  refuses, such as a context whose KV the free VRAM cannot hold, has `/health` answer 200 with
  `"loaded": false` and each request 503 with the reason. A refused first load then ends the server
  2 to 3 s later; a load refused after the start, such as the engine's restart after it stopped,
  leaves it up, which `ai-ctl status` reports ([commands.md](../commands.md#status)). Its engine
  killed during a request, as `earlyoom` does: a request before its first token gets a 503 that says
  so, a streamed one under way gets an `error` event naming the kill, then `[DONE]`; the VRAM is
  given back, llama-swap keeps the model ready, its Python server living on, and the next request
  starts the engine again in 3.8 s. Its scope killed whole, as an OOM kill of its group: the stream
  stops, without an error or `[DONE]`, and llama-swap sees the exit. Either way a client that then
  names `qwen3.8-27b-llama` had its first token 5.7 s and 3.5 s later, llama-swap stopping Basalt's
  server first in the former (probes of 2026-12-17, 2026-12-19 and 2026-12-20 on v0.8.0, roadmap
  `basalt-adoption`). On v0.10.0 both kills gave the client the same, and that first token came
  after 17.5 s and 13.8 s, the machine in use (2026-12-21).
- **Its connections.** Its server answers in HTTP/1.0 and closes each connection after its answer,
  so llama-swap never writes to a connection the server closed, and its entry needs no
  `disableKeepAlives` ([llama-cpp.md §6](llama-cpp.md#6-arguments-behind-the-gateway)).
- **An idle conversation** of these two models stays in VRAM until another prompt displaces it into
  RAM, one kept at a time while the RAM allows, or until the `ttl` stops the server. The move after
  15 s that the notes of v0.9.0 announce does not reach their sessions. `--conversation-idle-seconds`,
  off by default and unset in the inventory, moves it to RAM after its delay, or drops it when the
  RAM cannot take it (`session_park.cpp` and `session_pool.cpp` in `src/program/serve/`, read at
  v0.10.0).

## 2. Arguments Behind the Gateway

ai-ctl writes each `basalt` model's command as below, `<model flags>` holding the flags of
`[defaults.basalt]` overlaid with the model's own:

```
basalt serve --python python/bin/python3 --host 127.0.0.1 --port ${PORT} --alias <model id>
  --api-key-file <key file> --model <pack> --max-context <ctx_size> --health-loading 503
  --image-remote-only <model flags>
```

Basalt runs on the build's own Python, which `basalt serve` reads from the build's directory; its
`/health` answers 503 until the model is loaded, where it answers 200 by default, and
`--image-remote-only` refuses a request that names a file of the machine as an image
([security.md §2](../security.md#2-what-listens)). It reads the gateway's key from the file `up`
keeps it in, by its own `--api-key-file`, and its entry passes no key in its environment
([security.md §3](../security.md#3-the-api-key)). Basalt's
entry sets `env: ["PYTHONNOUSERSITE=1", "PYTHONPATH=", "PYTHONHOME="]`, as its build's smoke test
runs it: its Python imports none of the packages the user installed for a Python of their own,
which would come before those the build pins, and the two empty variables, which Python ignores,
take out those llama-swap would pass on from its own environment.

## 3. Settings Not to Miss

By `[defaults.basalt]` unless a model says otherwise:

- **`max-running = 1`**: one request at a time, which gets the whole context.
- **`kv = "nvfp4"`**: about half of `int8`'s memory, which lets the contexts of
  [stack.md §6.2](../stack.md#62-vram-budgets) fit the card. Its answers show no loss against
  `int8` up to 70K tokens, the deepest measured
  ([stack.md, Decisions](../stack.md#2026-12-21--the-kv-in-nvfp4-set-per-model)). Should a model's
  turn incoherent at longer contexts, `kv = "int8"` under its own `[models.flags]` changes that
  model alone, at the gateway's next `down` then `up`, nothing built again. Its `vram_mib` and
  `ram_mib`, measured in `nvfp4`, are then measured again. Qwen4-35B-A3B keeps its 524,288 tokens,
  for 14.4 GiB of RAM against 10.6 at 503K; the 27B comes down to a `ctx_size` of 98,304 at the
  most, where it held 22583 MiB after 95,895 tokens: too much for an image near the context's end
  (§1), which a `ctx_size` of about 89,000 would leave its room, by calculation (probes of
  2026-12-17, roadmap `basalt-adoption`).
- **`vision = "dynamic"`**: Basalt's vision is `off` by default, which reads no image (Basalt's
  configuration reference at v0.10.0); the model's declared capabilities follow the setting
  ([gpu/llama-swap.md](../gpu/llama-swap.md#what-each-model-can-do)). The inventory takes
  `dynamic`, `off` or `false` alone, read as Basalt reads them, trimmed and in lower case: a bare
  `--vision`, which Basalt refuses at its start, and its modes `cpu` and a GPU number, which need a
  `basalt-vision` program the recipe does not build, are refused.
- **`fit-max-tokens = true`**: a request whose `max_tokens` runs past the context gets an answer
  cut to the room left, not a 400; clients send a large `max_tokens` by habit.
- **`reasoning-effort = "medium"`** on the 27B, as on llama.cpp. Qwen4-35B-A3B's levels are
  `xhigh`, `high`, `low` and `off`, `high` by default (Basalt's guide at v0.10.0).
- **Idle unload**: the gateway's `ttl` stops an idle Basalt model after 30 minutes. Basalt's own
  `idle-unload` and `idle-sleep` are refused in the inventory: they would keep the process and
  load the model again on the next request, whatever else holds the VRAM by then.

---

## Sources

- [Basalt](https://github.com/jesdga95/basalt), and at v0.10.0 its
  [API reference](https://github.com/jesdga95/basalt/blob/v0.10.0/docs/api.md),
  [configuration reference](https://github.com/jesdga95/basalt/blob/v0.10.0/docs/configuration/index.md),
  and its guides of [Qwen3.8-27B](https://github.com/jesdga95/basalt/blob/v0.10.0/docs/models/qwen38-27b.md)
  and [Qwen4-35B-A3B](https://github.com/jesdga95/basalt/blob/v0.10.0/docs/models/qwen4-35b-a3b.md)

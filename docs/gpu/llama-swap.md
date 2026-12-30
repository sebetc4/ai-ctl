# GPU Arbitration: llama-swap

One NVIDIA card serves every local AI workload, and llama-swap is the only component that starts or
stops a model's server on it. This document says how the card is shared,
what each model declares it can do, and what llama-swap does that ai-ctl relies on. The RAM's
guard is in [ram.md](ram.md), who can reach the gateway in [security.md](../security.md). What it
says of llama-swap is read at v287, the release ai-ctl pins.

---

## How the GPU Is Shared

Three pieces, each with one responsibility:

```
A program of your own ───────────────┐
OpenCode, OpenWebUI ─────────────────┼──► llama-swap (single entry point, no VRAM of its own)
                                     │      ├─ basalt serve     ├─ whisper-server
                                     │      ├─ llama-server     └─ audiocpp_server
ai-ctl ──────────────────────────────┘      └─ sd-server
 (doctor, builds, inventory,
  gateway config, up/down, bench)
```

1. **llama-swap is the only arbiter.** It is the only component that starts or stops a GPU backend,
   and every client goes through it.
2. **ai-ctl** does what llama-swap does not: diagnostics of the machine, native builds of the
   backends, a declarative **inventory** of backends and models with their VRAM budgets, generation
   of the llama-swap configuration from it — each model's budget included, which llama-swap's
   `capacity` router counts —, `up` and `down` of the gateway, and benchmarks. It also stands at
   the head of each model's command, to check the machine's RAM before it gives its place to the
   server ([ram.md](ram.md)). Nothing runs between `down` and `up`, and `down --hold` keeps it so:
   `up` then refuses a client that would start the gateway, until `up --lift-hold`
   ([commands.md](../commands.md#down)).
3. **A client** knows tasks, not VRAM: OpenCode, OpenWebUI or a program of your own only calls the
   gateway, naming the model it wants, and `/v1/models` says what each can do
   ([stack.md §4](../stack.md#4-client-configuration)).

What follows from it:

- **Neither llama-server's router mode nor Basalt's own loading of models is used.** llama-swap is
  the only layer that swaps. Each model runs as a server of its own, a plain `llama-server` or
  `basalt serve` with its own flags, so the `capacity` router counts each model's VRAM, and an
  idle `ttl` stops the process, freeing everything including the CUDA context.
- **Clients see one endpoint.** OpenWebUI and OpenCode point at llama-swap on the host's
  `127.0.0.1:8080`, with the key ai-ctl creates
  ([security.md §6](../security.md#6-clients-that-hold-the-key)): `/v1/models` lists the
  inventory's models with what each can do ([below](#what-each-model-can-do)), the chat,
  Anthropic, speech and image endpoints are proxied, and a model switch restarts a process. Every
  client uses the same model IDs ([stack.md §4](../stack.md#4-client-configuration)).
- **A resident process exists**, holding no VRAM: llama-swap, between `ai-ctl up` and
  `ai-ctl down`.
- **Models whose budgets fit the card together run together; the others swap.** Each model takes
  its `vram_mib` from one pool, the card's usable memory less the inventory's `vram_margin_mib`.
  A model whose budget passes the pool, but not the card's usable memory, takes all of the pool
  and runs alone; one whose budget passes that memory is refused by `doctor`, `gateway config`
  and `up` ([stack.md §3.3](../stack.md#33-server-and-gateway-arguments)). On a card where a chat
  model and an image model each take most of the memory, a sentence read aloud or an image asked
  from a chat evicts the chat model, which loads again for the next message
  ([openwebui.md](../openwebui.md)): the smaller the budgets beside the card, the fewer the swaps.
- **A model that embeds is outside the pool.** It runs on the CPU and declares no `vram_mib`, so
  ai-ctl gives it no `capacities`: the router neither evicts it nor evicts another for it, and a
  search is answered whatever the card holds. With `preload = true` and no `ttl` it is warm for as
  long as the gateway runs, at the cost of its RAM, which the guard counts
  ([ram.md](ram.md)).

---

## The Backends

An inventory's backends are of five kinds:

| Domain | Backend | What it is |
|---|---|---|
| LLM | Basalt (`basalt serve`), [llm/basalt.md](../llm/basalt.md) | Its own NVFP4 packs, a CUDA engine under a Python server, on an RTX 50 alone; OpenAI and Anthropic APIs |
| LLM | llama.cpp (`llama-server`), [llm/llama-cpp.md](../llm/llama-cpp.md) | GGUF inference, OpenAI and Anthropic APIs |
| Speech-to-text | whisper.cpp (`whisper-server`), [audio/whisper-cpp.md](../audio/whisper-cpp.md) | ggml; `/v1/audio/transcriptions` |
| Speech, all tasks | audio.cpp (`audiocpp_server`), [audio/audio-cpp.md](../audio/audio-cpp.md) | ggml; text to speech, voice cloning, speech recognition; `/v1/audio/speech`, `/v1/audio/transcriptions`, `/v1/tasks/run` |
| Image and video | stable-diffusion.cpp (`sd-server`), [image/stable-diffusion-cpp.md](../image/stable-diffusion-cpp.md) | ggml; `/v1/images/generations`, `/v1/images/edits`, and its own jobs for images and videos |

Several of these servers default to port 8080; behind llama-swap each gets its own
([below](#what-llama-swap-offers)).

**Several models per use.** Speech-to-text, text-to-speech and image generation may each have
several models, on one backend or several. Each is an entry of the inventory, and llama-swap serves
them side by side, so that a client picks by the request's `model` the one suited to its need, and
a new model or backend can be tried beside the others.

---

## What Each Model Can Do

The configuration ai-ctl generates declares each model's `capabilities`, from the inventory alone
and by its backend's kind, and llama-swap shows them in `/v1/models` before any model is loaded:
a client can pick a model by what it can do, with no list of models of its own. ai-ctl declares
what each model can do, and never chooses one for a client.

| Model | `in` | `out` | `tools` | `context` |
|---|---|---|---|---|
| `llama-server`, no `mmproj` file | text | text | true | the window of one request |
| `llama-server`, an `mmproj` file | text, image | text | true | the window of one request |
| `llama-server`, an `[models.embedding]` table | text; text, image with an `mmproj` file | nothing: `embeddings: true` in its place | — | `ctx_size` |
| `whisper-server` | audio | text | — | — |
| `audiocpp_server`, `task = "asr"` | audio | text | — | — |
| `audiocpp_server`, `task = "tts"` | text | audio | — | — |
| `audiocpp_server`, another task or none | nothing declared | | | |
| `sd-server` | text, image; text alone with `image_input = false` | image; video with `output = "video"` | — | — |
| `basalt`, `vision` absent, `false` or `"off"` | text | text | true | `ctx_size` |
| `basalt`, `vision = "dynamic"` | text, image | text | true | `ctx_size` |

- **What a client reads.** llama-swap renders them as `architecture.input_modalities` and
  `output_modalities`, a `capabilities` map derived from them — `vision` for an image in,
  `audio_transcriptions`, `audio_speech`, `image_generation` for text in and an image out,
  `image_to_image`, `function_calling` for `tools` — and `context_length` from `context`. An
  image model that takes reference images (`POST /v1/images/edits`) carries `vision` too: a
  client tells an image model from a chat model by `output_modalities` or `image_generation`,
  never by `vision`.
- **What an `sd-server` model takes and makes**, which its files do not tell, by two fields of
  its own in the inventory: `output`, `"image"` when absent or `"video"`, and `image_input`,
  true when absent, false for a model that takes no reference image nor first frame. Another
  kind's model that sets one is refused. A video model shows `output_modalities: ["video"]`
  and `modality: "text+image->video"`, or `"text->video"` with `image_input = false`; llama-swap
  has no flag for video among its `capabilities`, which hold `vision` alone for one that takes
  images and nothing for the other, so the modalities are what a client reads.
  An image model with `image_input = false` shows `modality: "text->image"` and
  `image_generation` alone.
- **`context`, the window of one request**: `ctx_size`, divided by `parallel` when the slots do
  not share a unified KV cache (`kv-unified`), and at most `kv-unified-per-slot` when set. With no
  `parallel`, llama-server takes four slots and unifies their cache, which leaves each request the
  whole `ctx_size`. llama-server pads its context to 256 tokens, which the declared window leaves
  out, so that it never exceeds a slot's context. It also caps a slot at the model's training
  context, which the inventory does not read: within it, llama-server refuses no prompt shorter
  than the window (`n_ctx_slot` in `tools/server/server-context.cpp`, llama.cpp v1.2.0). Basalt's
  window is its whole `ctx_size`: its slots share one pool of KV cells, which holds one
  conversation of the whole context on the 27B, refused at its start otherwise; Qwen4-35B-A3B
  starts on a warning, and a conversation may then run out of room before the context's end
  ([llm/basalt.md](../llm/basalt.md#1-the-engine)).
- **`tools` for every llama-server and Basalt model.** A chat model of the inventory is taken to
  call tools, which a coding client needs ([stack.md §4.2](../stack.md#42-opencode)), unless it
  embeds. The inventory has no field for a chat model that cannot.
- **A model that embeds** shows `capabilities.embeddings`, which no other model does, and neither
  `output_modalities` nor `function_calling`. What a client needs to build an index on its vectors
  comes beside, under `meta.llamaswap.embedding`, from the `metadata` map ai-ctl writes and
  llama-swap hands on whole: their `dimension`; `normalized`, always true, llama-server's default,
  which the inventory cannot turn off; `document` and `query`, what to put before a document's
  text and before a search's; and `identity`
  ([stack.md §4.1](../stack.md#41-a-program-of-your-own)).
- **`identity`** changes when the vectors may: `llama.cpp v1.2.0 2026-12-19T16:45:49Z cpu
  sha256:6f1b…`, the build and its date, the device, then the SHA-256 of each file of the model. A
  model's id stays the same through all of these. A flag that changes the vectors, such as
  `pooling`, is not in it. It is the one of the last `up`, where llama-swap opens a model's file at
  each of its starts: run `ai-ctl down` before such a file is replaced, and `ai-ctl up` after. ai-ctl
  leaves it out when it cannot read a file of the model, one not downloaded yet for instance, and says
  so ([commands.md](../commands.md#up)).
- **The declared values are the only ones.** After a model starts, llama-swap asks its backend's
  `/v1/models` what it supports, without the key; every backend ai-ctl runs asks for the key there,
  so on ai-ctl's gateway that discovery never completes.
- **Voices are the server's to list.** ai-ctl declares no `capabilities.voices`:
  `GET /v1/audio/voices` starts the model, whose server answers with its library and the presets
  its file embeds.
- **Out of the inventory's reach**: an `mmproj` that reads audio, which llama-server would serve,
  is declared as image; an `mmproj` given as a flag rather than a file is not counted.

---

## What llama-swap Offers

- **llama-swap** (Go, MIT) proxies any OpenAI- or Anthropic-compatible server; its README names
  llama.cpp, vLLM, stable-diffusion.cpp, audio.cpp and ComfyUI.
- **Routes**, each forwarded under its own path to the model its request names:
  `/v1/chat/completions`, `/v1/completions`, `/v1/responses`, `/v1/embeddings`, `/v1/messages`,
  `/v1/messages/count_tokens`, `/v1/systemone`, `/v1/realtime`, `/v1/audio/speech`,
  `/v1/audio/transcriptions`, `/v1/audio/voices`, `/v1/images/generations`, `/v1/images/edits`,
  llama-server's `/completion`, `/infill`, `/props` and rerank routes, `/sdapi/v1/txt2img`,
  `/sdapi/v1/img2img`, `/sdapi/v1/loras` and `/sdcpp/v1/capabilities` for stable-diffusion.cpp, and
  `/audioapi/v1/tasks/run`, which reaches audio.cpp as `/v1/tasks/run`. `/v1/models` lists the
  models. `sd-server`'s own jobs,
  `POST /sdcpp/v1/img_gen` and `/sdcpp/v1/vid_gen`, are followed, their model kept loaded until the
  job ends and its result is read
  ([image/stable-diffusion-cpp.md §2](../image/stable-diffusion-cpp.md#2-serving)). So are those of
  `POST /v1/videos`, OpenAI's video API, which none of ai-ctl's backends serves.
- **The request's `model`** is read from a JSON body, a multipart or URL-encoded form, or the
  query of a `GET` such as `/v1/audio/voices?model=…`. A routed request that names none gets a 404,
  `no model id could be identified`, or a 400 for a form without it or an empty body; a
  `/v1/realtime` socket opened without it may name its model in its `session.update` event. A
  path llama-swap has no route for, such as
  `GET /sdapi/v1/sd-models`, gets its plain `404 page not found`.
- **`/upstream/<model>/<path>`** gives direct access to a model's server, for the paths llama-swap
  does not route (`/tokenize`, `/metrics`, `/slots`…), and starts the model when it is stopped,
  but for a path that matches `upstream.ignorePaths`, which gets a 409 then: by default a path
  ending in `.js`, `.json`, `.css`, `.txt` or an image's extension, and on ai-ctl's gateway also
  the poll of an `sd-server` job
  ([stable-diffusion-cpp.md §2](../image/stable-diffusion-cpp.md#2-serving)).
- **The `capacity` router**, one of three with `group`, its default, and `matrix`: pools with a
  limit each, in units the administrator chooses, and each model's `capacities` in them. Models
  whose requirements fit every pool run together; to start one that does not fit, llama-swap evicts,
  among the idle models when they free enough and among all the running ones otherwise, those
  whose `evict_cost` adds up to the least, then the fewest, then by ID, and past 100000 steps of
  that search keeps a plan that fits; ai-ctl gives each model its `vram_mib` as `evict_cost`
  ([stack.md §3.3](../stack.md#33-server-and-gateway-arguments)). **It measures no VRAM** and reads no metric of the machine:
  the requirements are the administrator's, and a model that declares none takes nothing. A model
  that declares more than a pool holds is refused when the configuration loads, which is why
  ai-ctl bounds each budget it writes to the pool.
- **A model's life**: its `ttl` stops it once no request is in flight and the time since the last
  one passes it; `POST /api/models/unload` and `/api/models/unload/<model>` stop it at once;
  `/running` lists the models loaded; `/logs/stream/<model>` streams one's output, which
  `ai-ctl logs <model>` reads. A model's `cmd` runs it, and `cmdStop` stops a container: the model counts
  as stopped once its process has ended and `cmdStop` has returned, so that the next model starts
  on a card `podman stop` has freed.
- **`concurrencyLimit`**, a model's `concurrency_limit` in the inventory: the requests llama-swap
  passes on to it at once, 10 when absent. The next one is refused at once, in 429 with
  `Retry-After: 1` and a body whose `src` is `llama-swap` and whose `error.code` is
  `concurrency_limit`; under the limit, a request the server has no slot for waits there. It counts
  every request to the model, whoever sends it and whatever its route, `/upstream/<model>/tokenize`
  included, and the one a preload sends: under a limit of 1, a request that comes while the model
  preloads, in the first seconds after `up`, is refused too. An `sd-server` job of llama-swap's own
  route counts as one until llama-swap lets its model go, though no request is open
  ([image/stable-diffusion-cpp.md §2](../image/stable-diffusion-cpp.md#2-serving)); its polls at
  `/sdcpp/v1/jobs/<id>` do not count.
- **Readiness**: llama-swap forwards to a model only once `GET <checkEndpoint>` answers 200 on its
  port, asked without the key, and gives up after `healthCheckTimeout`, 120 s by default, counted
  again each time a backend that reports its load's progress, as Basalt does in its 503, reports
  another value. Until then a request waits.
- **`hooks.on_startup.preload`** starts the models the inventory marks `preload = true` as the
  gateway starts, by sending each a `GET /`, and takes the model's state for the outcome: a model
  not ready after it leaves `failed to preload model <id>: not ready (status <n>)` in the log.
- **Headers.** Each forwarded request carries the client's `Authorization` unchanged and its
  `Host`, with an `X-Forwarded-For` of the client's address. llama-swap's own health check and its
  `GET /v1/models` after a start carry no key.
- **`Expect: 100-continue`**, which curl sends for a body over about 1 MiB, such as an audio
  upload or an image edit: the client gets the backend's own status after the `100 Continue`.

**The models' ports.**

- **A port per model, fixed when the configuration loads.** llama-swap gives each model whose
  `cmd` holds `${PORT}` the next port from `startPort`, 5800 by default, in the byte order of the
  model ids, and the model's server binds it whenever the model starts. Every model ai-ctl writes
  holds `${PORT}`, and ai-ctl sets no `startPort`. A model keeps its port while the configuration
  does not change; at the next `up`, a model added or removed whose id sorts before another's
  moves that one to another port, which another server may just have left.
- **A port another server left in TIME-WAIT binds.** A backend that llama-swap stops closes its
  connections first, which leaves TIME-WAIT sockets on its port for 60 s. Every server ai-ctl
  runs binds with `SO_REUSEADDR`, `llama-server` (v1.2.0), `audiocpp_server` (v0.9.9) and Basalt
  (v0.11.0) by their own code,
  `whisper-server` and `sd-server` by ai-ctl's `reuse-address.patch`
  ([security.md §7](../security.md#build-sources)), and so starts on such a port, whatever server
  left it. Without the patch, a `whisper-server` (v1.9.6) binding with cpp-httplib's `SO_REUSEPORT` exits
  there, "couldn't bind to server socket".

**The activity store.** llama-swap keeps one line a request in a SQLite file, `store.path`, which
ai-ctl sets to `activity.sqlite` in the gateway's directory: one database for every backend, which
its Activity page and `GET /api/metrics/activity` read. Without it the last 1000 requests stay in
memory and go when it stops.

- **A line holds** the date, the model, the route, the status, the client's address, as the
  connection gives it or as an `X-Forwarded-For` the client sent claims it, the duration, the load
  of a stopped model included, and, when the backend tells them, the tokens read, cached and
  written, with their speeds and the time of the prompt and of the answer apart. Of a request that
  did not answer 200, it holds the message of the error its backend answered, cut to 500 bytes,
  which may quote the prompt, as llama-server's does for a malformed message. No answer and no key:
  a request's content otherwise stays in llama-swap's captures, in memory alone, the key's headers
  taken out.
- **What is recorded** is every request llama-swap meters: a chat, a completion, a count of
  tokens (`/v1/messages/count_tokens`), a decision (`/v1/systemone`), an embedding, a rerank, a
  speech, a transcription, an image, an image edit and a realtime session (`/v1/realtime`), asked
  by its own route or by the same path under `/upstream/<model>`, and an audio.cpp task asked at
  `/audioapi/v1/tasks/run` alone: `/upstream/<model>/v1/tasks/run` is not among those routes. Nor
  are those of `sd-server`'s jobs, `/sdcpp/v1/img_gen` for an image and `/sdcpp/v1/vid_gen` for a
  video.
- **It grows without limit**: ai-ctl never empties it, and llama-swap prunes a store held in memory
  alone. Its Activity page counts the lines and reads one page of them, and its totals are bounded
  to a window, 7 days by default. A damaged store keeps llama-swap from starting, `failed to
  create store` in the gateway's log: move the file away, with its `-wal` and `-shm` files, and
  `ai-ctl up` starts a new one, empty, as it does for a store moved away to start afresh.
- **The pause too**: `POST /api/models/pause` unloads every model and is kept in the store, so
  that a gateway paused comes back paused after `ai-ctl down` and `ai-ctl up`, every inference
  refused with 503 `all inference is paused` until `POST /api/models/resume` or the UI's resume.

---

## Sources

- [llama-swap](https://github.com/mostlygeek/llama-swap), its [configuration reference](https://github.com/mostlygeek/llama-swap/blob/v287/docs/config.example.yaml), [routes, `internal/server/server.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/server.go), [video route, `internal/server/videos.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/videos.go), [a model's stop, `internal/process/process_command.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/process/process_command.go) and [`capacity` router, `internal/router/capacity.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/router/capacity.go), [the limit of requests, `internal/router/scheduler/fifo.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/router/scheduler/fifo.go), [its 429, `internal/swaputil/httperror.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/swaputil/httperror.go) and [`/v1/models`, `internal/server/api.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/api.go)
- [llama-swap #1242 — the `capacity` router](https://github.com/mostlygeek/llama-swap/pull/1242)
- [llama.cpp — a slot's context, `tools/server/server-context.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-context.cpp), and [its listener, `tools/server/server-http.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-http.cpp)
- [audio.cpp — its listener, `app/server/http.cpp`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/app/server/http.cpp)
- [whisper.cpp — the server's HTTP library, `examples/server/httplib.h`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/examples/server/httplib.h)
- [Basalt — its listener and its `/health`, `serve/handler.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/handler.py)

# Local Inference Stack

The reference for the LLM stack ai-ctl serves: which engines, which models, which settings and
which clients, each engine's build, arguments and settings being in [llm/](llm/README.md); how they
are measured is in [bench.md](bench.md), how the machine is set up in [toolchain.md](toolchain.md). It rewrites the October 2026 study of local inference on this
machine, corrected by the research of 2026-10-08 and adapted to ai-ctl v2: native builds, one
gateway — llama-swap — that arbitrates the GPU, and nothing running between `ai-ctl up` and
`ai-ctl down` ([gpu/llama-swap.md](gpu/llama-swap.md)).

Values marked *(estimated)* are calculations still to be confirmed on the machine.

The model settings live in the inventory, `~/.config/ai-ctl/inventory.toml`, which `ai-ctl init`
installs with an example of each engine and no model; section 6 quotes an RTX 5090 Laptop's values.

---

## 1. Decisions at a Glance

| Topic | Decision |
|---|---|
| Engine | **Basalt** and **llama.cpp** (`llama-server`), one process per model |
| Runtime | **Native builds** from source, at each project's releases `vX.Y.Z`: llama.cpp for the machine's card, its official `server-cuda` and `server-cuda13` images as a second runtime, for comparison; Basalt with the Python its server runs on, inside the build ([llm/basalt.md](llm/basalt.md)) |
| Gateway | **llama-swap**, the single entry point: it starts and stops the backends by the request's `model` field, none before a request names it; **ai-ctl** runs it between `up` and `down`, with no unit file and no service; each backend runs in a transient systemd scope, ai-ctl's guard at the head of its command ([gpu/ram.md](gpu/ram.md)) |
| Endpoint | The gateway: `http://127.0.0.1:8080/v1` (OpenAI) and `/v1/messages` (Anthropic) |

---

### What Matters with One Request at a Time

With a single active request, generation is bound by **memory bandwidth**: every token reads all
the model's weights again. An engine's multi-user scheduler plays almost no role. The real levers,
in order:

1. the **size of the weights** (the quantization);
2. the **prefill speed** on long agent prompts;
3. the **reuse of the prompt cache** between two turns of the same agent;
4. **speculative decoding** (MTP).

Order of magnitude *(estimated)*: 896 GB/s ÷ ~16 GB of weights gives a ceiling of about 55 tok/s
for a dense 27B, before MTP.

---

## 4. Engine and Runtime

Basalt and llama.cpp serve the chat models, each from a native build, llama.cpp from its official images
too. Each engine has its document: [llm/basalt.md](llm/basalt.md), its build, memory, readiness
and failures, arguments and settings; [llm/llama-cpp.md](llm/llama-cpp.md), its native build or
image, arguments and settings.

---

### Where Models Come From

- **Every download is checked before its first use**, since a model file can be tampered with:
  1. the repository is the one meant, the model's publisher's or one the user admits by name, and the commit downloaded is recorded
     (`hf download --revision`);
  2. the SHA-256 of each file equals the Hub's LFS hash at that commit (`lfs.sha256` returned by
     `HfApi.get_paths_info` in `huggingface_hub`); a small file the Hub keeps outside LFS, such as
     a `config.json`, is checked by its git blob SHA-1 against the Hub's `oid`. A whisper model is
     also checked against the SHA-1 that whisper.cpp's `models/README.md` gives at the tag built;
  3. for an LLM's GGUF, the chat template embedded in it (`tokenizer.chat_template`), which
     llama-server applies to every request, is read and compared with the base model's. A
     poisoned template changes answers or inserts links while the weights stay untouched, and such
     files passed Hugging Face's automated scans (Pillar Security, July 2025; arXiv 2602.04653): a
     difference is explained by a fix Unsloth documents, or admitted by name once read. The other engines need no such
     check today: stable-diffusion.cpp reads no `chat_template` from a text encoder's GGUF and
     builds its prompts itself (no match in its `src/` or `examples/` at `master-975-95b3090`),
     and audio.cpp reads one only for its families `outetts`, `ace_step` and `higgs_audio_tts`
     (at `v0.9.2`): a model of those families would need it. A Basalt pack carries its template
     in its `chat_template.jinja` section, read with the build's own reader and compared the same
     way; a pack that carries none has its prompts rendered by Basalt's own encoder, which is
     compared with the publisher's:

     ```bash
     B=~/.local/share/ai-ctl/builds/basalt/current PACK="$MODELS_DIR/llm/qwen3.8-27b/basalt/Qwen3.8-27B-QUASAR-NVFP4.basalt"
     "$B/python/bin/python3" -I -c 'import sys; sys.path[:0] = [sys.argv[1], sys.argv[1] + "/tools"]
     from serve.engine.modelfile import tokenizer_files; from model_file import ModelFile
     sys.stdout.buffer.write(tokenizer_files(ModelFile(sys.argv[2])).get("chat_template.jinja", b""))' \
         "$B" "$PACK" > pack.jinja
     ```
- **The commands**, for the files of one download, at one commit into one folder, here the 27B's
  UD3.1 file. The projector and the MTP head, downloaded at an earlier commit into the same folder,
  and each Basalt pack take the same lines with their repository, commit, files and folder, a
  pack's template read by the lines above. The downloads themselves are in
  [toolchain.md §5](toolchain.md#5-machine-setup). The hashes are read at the pinned commit, and the template with llama.cpp's own
  reader from the clone `ai-ctl build` keeps (`uvx` fetches its numpy):

  ```bash
  REPO=unsloth/Qwen3.8-27B-GGUF BASE=Qwen/Qwen3.8-27B DIR="$MODELS_DIR/llm/qwen3.8-27b"
  FILES=(Qwen3.8-27B-UD-Q4_K_M.gguf)
  REV=4af51b3542f775b0a8e4b310bfb3f17e01c306c9   # the commit downloaded, as toolchain.md §5 pins it
  # one OK line per file
  curl -sf "https://huggingface.co/api/models/$REPO/revision/$REV?blobs=true" \
    | jq -r --args '.siblings[] | select(.rfilename | IN($ARGS.positional[]))
                    | "\(.lfs.sha256)  \(.rfilename)"' "${FILES[@]}" \
    | (cd "$DIR" && sha256sum -c -)
  # the base model is general.base_model.0.repo_url in the same dump
  uvx --from ~/.local/share/ai-ctl/sources/llama.cpp/gguf-py gguf-dump --no-tensors --json \
      "$DIR/${FILES[0]}" | jq -j '.metadata["tokenizer.chat_template"].value' > gguf.jinja
  curl -sfL "https://huggingface.co/$BASE/raw/main/chat_template.jinja" -o base.jinja
  diff -u base.jinja gguf.jinja
  ```

- **ai-ctl neither downloads nor verifies models**: the commands above are run by hand, and the
  inventory holds no revision or hash (user's decision, 2026-10-10). A model library managed by
  ai-ctl — pins, downloads, checks, template review — is a direction for a later roadmap.

---

## 6. Server Configuration

### 6.1 Architecture

```
Agents' client ─┐                                 ┌► basalt serve (one per model, on ${PORT})
OpenCode ───────┼──► llama-swap 127.0.0.1:8080 ───┤    native build, its own Python
OpenWebUI ──────┘        │                        └► llama-server (one per model, on ${PORT})
                         │                             native build (default) or official image
                         └─ configuration generated by ai-ctl from the inventory

ai-ctl up | down ──► starts and stops llama-swap
```

llama-swap reads the `model` field of each request, stops the running backend when the requested
model needs its place, starts the right one and forwards the request. Its `capacity` router
decides which models may run together, by their VRAM budgets; with the models of section 6, each chat
model and most image and video models run alone, and the speech models
share the GPU with one another (§6.4). Neither llama-server's router mode nor Basalt's own loading
of models is used: llama-swap is the only layer that swaps ([gpu/llama-swap.md](gpu/llama-swap.md)).

**One model ID at a time** for every client: asking for another chat model swaps it in, a reload
of a few tens of seconds.

### 6.3 Model Settings

That machine's inventory holds the settings with their reasons in
comments: a `[defaults.llama-server]` table that every llama-server model gets whatever its backend
(flash attention, batch sizes, `fit-target`, one slot, a 16 GiB prompt cache in RAM, the projector
on the CPU, sampling); a `[defaults.basalt]` table that every Basalt model gets (the KV in
`nvfp4`, one request at a time, `--vision dynamic`, `fit-max-tokens`); the backends — llama.cpp's
native build and its two official images, Basalt's native build — and one `[[models]]` entry per
model ID with its files, flags, context size, VRAM budget and idle `ttl`.

### 6.4 Server and Gateway Arguments

For each model, ai-ctl generates a llama-swap entry whose command runs the current build — or the
backend's image, under `podman run` ([llm/llama-cpp.md §4](llm/llama-cpp.md#4-native-build-or-official-image)) —
with the model's files, context size and flags, and the arguments its kind takes: llama-server's
in [llm/llama-cpp.md §6](llm/llama-cpp.md#6-arguments-behind-the-gateway), Basalt's in
[llm/basalt.md §2](llm/basalt.md#2-arguments-behind-the-gateway), the others' in
[commands.md](commands.md#gateway-config) and their documents.

`ai-ctl gateway config` prints the whole configuration. llama-swap assigns `${PORT}` and listens on
`127.0.0.1:8080` itself; it forwards to `http://127.0.0.1:${PORT}` once the entry's
`checkEndpoint` answers 200: `/health`, and `/` for `sd-server`, which has no `/health`.
Any 200: llama-swap checks neither which process holds the port nor anything only the backend
knows ([security.md §2](security.md#2-what-listens) says what follows). And it reaches a backend
over TCP only. A probe of 2026-10-18 ran llama-swap v263 with one model served on a unix socket,
its `proxy` written `unix://<path>`, `http://unix:<path>` or `unix:<path>`: `-validate` accepts all
three, since it only parses the URL, but the health check never reached the backend, and with
`logLevel: debug` llama-swap logs `health check not ready: unsupported protocol scheme "unix"`.
The same backend on TCP passed. v270 does the same (probe of 2026-11-07): its upstream transport
dials TCP alone.
Each entry but `sd-server`'s and Basalt's also sets `env: ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]`,
and a `podman run` passes `--env LLAMA_API_KEY` into its container; `sd-server` and Basalt read the
key file by their own `--api-key-file`: every backend holds the gateway's API key (§7). An
idle `ttl` of 1800 s stops the backend after 30 minutes without requests, which frees the VRAM
entirely, CUDA context included.

llama-swap reads every `${…}` in its file as a macro, with no escape, and splits `cmd` like a POSIX
shell line after dropping the lines that start with `#`: ai-ctl quotes each word for it and refuses
a path or flag value containing `${`.

The configuration uses llama-swap's **`capacity`** router (`routing.router.use: capacity`, since
v267), with one pool, `vram`: the GPU's usable memory — NVML's total less the memory the driver
reserves, 24043 MiB here with driver 620.70.06 — minus the inventory's `vram_margin_mib`, 1024 by
default, the same as `fit-target`: a model started beside another finds the memory its `--fit`
keeps free, and moves no layer to the CPU. Each model takes its `vram_mib` from the pool
(`capacities.vram`), and llama-swap runs together any models whose budgets fit in it. A model whose
budget exceeds the pool, but not the GPU's usable memory, takes all of the pool, and runs alone; one
whose budget exceeds that memory is refused by `doctor`'s configuration check, `gateway config` and
`up`. Evicting a model costs its `vram_mib`
(`evict_cost`): llama-swap makes room by evicting, among the idle models when they free enough
and among all the running ones otherwise, those whose budgets add up to the least, which are the
quickest to load again. The 27B on llama.cpp and whisper large-v3-turbo need 23089 MiB, past the
pool's 23019, so they never run together; each chat model runs alone. A model with no `capacities` would take nothing and start beside any
other, so ai-ctl writes one for every model; a margin that leaves the pool nothing is refused by
`doctor`'s configuration check, `gateway config` and `up`.

---

## 7. Client Configuration

How llama-swap and llama-server handle an API key was checked on 2026-10-16, with llama-swap
v263 and llama-server `b11538` in front of a fake upstream that logged each request's headers:

- llama-swap with `apiKeys` takes a key as `Authorization: Bearer <key>` or as
  `x-api-key: <key>`. It answers 401 without one on every route that reads data or runs a model,
  `/upstream/<model>/…` included; [security.md §2](security.md#2-what-listens) lists the others.
- It forwards the client's header to the backend unchanged, so a backend started with the same
  key accepts every request that passed the gateway. Its own requests carry no key: `/health`,
  which is public in llama-server, and `/v1/models`, whose 401 it ignores.
- llama-server checks the same two headers. Only `/health`, `/v1/health` and its web UI's files
  are public (`tools/server/server-http.cpp`); ai-ctl builds it without that UI
  ([security.md §7](security.md#build-sources)). It reads the key from `--api-key`, from
  `LLAMA_API_KEY` or from `--api-key-file`; a key given on the command line shows in `ps` to
  every user.
- Without keys, any web page can call both. llama-swap answers every origin with
  `Access-Control-Allow-Origin: *`, llama-server's CORS allows every origin by default, and the
  backends listen on predictable ports from 5800.

**ai-ctl's key.** The first `ai-ctl up` that starts the gateway creates one key in
`~/.local/state/ai-ctl/api-key` (under `$XDG_STATE_HOME` when that is set), readable by the user
only, and keeps it. `up` passes it to llama-swap in the variable `AI_CTL_API_KEY`. The
configuration reads it from there, `apiKeys: ["${env.AI_CTL_API_KEY}"]`, and passes it to each
backend as `LLAMA_API_KEY`, but to `sd-server` and Basalt, which read the key file by their own
`--api-key-file` (§6.4), so neither the configuration nor a command line holds the key,
and llama-swap refuses to start without it. Every client sends it as `Authorization: Bearer
<key>`; `/health` needs none. To change it, remove the file, then run `ai-ctl down` and `ai-ctl
up`.

CORS is left as llama-swap and llama-server set it. llama-swap's own guide says it plainly:
`allowedOrigins` is not access control. A request from an origin it does not list still runs; the
browser only hides the answer from the page. The key is what refuses a page's request.

**Never type the key into a login prompt a browser shows for the gateway**, in a browser used for
browsing; the web UI signs in by a form of its own. llama-swap also takes the key as HTTP Basic
credentials, and asks for them with `WWW-Authenticate: Basic` on a 401 to a request that carries no
`Sec-Fetch-Mode`, as a browser without Fetch Metadata sends. A browser that keeps them can attach
them to a request a page sends to the gateway, such as a form posted to `/api/models/unload`. Since
v277, llama-swap refuses such a request when the browser marks it as another site's; a browser
without Fetch Metadata marks none, and its `GET` still runs
([security.md §3](security.md#what-it-does-not-guard)). ai-ctl, the web UI and the clients below
never need that prompt.

[security.md](security.md) says what follows from these facts: who can reach the gateway and the
backends, what the key guards and what it does not, and the clients that hold it.

### 7.1 The Agents' Client

A separate project's command-line tool, through which Claude Code's agents delegate tasks to the
gateway's models: files in, a file out, one line back. Its first task is image generation, on
`/v1/images/generations`:

- Base URL `http://127.0.0.1:8080/v1`. The key is read from ai-ctl's file at each request, and
  sent only once `ai-ctl status --json` says the gateway runs at a loopback address and the client
  has itself checked that the PID it gives holds the listening socket
  ([security.md §6](security.md#6-clients-that-hold-the-key)).
- The model is the client's setting for the task, or else the one whose capabilities in
  `/v1/models` the task needs — for an image, `image` in `architecture.output_modalities` or
  `capabilities.image_generation`, never `vision` —, refused with the candidates named when none
  or several match ([gpu/llama-swap.md](gpu/llama-swap.md#what-each-model-can-do)).
- It never runs `ai-ctl up` or `down`, nor unloads a model: llama-swap loads one at its first
  request.

For a text task, later:

- The model is the client's setting, one of the inventory's chat models,
  `qwen3.8-27b-basalt`, `qwen4-35b-a3b-basalt` or `qwen3.8-27b-llama`, each a model on an engine:
  ai-ctl chooses none for the client, and none stands in for another when it fails.
- If the client speaks the Anthropic protocol, `/v1/messages` is available; the Responses
  API is at `/v1/responses`, on both engines. Both stream through llama-swap unbuffered, tool
  calls included (checked on llama-server on 2026-10-12). In a Messages stream, llama-server opens
  the text block before it closes the thinking block, which Anthropic's API never does: a strict
  client may refuse it.
- **Per request**, on llama-server; Basalt names the fields it takes beyond OpenAI's in its
  OpenAPI document, `/upstream/<model>/openapi.json` through the gateway:
  - `reasoning_effort`: `none` turns thinking off; `low`, `medium`, `high` go to the template. Use
    `none` or `low` for simple tasks.
  - `response_format` with a `json_schema` for structured, guaranteed-valid output.
  - `reasoning_control: true` lets a client cut an overlong reasoning short, through
    `POST /v1/chat/completions/control` with the action `reasoning_end`. llama-swap does not route
    that endpoint: call it at `/upstream/<model>/v1/chat/completions/control`.
  - `chat_template_kwargs` for any other template parameter.
- **Maximise cache hits**: keep one stable system prompt per kind of sub-agent and put the variable
  content at the end. Each response's `timings.cache_n` tells how many tokens were reused, on both
  engines.

### 7.2 OpenCode

`~/.config/opencode/opencode.json` points it at the gateway and names the inventory's chat models, here
the example of llama.cpp:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "provider": { "llamacpp": {
    "npm": "@ai-sdk/openai-compatible", "name": "Local gateway (llama-swap)",
    "options": { "baseURL": "http://127.0.0.1:8080/v1", "apiKey": "{file:~/.local/state/ai-ctl/api-key}" },
    "models": { "qwen3-4b": {
      "name": "Qwen3 4B (local)", "reasoning": true, "interleaved": { "field": "reasoning_content" },
      "limit": { "context": 6144, "output": 2048 }
    } }
  } },
  "model": "llamacpp/qwen3-4b", "small_model": "llamacpp/qwen3-4b", "share": "disabled"
}
```

OpenCode reads ai-ctl's key from its file, `~` expanded and the final newline dropped (checked with
OpenCode 1.19.0). Each model is named by its `id`, its `context` and `output` within its `ctx_size`;
`reasoning` and `interleaved` send the reasoning back in the history. This context holds one exchange
at most, OpenCode's own instructions and tools taking up to 5,767 tokens on an RTX 5090 Laptop: to work
with it, raise `ctx_size`, measure `vram_mib` again, then raise `limit`. **`small_model` points at a
local model**: OpenCode titles sessions with a remote one by default (gpt-5-nano through Zen), and data
leaves the machine.

OpenCode's install script (`https://opencode.ai/install`) downloads the latest release without checking
it. Download the release's `opencode-linux-x64.tar.gz` instead, check its SHA-256 against the digest
GitHub publishes, then give it to the script, `--binary <path> --no-modify-path`, for `~/.opencode/bin`.

Checked with OpenCode 1.19.0 through the gateway, on an RTX 5090 Laptop's 27B: `grep`, `read`,
`edit` with multi-line code and `bash` calls, a continued session and its title, with no template
error; the turn after a tool call reuses the whole context.

### 7.3 OpenWebUI

OpenWebUI, in a podman container, reaches the gateway at `http://10.0.2.2:8080/v1`.
[openwebui.md](openwebui.md) says how to run it and set its chat, speech and images: the
connection, the empty task model and autocomplete turned off among them.

---

## 8. Upstream and ai-ctl's Place

### 8.1 Neighbouring Tools

- **llama-swap**: a Go proxy, one binary and one YAML file, that starts and stops any
  OpenAI-compatible server (llama.cpp, vLLM, a container) according to the `model` field, with idle
  TTLs, a router that runs models together while their declared resources fit, health checks,
  unload endpoints, `/running`,
  `/upstream/<model>` passthrough, a web UI and logs. It also fronts whisper.cpp, audio.cpp,
  stable-diffusion.cpp and ComfyUI. **Chosen as the gateway** ([gpu/llama-swap.md](gpu/llama-swap.md)); it measures no
  VRAM: ai-ctl gives it each model's budget.
- **llama-benchy**: llama-bench-style measurements against any OpenAI-compatible endpoint — prompt
  and generation speeds by context depth, TTFT, prefix caching.
- **GuideLLM** (vLLM project): load profiles and TTFT/ITL distributions against any
  OpenAI-compatible server; no multi-turn mode found.

### 8.2 What ai-ctl Keeps

| Piece | Why upstream does not cover it |
|---|---|
| `doctor` | Driver, toolkit and compiler versions, CDI, power profile, display on the iGPU, model files: outside llama.cpp's scope |
| Native builds | Exact commit, kernels for the machine's card, versioned builds with rollback, the CUDA 13.2 guard |
| Gateway | llama-swap's configuration generated from the inventory, each model's VRAM budget in the `capacity` router's pool; the gateway run between `up` and `down`, `down` returning once the VRAM is free |
| Bench | Multi-turn agent sessions measured through `timings.cache_n`, MTP acceptance from `/metrics`, and the runtime of each run — which neither llama-benchy nor GuideLLM records |

---

## 9. Checklist

The items on the logs are llama-server's. Both engines give `/metrics` and `timings.cache_n`;
Basalt's drafts are read there by position ([bench.md](bench.md#basalt)).

- [ ] Display on the iGPU, laptop on mains power, profile `performance`
- [ ] CUDA toolkit other than 13.2 for native builds
- [ ] For the image runtime: `nvidia-ctk cdi list` contains `nvidia.com/gpu=all`
- [ ] Logs: model entirely on the GPU, nothing moved by `--fit`
- [ ] Logs: `draft-mtp` loaded, acceptance rate sound in `/metrics`
- [ ] Same model ID in the agents' client's setting for text and in OpenCode (`model` **and** `small_model`); OpenWebUI's task model left empty
- [ ] OpenWebUI autocomplete off
- [ ] `timings.cache_n` high from an agent's second turn on

---

## Sources

- [OCTO Talks! — Llama.cpp, SGLang, vLLM: quel framework pour votre assistant de code ?](https://blog.octo.com/llama.cpp-sglang-vllm--quel-framework-d%27inference-llm-choisir-pour-votre-assistant-de-code)
- [llama.cpp issue #21255 — CUDA 13.2 and IQ3_S](https://github.com/ggml-org/llama.cpp/issues/21255)
- [llama.cpp discussion #27164 — Qwen3.8 corrupted output on older CUDA builds](https://github.com/ggml-org/llama.cpp/discussions/27164)
- [Unsloth — Qwen3.8-27B GGUF](https://huggingface.co/unsloth/Qwen3.8-27B-GGUF)
- [Unsloth — Qwen3.6 guide (MTP, NVFP4, sampling)](https://unsloth.ai/docs/models/qwen3.6)
- [Unsloth — Qwen3.8 guide](https://unsloth.ai/docs/models/qwen3.8)
- [Qwen — Qwen3.8-27B chat template](https://huggingface.co/Qwen/Qwen3.8-27B/blob/main/chat_template.jinja)
- [llama.cpp — `gguf-dump`](https://github.com/ggml-org/llama.cpp/blob/master/gguf-py/gguf/scripts/gguf_dump.py)
- [Pillar Security — LLM backdoors at the inference level: poisoned templates](https://www.pillar.security/blog/llm-backdoors-at-the-inference-level-the-threat-of-poisoned-templates), [chat template backdoors across 18 models and 4 engines](https://www.pillar.security/blog/from-discovery-to-large-scale-validation-chat-template-backdoors-across-18-models-and-4-engines), [arXiv 2602.04653](https://arxiv.org/pdf/2602.04653v3)
- [Atomic Chat — Qwen 3.8 27B locally (architecture, benchmarks)](https://atomic.chat/blog/guides/how-to-run-qwen-3-8-locally)
- [llama-swap](https://github.com/mostlygeek/llama-swap), [the `capacity` router (#1242)](https://github.com/mostlygeek/llama-swap/pull/1242), [quickstart](https://www.glukhov.org/llm-hosting/llama-swap/), [configuration reference](https://github.com/mostlygeek/llama-swap/blob/v270/docs/config.example.yaml)
- [llama-benchy (NVIDIA forums)](https://forums.developer.nvidia.com/t/new-tool-llama-benchy-llama-bench-style-benchmarking-for-any-llm-backend-vllm-sglang-llama-cpp-etc/356698)
- [GuideLLM](https://github.com/vllm-project/guidellm)
- [OpenCode — provider configuration](https://opencode.ai/docs/providers/)

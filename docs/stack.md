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
| Engine | **Basalt** for Qwen3.8-27B and Qwen4-35B-A3B, **llama.cpp** (`llama-server`) for the 27B as the fallback, one process per model ([Decisions](#decisions)) |
| Runtime | **Native builds** from source, at each project's releases `vX.Y.Z`: llama.cpp for the machine's card, its official `server-cuda` and `server-cuda13` images as a second runtime, for comparison; Basalt with the Python its server runs on, inside the build ([llm/basalt.md](llm/basalt.md)) |
| Gateway | **llama-swap**, the single entry point: it starts and stops the backends by the request's `model` field, none before a request names it ([Decisions](#decisions)); **ai-ctl** runs it between `up` and `down`, with no unit file and no service; each backend runs in a transient systemd scope, ai-ctl's guard at the head of its command ([gpu/ram.md](gpu/ram.md)) |
| Second engine | **vLLM**, only for a targeted NVFP4 test. **SGLang abandoned** on this machine |
| Chat models | **Qwen3.8-27B** on Basalt, its QUASAR NVFP4 pack; **Qwen4-35B-A3B** on Basalt, its NVFP4 pack; **Qwen3.8-27B** on llama.cpp, GGUF UD-Q4_K_M + MTP head; each under an id of its own |
| Concurrency | **1 slot**: one request at a time, with the whole context |
| Context | 144K tokens for the 27B on Basalt, an image read at any point ([Decisions](#decisions)), 512K for Qwen4-35B-A3B, both in 4-bit KV; 96K for the 27B on llama.cpp, with MTP |
| Endpoint | The gateway: `http://127.0.0.1:8080/v1` (OpenAI) and `/v1/messages` (Anthropic) |

---

## 2. Hardware and Usage Profile

| Component | Value |
|---|---|
| GPU | RTX 5090 Laptop, 24 GB GDDR7, ~896 GB/s, Blackwell sm_120 |
| CPU | Intel Core Ultra 9 275HX |
| RAM | 64 GB DDR5 |
| OS | Fedora 44 |
| Driver | NVIDIA 620.70.06, CUDA driver API 13.5 (2026-11-12) |

Uses, by priority:

1. **Tasks delegated by Claude Code's agents**, through the agents' client (§7.1): code, text,
   tasks within a local model's reach. They run **one after the other**. A global task may take longer than with five agents in parallel; in exchange, each
   request gets a larger context and a higher throughput.
2. **OpenCode** in agentic mode, for code.
3. **OpenWebUI** and its plugins, for chat.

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

## 3. The OCTO Article of May 2026

[The article](https://blog.octo.com/llama.cpp-sglang-vllm--quel-framework-d%27inference-llm-choisir-pour-votre-assistant-de-code)
compares llama.cpp, vLLM and SGLang for a coding assistant, with Devstral-Small-2-24B.

**Useful for the concepts**: the role of the KV cache, prefill versus decode, each engine's
philosophy.

**Useless for choosing on this laptop**:

- The hardware is datacenter-grade: an L40S 48 GB for llama.cpp, two H100 80 GB for vLLM and
  SGLang, for teams of 2 to 100 users.
- llama.cpp runs neither on the same GPU nor with the same quantization as the other two. **Only
  the vLLM / SGLang comparison is fair.**
- The article states that vLLM recomputes the common prefix on every request. **That is wrong**:
  automatic prefix caching is on by default in vLLM's V1 engine.
- llama.cpp is underrated there: it has continuous batching, parallel slots and a prompt cache in
  RAM.

**Verdict**: a three-engine comparison is not worth it for this use case.

---

## 4. Engine and Runtime

Basalt serves two of the three chat models, and llama.cpp the 27B should Basalt fail
([Decisions](#decisions), 2026-12-15), each from a native build, llama.cpp from its official images
too. Each engine has its document: [llm/basalt.md](llm/basalt.md), its build, memory, readiness
and failures, arguments and settings; [llm/llama-cpp.md](llm/llama-cpp.md), llama.cpp weighed
against vLLM and SGLang, its native build or image, arguments and settings.

---

## 5. Models

| | Qwen3.8-27B, Basalt | Qwen4-35B-A3B, Basalt | Qwen3.8-27B, llama.cpp |
|---|---|---|---|
| Id | `qwen3.8-27b-basalt` | `qwen4-35b-a3b-basalt` | `qwen3.8-27b-llama` |
| Role | The clients' default | The fastest, and the longest context; no fallback | The 27B should Basalt fail |
| Architecture | Dense 27B, hybrid attention | Mixture of experts, 35B, 3B active: 256 routed experts per layer, 8 per token, and a shared one; hybrid attention | Dense 27B, hybrid attention |
| Files | QUASAR NVFP4 pack (21.1 GB), its MTP and DFlash 2 drafters inside | NVFP4 pack (34.4 GB), its MTP and DFlash 2 drafters inside | UD-Q4_K_M as re-uploaded on 2026-11-11, UD3.1 (16.6 GB), + MTP Q4_0 (1.37 GB) |
| Vision | Yes, its tower inside the pack, on the GPU | Yes, its tower inside the pack, on the GPU | Yes, `mmproj-F16` (~0.9 GB, kept on the CPU) |
| Native context | 262K | 1M | 262K |

The architectures and the packs' contents are Basalt's guides of the two models at v0.10.0.

**Vision.** On Basalt the tower reads an image on the GPU in VRAM it borrows for it ([llm/basalt.md](llm/basalt.md#1-the-engine)): on
2026-12-19, through the gateway, the 27B read a picture in 1.2 s on Basalt and in 23.2 s on
llama.cpp, Qwen4-35B-A3B in 0.6 s. On llama.cpp the projector stays on the CPU
(`no-mmproj-offload`), which saves its 0.9 GB of VRAM but makes an image slow to read. llama-server v1.2.0 caps a Qwen-VL image at
2116 tokens by default, the model taking up to 4096, as its log says at each load; the 27B read a 2048×2048 image in
69 s at the end of a conversation of 91K tokens (2026-12-20), and a 1024×1024 image, 1024 tokens, in 24 to 30 s (2026-10-30, through
OpenWebUI). OpenWebUI compresses the images it sends to 1024 a side
([openwebui.md §7](openwebui.md#7-images)). On the GPU, the 27B's projector would add its 0.9 GB
and its working set to a budget of 20876 MiB.

Every GGUF file name above exists in the Unsloth repositories (checked 2026-10-08). Unsloth
re-uploaded the Qwen3.8-27B GGUFs on 2026-08-19/20 with its Dynamic V3.0 quantization (about 10 %
better accuracy at the same size), then on 2026-11-11, UD3.1, the file the inventory reads.

### Where Models Come From

- **GGUF files come from Unsloth** (`unsloth/<model>-GGUF`), preferred for quality, with its
  Dynamic (`UD-*`) quantizations; never from a re-upload by another account, even one claiming to
  be identical (user's decision, 2026-10-09).
- **The other models come from their publisher, in a format their engine reads** — speech-to-text,
  text-to-speech, image generation; failing that, from the engine project's own conversions
  (`ggerganov/whisper.cpp`, `audio-cpp/audio.cpp-gguf`, `leejet/…`). A repackaging by a third
  party, such as Comfy-Org, is admitted only for a file the publisher does not offer in a format
  the engine reads, named file by file: today Comfy-Org's MiniMax-H3 video VAE,
  `vae/minimax_h3_video_vae_fp16.safetensors`, which HyperFlow H3 Flash loads (user's word,
  2026-12-05), and `Aratako/Ministral-3-3B-Base-2512-TextOnly`, ERNIE-Image Turbo's text
  encoder, its tensors checked equal to Baidu's ([image/models.md §3](image/models.md#3-downloads)). A file converted here by the engine's own converter from the publisher's file,
  such as stable-diffusion.cpp's `sd-cli -M convert`, counts as the publisher's (user's word,
  2026-12-05); four image and video files are so converted
  ([image/models.md §3](image/models.md#3-downloads)). An LLM used as an image
  model's text encoder comes as a GGUF from its publisher or from Unsloth (user's decision,
  2026-10-20).
  Set aside: no third party at all, which seemed to rule out Qwen-Image 2.1 until
  stable-diffusion.cpp was found to load Qwen's own diffusers VAE (probed 2026-10-20 at
  `master-975-95b3090`); Comfy-Org as a general source. A publisher's format the engine does not
  read is, for instance, Mistral's `consolidated.safetensors` with voices as `.pt` pickles for
  Voxtral, or Fish Audio's `codec.pth`: audio.cpp reads its own GGUF of them.
- **Basalt's packs come from Basalt's author, each admitted by name** (user's decision,
  2026-12-17): `Qwen3.8-27B-QUASAR-NVFP4.basalt` of `jesdga/Qwen3.8-27B-Basalt` and
  `Qwen4-35B-A3B-NVFP4.basalt` of `jesdga/Qwen4-35B-A3B-Basalt`, the format Basalt reads, which no
  publisher offers. The 27B's is made from QUASAR's NVFP4 checkpoint of the model, a third party's,
  and each holds drafters of other authors. Another pack enters only by its name, here, and goes
  through the checks below like any download.
- **Every download is checked before its first use**, since a model file can be tampered with:
  1. the repository is one the rules above admit, and the commit downloaded is recorded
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

- **Checked on 2026-10-10**, at the commits [toolchain.md §5](toolchain.md#5-machine-setup) pins: every SHA-256 equal to the Hub's. The 27B's
  template differs from Qwen's (`Qwen/Qwen3.8-27B` at `1d4bf0f`) in control flow only: no text added
  to the prompt, no link, nothing outside ASCII, and a last comment on Unsloth's fixes. On Unsloth's
  model card: the `developer` role treated as `system`, and tool calling (nested arguments rendered
  as JSON; arguments taken only as an object, a JSON string raising an error). Not documented there:
  the leading system and developer messages merged into one, a later system message raising an error
  (the template's comment names it); a conversation with no user message accepted;
  `reasoning_effort: "high"` read as `xhigh` — Qwen's template rejects `high`, which §7.1 passes on.
  The user accepted it as shipped, these three included, to be tested through the gateway.
- **Checked on 2026-12-19**, Basalt's packs at the commits they were downloaded at,
  `jesdga/Qwen3.8-27B-Basalt` at `10c9a90e` and `jesdga/Qwen4-35B-A3B-Basalt` at `4fb875b2`, the
  same files at `main` that day: each SHA-256 equal to the Hub's. The 27B's template is Qwen's
  (`Qwen/Qwen3.8-27B` at `37561816`) without its `generation` block, which marks the training mask:
  the text rendered is the same, with no link and nothing outside ASCII. Qwen4-35B-A3B's pack
  carries none: Basalt v0.10.0 renders its prompts with `serve/models/qwen4_encoding.py`, Qwen's own
  `encoding_qwen4.py` (`Qwen/Qwen4-35B-A3B` at `c93e56b8`) whose encoder is unchanged, only its
  methods that make tokens taken out. The 27B's UD3.1 file, `unsloth/Qwen3.8-27B-GGUF` at
  `4af51b35`: its SHA-256 equal to the Hub's on 2026-12-07, and its template the same bytes as the
  upload's of 2026-08-19, checked on 2026-10-10 above.
- **ai-ctl neither downloads nor verifies models**: the commands above are run by hand, and the
  inventory holds no revision or hash (user's decision, 2026-10-10). A model library managed by
  ai-ctl — pins, downloads, checks, template review — is a direction for a later roadmap.

### Why Qwen3.8-27B

- Released on **2026-08-14**. It replaces Qwen3.6-27B at the same size, so the same memory footprint.
- A clear step up in agentic work according to Alibaba: Terminal Bench 2.1 from 63.4 to 73.0,
  SWE-bench Pro from 53.5 to 61.7.
- **Hybrid architecture**: 16 blocks of (3 Gated DeltaNet layers + 1 attention layer). Only
  **16 layers of 64** keep a KV cache, with 4 KV heads of dimension 256. That makes about
  **64 KiB per token in f16** and **~34 KiB in q8_0** *(calculation)*. The other 48 layers keep a
  fixed-size state.
- **Adjustable thinking**: `xhigh` by default, `medium` and `low` available, and it can be turned
  off.
- It needs a recent llama.cpp: older CUDA builds produced corrupted output on its DeltaNet layers
  (llama.cpp discussion #27164).

### Recommended Sampling (Qwen, Unsloth)

| Parameter | Thinking, general | Thinking, precise code | No thinking |
|---|---|---|---|
| temperature | 1.0 | 0.6 | 0.7 |
| top_p | 0.95 | 0.95 | 0.80 |
| top_k | 20 | 20 | 20 |
| min_p | 0.0 | 0.0 | 0.0 |
| presence_penalty | 0.0 | 0.0 | 1.5 |

llama-server defaults to "precise code", by the inventory's `[defaults.llama-server]`. Basalt takes
the checkpoint's `generation_config.json`: temperature 1.0, top-p 0.95, top-k 20 for
Qwen4-35B-A3B (Basalt's guide at v0.10.0). Clients override per request.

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

### 6.2 VRAM Budgets

Each chat model's `vram_mib`, its peak with its context filled, and what it leaves of the pool the
gateway shares, 23019 MiB here (§6.4):

| Model | Context | `vram_mib` | Measured |
|---|---|---|---|
| `qwen3.8-27b-basalt` | 147,456 | 23893 | On 2026-12-21, Basalt v0.10.0, while it read a 2048×2048 image at the end of a conversation of 140K tokens, 1,513 MiB above its peak at the context's limit without one: past the pool, which it takes whole, 150 MiB left of the GPU's 24043 |
| `qwen4-35b-a3b-basalt` | 524,288 | 23413 | On 2026-12-21, Basalt v0.10.0, the context filled to its limit; an image read at the end of a conversation of 517K tokens raised nothing: past the pool, which it takes whole |
| `qwen3.8-27b-llama` | 98,304 | 20876 | On 2026-12-20, llama.cpp v1.2.0 ([llm/llama-cpp.md §5](llm/llama-cpp.md#5-the-27bs-vram-budget)), an image read on the CPU raising nothing: 2143 MiB left, too few for any other model |

Each was read by `ai-ctl bench run` and by a 2048×2048 image asked at the end of a conversation that
fills its context, after a reboot on mains power, nothing but the desktop's few MiB beside on the GPU
(2026-12-20, roadmap `basalt-adoption`); the Basalt models with their KV in `nvfp4` and their vision
on, one request at a time. The 27B's tower takes its encoder's 1,651 MiB beside the conversation
([llm/basalt.md](llm/basalt.md#1-the-engine)), so its image sets its budget. Basalt sizes its
pool of KV pages at its start from the VRAM free, and refuses the load when that pool cannot hold
one conversation of the whole context ([llm/basalt.md](llm/basalt.md#1-the-engine)).

Their RAM, `ram_mib`, which the guard checks before each start, was measured apart
([gpu/ram.md](gpu/ram.md#measuring-a-models-ram)): 8896, 8125 and 18784 MiB.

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
pool's 23019, so they never run together; each chat model runs alone (§6.2). A model with no `capacities` would take nothing and start beside any
other, so ai-ctl writes one for every model; a margin that leaves the pool nothing is refused by
`doctor`'s configuration check, `gateway config` and `up`.

Decided: the capacity router, in place of the `matrix` sets ai-ctl computed from the same
budgets, one per largest combination of models that fit together, and of their bound of 20000
sets (the user, 2026-11-07, in phase 0 of `capabilities-status-and-updates`). The router does
natively what the sets computed, with no list to grow: on that machine's 13 models made
fake, behind v270, both kept the same models running after each of 19 requests across every
model (probe of 2026-11-07). Set aside: the sets, which reimplemented what llama-swap now does
and grew combinatorially with the models that fit beside another, so that v263 read 53000 of them
in 19.5 s and 84000 in 53.5 s, past the 30 s `up` waits for it (probed in the fixes of
`audio-image-backends`' review); and with them the bound of 20000 sets decided on 2026-11-05,
which refused its inventory with about 26 more speech models of its sizes.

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

## Decisions

### 2026-12-22 — No model loaded at the gateway's start

Decided by the user on 2026-12-22, outside a roadmap: the inventory marks no model
`preload = true`, so that `ai-ctl up` starts llama-swap alone and the first request loads the model
it names. It shapes §1, §5 and §7.2.

- Set aside: the clients' default, `qwen3.8-27b-basalt`, loaded at the start, though it is the most
  common use: a first request for another model, such as an image, waits for the 27B to load, then
  to stop, before its own model starts.
- Set aside: `ai-ctl up <model>`, which would load a model a few seconds before the first request
  that names it does.
- Facts: the 27B on Basalt is ready 5.8 s after its start and gives its VRAM back 1.2 s after a
  SIGTERM (probes of 2026-12-17 on v0.8.0, roadmap `basalt-adoption`). A request whose model would
  evict one still loading waits in llama-swap's queue until that load ends (v285's
  `internal/router/scheduler/fifo.go`, read on 2026-12-22).
- Facts: the choice costs the first request to the 27B after `up` the wait for its load, as every
  model's first request after the 30 minutes idle of its `ttl`.

### 2026-12-21 — The KV in `nvfp4`, set per model

Decided by the user on 2026-12-21, in the roadmap `basalt-adoption`, its phase 4: both Basalt models
keep their KV cache in 4 bits, `kv = "nvfp4"` of `[defaults.basalt]`, chosen on 2026-12-17 for the
contexts it serves, its quality then unmeasured; and each model can take `int8` by its own flag. It
shapes §6.2 and [llm/basalt.md §3](llm/basalt.md#3-settings-not-to-miss).

- Set aside: `int8` on both, 98,304 tokens at most for the 27B against 147,456.
- Set aside: `int8` on Qwen4-35B-A3B alone, which serves it the same context for about 4 GiB more of
  RAM: its answers were no better.
- Facts: the 24 tasks of the quality bench once on each model, 90.5 for the 27B and 92.4 for
  Qwen4-35B-A3B, against 88.7 on 23 tasks and 93.1 in `int8`, within one pass's noise of about 5
  points (hour of session of 2026-12-20 and 2026-12-21). Qwen4-35B-A3B's French summary ten times in
  each, read with the KV hidden: a phrase that does not hold in 4 texts of 10 against 5 in `int8`
  (test of 2026-12-21). No request passed 70,428 tokens: beyond, five codes hidden along the text
  were given back, at up to 492K for Qwen4-35B-A3B and 151K for the 27B (probes of 2026-12-17).
- Revisit: when a long session's answers turn worse, by `int8` on that model first.

### 2026-12-20 — 147,456 tokens for the 27B on Basalt

Decided by the user on 2026-12-20, in the roadmap `basalt-adoption`, its phase 4: the 27B on Basalt
serves 147,456 tokens, so that an image is read at any point of a conversation, as the model's
declared capabilities say. It shapes §1, §6.2 and §7.2, and [llm/basalt.md](llm/basalt.md).

- Set aside: 163,840 tokens, the most whose KV fits the card in 4 bits, Basalt's dry run giving
  168K, with an image refused past about 148K when it is the first since the engine started or
  within the conversation itself: a 400 a client cannot foresee, for 16,384 tokens more.
- Set aside: the context past the card in RAM, `--kv-resident`, which Basalt refuses beside
  `--kv nvfp4` on the 27B; in `int8` every decoded token reads each position in RAM over the bus,
  79 tok/s with all on the card against 15.7 with 64K positions in RAM, at a prompt of 250K
  (Basalt's guide of the 27B at v0.8.0, a desktop RTX 5090).
- Set aside: the image encoder on the CPU, `--vision cpu`, which takes no VRAM: it needs a
  `basalt-vision` program the recipe does not build, and Basalt calls it slow, unmeasured here.
- Set aside: a larger `vram-reserve-mib`: at 163,840 tokens, 1,024 MiB more refuse the start, the
  KV needing 3,288 MiB against 2,283 left.
- Facts: probes of 2026-12-20 and 2026-12-21 with a 2048×2048 image of 4,117 tokens. At 163,840 the conversation
  takes about 17.7 KiB a token above the 19,785 MiB of the loaded model, of the card's usable
  24,043 MiB; the image was refused after a conversation of 160,928 tokens and within one of
  156,713. At 147,456 it was read after 144,541, within a prompt of 144,467 and after 147,017, where
  the GPU held 22,357 MiB beside the encoder's 1,651: some 35 MiB left, nothing else on it. §6.2
  gives the peak while an image is read. OpenCode's input limit goes from 139,264 to 122,880 tokens.
- Revisit: when Basalt moves the conversation into RAM to make the encoder's room in both cases, or
  when a release takes less VRAM for the encoder or the KV.

### 2026-12-17 — One id per model and engine

Decided by the user on 2026-12-17, at the opening of the roadmap `basalt-adoption`, built in its
phase 2: each pair of model and engine has an id of its own, `qwen3.8-27b-basalt`,
`qwen4-35b-a3b-basalt` and `qwen3.8-27b-llama`, so that two like models on two engines are told
apart by their name. The client names the one it wants, and no engine stands in for another by
itself. It shapes §1, §5, §7.1 and §7.2.

- Set aside: one id per model, `qwen3.8-27b` as before, the engine behind it switched when one
  fails: the client could not tell which engine answered, and ai-ctl would choose for it.
- Facts: the 27B runs as two files on the two engines, a QUASAR NVFP4 pack on Basalt and Unsloth's
  UD-Q4_K_M on llama.cpp, at 154 and 79 tokens a second at 8K ([bench-results.md](bench-results.md)).

### 2026-12-17 — Basalt's packs admitted by name

Decided by the user on 2026-12-17, at the opening of the roadmap `basalt-adoption`: the two packs
the decision of 2026-12-15 serves come from Basalt's author, and §5 admits them by name, each
pinned, hashed and its chat template compared as every download (§5, Where Models Come From).

- Set aside: the rule as it stood, the publisher or Unsloth alone, which would leave Basalt nothing
  to serve: no publisher offers a pack, and the 27B's is made from QUASAR's checkpoint, not Qwen's.
- Set aside: packs converted here by Basalt's converter from the publisher's weights, which would
  count as the publisher's: the 27B's checkpoint and both packs' drafters are not the publisher's,
  and the packs the trial measured are the author's.
- Facts: the files, their commits and their checks of 2026-12-19 are in §5; the packs' cards
  name their sources, QUASAR's checkpoint and the drafters.
- Revisit: when a pack changes upstream, or Basalt's author publishes a pack of another model to
  serve.

### 2026-12-15 — Qwen3.8-27B and Qwen4-35B-A3B on Basalt, the 27B on llama.cpp as the fallback

Decided by the user on 2026-12-15, in the roadmap `moe-engines-trial`, on its benches of 2026-12-02 to 2026-12-15:
ai-ctl will serve Qwen3.8-27B and Qwen4-35B-A3B on [Basalt](https://github.com/jesdga95/basalt), an
inference engine with its own NVFP4 packs, and keep the 27B on llama.cpp should Basalt fail. The
roadmap `basalt-adoption` built it; it shapes §1 and §4 to §7, and [llm/basalt.md](llm/basalt.md).

| | Qwen4-35B-A3B, Basalt | Qwen3.8-27B, Basalt | Qwen3.8-27B, llama.cpp |
|---|---|---|---|
| File | NVFP4 pack, 34.4 GB | QUASAR NVFP4 pack, 21.1 GB | Unsloth UD-Q4_K_M as re-uploaded on 2026-11-11, 16.6 GB, and its MTP head |
| Decode at 8K, tok/s | 320 | 154 | 79 |
| Prefill at 8K, tok/s | 15,517 | 6,076 | 1,757 |
| The processes' own memory in RAM | 15.1 GiB | 6.1 GiB | 5.7 GiB |
| Quality, mean of 24 tasks on 100 | 93.1 | 88.7, on 23 tasks | 88.3 |

- Set aside: Qwen3.8-Flash-Next, whose experts sit in RAM: 28 to 32 GiB held, too much for the user beside daily
  development, where 15 GiB are accepted. Qwen4-35B-A3B's 8-bit pack, for the same reason.
- Set aside: Strata, an engine made for mixtures of experts, as fast as Basalt on Qwen4-35B-A3B in a smaller quantization, 334 tok/s
  for 14.9 GiB, and level in quality; it runs no dense model, so the 27B would have needed a second engine beside it.
- Set aside: Qwen4-35B-A3B on llama.cpp, at 184 tok/s at 8K. In quality it is not told apart from Basalt: 90 then 80
  over two passes, against 81 then 94, the two tasks on images left out. The model therefore has no
  fallback, which the user accepted on 2026-12-17.
- Set aside: more passes of the quality bench, which would have ranked nothing: the same pair moved by up to 14 points
  between passes, so the three above are level, and speed and memory decided.
- Facts: every pair measured, with the method, is in [bench-results.md](bench-results.md). Speeds are medians of three requests on 2026-12-13, at night after a reboot, at a context of 98,304, on Basalt v0.7.3 and
  llama.cpp v1.1.1; Qwen4-35B-A3B on llama.cpp was timed on 2026-12-09. The tasks ran once each, from 2026-12-13 to
  2026-12-15, and no hosted model ran them.
- Facts: Basalt died once on a SIGBUS, on the 8-bit pack with 28 GiB of experts in RAM, on 2026-12-14, and
  restarted once the same night after an image ran past its time. Bounded at 26 GiB, it finished the next night's tasks. Only real
  use will tell how stable it is.
- Left to the adoption: the packs come from Basalt's author, the 27B's built on a third party's checkpoint, QUASAR, and both
  hold their drafters; §5 admits them by name since 2026-12-17 (the entry above).
- Revisit: when Basalt fails in real use, or when a model that fits the same memory does clearly better.

### 2026-12-13 — Qwen3.6-35B-A3B removed, no fast model until its successor

Decided by the user on 2026-12-13, in the roadmap `moe-engines-trial`: Qwen3.6-35B-A3B, far behind
newer models on the published LLM benchmarks, leaves the inventory, the OpenCode configuration and
the machine; the 27B is the one chat model until the trial names a fast one (§1, §5, §6, §7.2).

- Set aside: keeping it until its successor enters the inventory; the user removed it at once.
- Facts: 19926 MiB of VRAM at its peak, `ai-ctl bench run` on 2026-11-14; 18.6 GB on disk.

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

# Local Inference Stack

The reference for the LLM stack ai-ctl serves: which engines, which models, which settings and
which clients; how they are measured is in [bench.md](bench.md), how the machine is set up in
[toolchain.md](toolchain.md). It rewrites the October 2026 study of local inference on this
machine, corrected by the research of 2026-10-08 and adapted to ai-ctl v2: native builds, one
gateway — llama-swap — that arbitrates the GPU, and nothing running between `ai-ctl up` and
`ai-ctl down` ([gpu/llama-swap.md](gpu/llama-swap.md)).

Values marked *(estimated)* are calculations still to be confirmed on the machine.

The model settings live in the inventory, [`deploy/inventory.toml`](../deploy/inventory.toml),
which `ai-ctl init` installs; that file is the source of truth for every value quoted in section 6.

---

## 1. Decisions at a Glance

| Topic | Decision |
|---|---|
| Engine | **Basalt** for Qwen3.8-27B and Qwen4-35B-A3B, **llama.cpp** (`llama-server`) for the 27B as the fallback, one process per model ([Decisions](#decisions)) |
| Runtime | **Native builds** from source, at each project's releases `vX.Y.Z`: llama.cpp for sm_120a, its official `server-cuda` and `server-cuda13` images as a second runtime, for comparison; Basalt with the Python its server runs on, inside the build (§4.5) |
| Gateway | **llama-swap**, the single entry point: it starts and stops the backends by the request's `model` field; **ai-ctl** runs it between `up` and `down`; no systemd unit |
| Second engine | **vLLM**, only for a targeted NVFP4 test. **SGLang abandoned** on this machine |
| Chat models | **Qwen3.8-27B** on Basalt, its QUASAR NVFP4 pack, preloaded; **Qwen4-35B-A3B** on Basalt, its NVFP4 pack; **Qwen3.8-27B** on llama.cpp, GGUF UD-Q4_K_M + MTP head; each under an id of its own |
| Concurrency | **1 slot**: one request at a time, with the whole context |
| Context | 160K tokens for the 27B on Basalt, 512K for Qwen4-35B-A3B, both in 4-bit KV; 96K for the 27B on llama.cpp, with MTP |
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
([Decisions](#decisions), 2026-12-15): §4.5 says how Basalt runs. §4.1 to §4.3 weigh llama.cpp
against vLLM and SGLang as of October 2026, before Basalt was measured, and §4.4 how llama.cpp
runs.

### 4.1 llama.cpp, the GGUF Engine

| Argument | Detail |
|---|---|
| VRAM | GGUF quantizes everything, including the large embedding table (248K-token vocabulary). Qwen3.8-27B fits in 16.5 GB in UD-Q4_K_M. vLLM's recipe for the same model in NVFP4 announces 24.6 GiB (weights + FP8 KV) on one GPU: above 24 GB. |
| Preallocation | vLLM and SGLang reserve VRAM up front. The April 2026 bench on Qwen3.5-9B showed it: 7.1 GB for llama-server in Q5_K_M against 23.6 GB for SGLang in AWQ. |
| RAM put to use | Prompt cache in RAM (`--cache-ram`), MoE expert offload (`--n-cpu-moe`): the 64 GB serve a purpose. |
| Router mode | Several models behind one endpoint, one in VRAM, switched by the request's `model` field. |
| MTP | With one request, about 1.4× announced on dense models with 2 draft tokens. |
| Startup | Loading in ~10–20 s *(estimated)*, against minutes for vLLM and SGLang (compilation, preallocation). |

### 4.2 vLLM: a Second Engine, Tested on a Criterion

**What would make it interesting:**

- **NVFP4 W4A4** on Blackwell really uses the FP4 tensor cores. It speeds up **prefill** above all,
  the weak point of a laptop GPU facing 40K-token agent prompts.
- NVIDIA publishes `Qwen3.6-27B-NVFP4` (June 2026) and Unsloth an NVFP4 Qwen3.6-27B with MTP.

**What holds it back here:**

- Qwen3.8-27B in NVFP4 does not fit in 24 GB: it would mean going back to Qwen3.6-27B, clearly
  weaker at agentic work (section 5).
- The community figures for "one RTX 5090" (~80 tok/s, 218K context with NVFP4 and MTP) come from
  the **desktop** card, which has 32 GB. They do not transfer to this 24 GB laptop.
- Prefix caching for hybrid models (Gated DeltaNet) is still **experimental**: `align` mode, block
  boundaries of 784 tokens on the 27B in LMCache's recipe. A July 2026 change added
  `--enable-mamba-fine-grained-prefix-cache`, which can reuse a prefix ending mid-block, but only
  under conditions (align mode, MTP or EAGLE speculative decoding); it is off by default.
- One vLLM process serves one model, and startup is slow.
- With sequential sub-agents, its main strength — the multi-request scheduler — goes unused.

**Criterion to run the test**: **prefill dominates** the tasks' time — for example every call sends
more than 30–40K new tokens and the prompt cache reuses little. Then compare "Qwen3.6-27B NVFP4 +
vLLM" with "Qwen3.8-27B + llama.cpp" using the protocol of [bench.md](bench.md).

### 4.3 SGLang: Abandoned for This Machine

- Same constraints as vLLM (everything in VRAM, Hugging Face formats), with no advantage of its own
  here.
- RadixAttention shines when **many concurrent requests** share a prefix. Sequentially, llama.cpp's
  prompt cache already covers the case of an agent sending the same system prompt 20 times.
- Few reliable reports on consumer RTX 50 cards. LMCache does not validate it for the hybrid Qwen
  models.
- **Only exception**: an orchestrator written with SGLang's frontend language.

### 4.4 Native Build or Official Image

Facts checked on 2026-10-08 in the llama.cpp repository:

| | Native build | Official image |
|---|---|---|
| Freshness | Any commit, including an unmerged pull request; ai-ctl takes the releases `vX.Y.Z`, one a week | Rebuilt **once a day** (`cron: '12 4 * * *'`, "rather than on every push because it is expensive"); a failed run leaves it one or two days behind. Nightly tags (`b####`) come out about ten times a day. |
| Blackwell kernels | `CMAKE_CUDA_ARCHITECTURES=120a-real` | `server-cuda`: CUDA 12.8.1, default architecture list including `120a-real`. `server-cuda13`: CUDA 13.4.1. |
| Host needs | NVIDIA driver, CUDA toolkit, a host compiler `nvcc` accepts, CMake, git | NVIDIA driver, podman, NVIDIA Container Toolkit, a CDI specification |
| Rollback | Versioned builds kept side by side | Image tag (`server-cuda-b####`), pinned by digest |
| Failure modes | Toolkit bugs (CUDA 13.2), compiler too new for `nvcc` | A CDI specification left on an older driver, SELinux labels, mounted paths |

The `a` in `120a` matters: it enables the instructions specific to sm_120, such as the FP4 tensor
cores. Compiling for plain `120`, as llm-ctl v1 did, leaves them out.

Neither side is faster by construction: both run native Blackwell kernels, and the remaining
difference — a generic CPU backend in the image, a CPU-tuned one in a native build — does not count
when the whole model sits in VRAM. ai-ctl builds natively by default for the exact commit and the
control over flags, and keeps the images as a second runtime so the bench can settle it.

The gateway runs an image with the same llama-server arguments as a native build, after
`podman run --rm --replace --name ai-ctl-<model> --pull=never --no-healthcheck --network host
--security-opt label=disable --device nvidia.com/gpu=all --volume <models_dir>:<models_dir>:ro
<image>`, and stops it with `podman stop ai-ctl-<model>`. The shipped inventory names each image
by tag and digest, `<image>:<tag>@sha256:<digest>`: podman runs the content of the digest, which
no registry can move as it moves a tag, and `ai-ctl up` warns of an image named by its tag only. Checked on 2026-10-10 with podman 5.8.7
and SELinux enforcing:

- `--security-opt label=disable`: a confined container could neither read the models (`/ai` is
  `unlabeled_t`) nor initialise NVML through the CDI device ("Insufficient Permissions"). Without
  SELinux separation it does both, and no label on the host changes; the container stays rootless
  and the mount read-only.
- `--network host`: the server binds `127.0.0.1:${PORT}` as a native build does, with no port
  forwarder between the gateway and the server the bench measures.
- `--no-healthcheck`: the image's `HEALTHCHECK` probes `localhost:8080`, which on the host's
  network is the gateway. llama-swap runs its own check.
- `--pull=never`: a first pull, several GB, would outlast llama-swap's 120 s health check, so
  `ai-ctl up` pulls a missing image before starting the gateway.
- `--replace`: a container left behind by a crash does not block the next start. llama-server
  stops on SIGTERM (`tools/server/server.cpp`), which `podman stop` sends first.

### 4.5 Basalt

[Basalt](https://github.com/jesdga95/basalt) is an inference engine for NVIDIA's Blackwell cards: a
CUDA engine under a server written in Python, `basalt serve`, which reads one file per model, its
`.basalt` pack, the weights in NVFP4 with their drafters and vision tower inside. Its server speaks
the APIs of OpenAI and Anthropic, `/v1/chat/completions`, `/v1/responses` and `/v1/messages` among
them (`docs/api.md` at v0.8.0). At 8K it decodes the 27B at 154 tokens a second, where llama.cpp
gives 79, and Qwen4-35B-A3B at 320 ([bench-results.md](bench-results.md)).

- **Its build.** `ai-ctl build basalt` builds it at its releases `vX.Y.Z`, for its architectures
  `qwen35`, the 27B's, and `qwen4exp`, Qwen4-35B-A3B's, with inside the build the Python its server
  runs on and the packages its `uv.lock` pins by hash ([commands.md](commands.md#build),
  [security.md §7](security.md#build-sources)). The gateway runs that build alone: the inventory
  takes an image for `llama-server` only.
- **One process per model**, as for llama.cpp: llama-swap starts `basalt serve` with the model's
  pack and context (§6.4), and its `ttl` stops it. Basalt's own loading and unloading of models is
  refused in the inventory, so that llama-swap alone swaps
  ([security.md §2](security.md#2-what-listens)).
- **Its memory.** The KV cache in 4 bits, `--kv nvfp4`: 18 KiB per position for the 27B, against
  33 in `int8` (Basalt's guide of the 27B at v0.8.0). Its slots share one pool of KV pages, which
  always holds one conversation of the whole context. The vision tower, with `--vision dynamic`,
  borrows VRAM for the image it reads and holds none between images. Qwen4-35B-A3B's experts are
  read from the pack's file rather than copied into RAM, `--mmap-experts`: 10 GiB of RAM given
  back for a third of the prefill at 8K, and its n-gram table, most of the file, is read from the
  SSD (probes of 2026-12-17, roadmap `basalt-adoption`).
- **While it loads and when it fails.** `/health` answers 503 until the model is loaded, then 200
  with `"loaded": true`. A load Basalt refuses, such as a context whose KV the free VRAM cannot
  hold, has `/health` answer 200 with `"loaded": false` and each request 503 with the reason. A
  refused first load then ends the server 2 to 3 s later; a load refused after the start, such as the
  engine's restart after it stopped, leaves it up, which `ai-ctl status` reports
  ([commands.md](commands.md#status)). Its engine killed during a request: a 503 that says so, the
  VRAM given back, and the next request starts it again in 3.8 s, the Python server having lived
  on (probes of 2026-12-17 and 2026-12-19, roadmap `basalt-adoption`).
- **Its connections.** Its server answers in HTTP/1.0 and closes each connection after its answer,
  so llama-swap never writes to a connection the server closed, and its entry needs no
  `disableKeepAlives` (§6.4).

---

## 5. Models

| | Qwen3.8-27B, Basalt | Qwen4-35B-A3B, Basalt | Qwen3.8-27B, llama.cpp |
|---|---|---|---|
| Id | `qwen3.8-27b-basalt` | `qwen4-35b-a3b-basalt` | `qwen3.8-27b-llama` |
| Role | The clients' default, loaded when the gateway starts | The fastest, and the longest context; no fallback | The 27B should Basalt fail |
| Architecture | Dense 27B, hybrid attention | Mixture of experts, 35B, 3B active: 256 routed experts per layer, 8 per token, and a shared one; hybrid attention | Dense 27B, hybrid attention |
| Files | QUASAR NVFP4 pack (21.1 GB), its MTP and DFlash 2 drafters inside | NVFP4 pack (34.4 GB), its MTP and DFlash 2 drafters inside | UD-Q4_K_M as re-uploaded on 2026-11-11, UD3.1 (16.6 GB), + MTP Q4_0 (1.37 GB) |
| Vision | Yes, its tower inside the pack, on the GPU | Yes, its tower inside the pack, on the GPU | Yes, `mmproj-F16` (~0.9 GB, kept on the CPU) |
| Native context | 262K | 1M | 262K |

The architectures and the packs' contents are Basalt's guides of the two models at v0.8.0.

**Vision.** On Basalt the tower reads an image on the GPU in VRAM it borrows for it (§4.5): on
2026-12-19, through the gateway, the 27B read a picture in 1.2 s on Basalt and in 23.2 s on
llama.cpp, Qwen4-35B-A3B in 0.6 s. On llama.cpp the projector stays on the CPU
(`no-mmproj-offload`), which saves its 0.9 GB of VRAM but makes an image slow to read. llama-server caps a Qwen-VL image at 4096 tokens
by default (`tools/mtmd/clip.cpp:1756` at `b11700`), a 2048×2048 image or a phone's photo; the
27B read one in 231 s, and a 1024×1024 image, 1024 tokens, in 24 to 30 s (2026-10-30, through
OpenWebUI). OpenWebUI compresses the images it sends to 1024 a side
([openwebui.md §7](openwebui.md#7-images)). On the GPU, the 27B's projector would add its 0.9 GB
and its working set to a budget of 21422 MiB.

Every GGUF file name above exists in the Unsloth repositories (checked 2026-10-08). Unsloth
re-uploaded the Qwen3.8-27B GGUFs on 2026-08-19/20 with its Dynamic V3.0 quantization (about 10 %
better accuracy at the same size), then on 2026-11-11, UD3.1, the file the inventory reads from
`ud3.1/`: §6.2's measure is of the upload of 2026-08-19.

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
  2026-12-05); six image and video files are so converted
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
     difference must be explained by a fix Unsloth documents. The other engines need no such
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
  UD3.1 file. The projector and the MTP head, downloaded at an earlier commit into the folder above
  it, and each Basalt pack take the same lines with their repository, commit, files and folder, a
  pack's template read by the lines above. The downloads themselves are in
  [toolchain.md §5](toolchain.md#5-machine-setup). The hashes are read at the pinned commit, and the template with llama.cpp's own
  reader from the clone `ai-ctl build` keeps (`uvx` fetches its numpy):

  ```bash
  REPO=unsloth/Qwen3.8-27B-GGUF BASE=Qwen/Qwen3.8-27B DIR="$MODELS_DIR/llm/qwen3.8-27b/ud3.1"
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
  carries none: Basalt v0.8.0 renders its prompts with `serve/models/qwen4_encoding.py`, Qwen's own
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
Qwen4-35B-A3B (Basalt's guide at v0.8.0). Clients override per request.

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
decides which models may run together, by their VRAM budgets; with the shipped inventory, each chat
model and most image and video models run alone, and the speech models
share the GPU with one another (§6.4). Neither llama-server's router mode nor Basalt's own loading
of models is used: llama-swap is the only layer that swaps ([gpu/llama-swap.md](gpu/llama-swap.md)).

### 6.2 VRAM Budgets

Each chat model's `vram_mib`, its peak with its context filled, and what it leaves of the pool the
gateway shares, 23019 MiB here (§6.4):

| Model | Context | `vram_mib` | Measured |
|---|---|---|---|
| `qwen3.8-27b-basalt` | 163,840 | 22539 | On 2026-12-17, Basalt v0.8.0, a prompt of 154K: 480 MiB left, too few for any other model |
| `qwen4-35b-a3b-basalt` | 524,288 | 23427 | On 2026-12-17, Basalt v0.8.0, a prompt of 358K: past the pool, which it takes whole |
| `qwen3.8-27b-llama` | 98,304 | 21422 | On 2026-11-14, below: 1597 MiB left, too few for any other model |

Both Basalt models were read with their KV in `nvfp4` and their vision on, one request at a time,
the desktop on the other GPU (probes of 2026-12-17, roadmap `basalt-adoption`). Basalt sizes its
pool of KV pages at its start from the VRAM free, and refuses the load when that pool cannot hold
one conversation of the whole context (§4.5).

The 27B on llama.cpp, estimated from its parts:

| Item | GiB |
|---|---|
| UD-Q4_K_M weights | 15.4 |
| MTP head + draft context | ~2.0 |
| KV q8_0, 96K tokens | 3.2 |
| DeltaNet state (1 slot) | ~0.15 |
| Compute buffers (ubatch 1024) | ~1.5 |
| **Total** | **~22.2** |

Measured on 2026-11-14 by `ai-ctl bench run`, llama.cpp v1.0.0 built with CUDA 13.5, on the upload
of 2026-08-19, the context filled to its limit: 21422 MiB at its peak, 1.3 GiB under the estimate,
and the inventory's `vram_mib` since. It leaves 2.6 GiB of the GPU's 24043 usable MiB, provided the
display runs on the iGPU.

### 6.3 Model Settings

[`deploy/inventory.toml`](../deploy/inventory.toml) holds the settings with their reasons in
comments: a `[defaults.llama-server]` table that every llama-server model gets whatever its backend
(flash attention, batch sizes, `fit-target`, one slot, a 16 GiB prompt cache in RAM, the projector
on the CPU, sampling); a `[defaults.basalt]` table that every Basalt model gets (the KV in
`nvfp4`, one request at a time, `--vision dynamic`, `fit-max-tokens`); the backends — llama.cpp's
native build and its two official images, Basalt's native build — and one `[[models]]` entry per
model ID with its files, flags, context size, VRAM budget and idle `ttl`.

### 6.4 Server and Gateway Arguments

For each model, ai-ctl generates a llama-swap entry whose command runs the current build — or the
backend's image, under `podman run` (§4.4) — with the model's files, context size and flags plus:

```
llama-server --host 127.0.0.1 --port ${PORT} --alias <model id> --metrics <model flags>
basalt serve --python python/bin/python3 --host 127.0.0.1 --port ${PORT} --alias <model id>
  --api-key-file <key file> --model <pack> --max-context <ctx_size> --health-loading 503
  --image-remote-only <model flags>
```

Basalt runs on the build's own Python, which `basalt serve` reads from the build's directory; its
`/health` answers 503 until the model is loaded, where it answers 200 by default, and
`--image-remote-only` refuses a request that names a file of the machine as an image
([security.md §2](security.md#2-what-listens)).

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
key file by their own `--api-key-file`: every backend holds the gateway's API key (§7). Basalt's
entry sets `env: ["PYTHONNOUSERSITE=1", "PYTHONPATH=", "PYTHONHOME="]`, as its build's smoke test
runs it: its Python imports none of the packages the user installed for a Python of their own,
which would come before those the build pins, and the two empty variables, which Python ignores,
take out those llama-swap would pass on from its own environment. An
idle `ttl` of 1800 s stops the backend after 30 minutes without requests, which frees the VRAM
entirely, CUDA context included. `--alias` makes llama-server name the model as clients do.

Every llama-server entry sets **`disableKeepAlives: true`**: llama-server advertises keep-alive on a
streamed response, then closes the connection, and llama-swap writes the next request to that
closed connection when it arrives within a few tens of milliseconds: 502 `proxy error: EOF`, 3 in
156 streamed requests in llama-swap #1205. An agent sends its requests back to back. The cost is
one loopback connection per request. The cause, llama.cpp #29680, is open on 2026-11-09, its fix #30492
not merged at b12227: once a build in use includes it, the setting goes. Basalt's entries set
none: its server closes each connection itself, in HTTP/1.0 (§4.5).

llama-swap reads every `${…}` in its file as a macro, with no escape, and splits `cmd` like a POSIX
shell line after dropping the lines that start with `#`: ai-ctl quotes each word for it and refuses
a path or flag value containing `${`.

The configuration uses llama-swap's **`capacity`** router (`routing.router.use: capacity`, since
v267), with one pool, `vram`: the GPU's usable memory — NVML's total less the memory the driver
reserves, 24043 MiB here with driver 620.70.06 — minus the inventory's `vram_margin_mib`, 1024 by
default, the same as `fit-target`: a model started beside another finds the memory its `--fit`
keeps free, and moves no layer to the CPU. Each model takes its `vram_mib` from the pool
(`capacities.vram`), and llama-swap runs together any models whose budgets fit in it. A model whose
budget exceeds the pool takes all of it, and runs alone. Evicting a model costs its `vram_mib`
(`evict_cost`): llama-swap makes room by evicting, among the idle models when they free enough
and among all the running ones otherwise, those whose budgets add up to the least, which are the
quickest to load again. The 27B on llama.cpp and whisper large-v3-turbo need 23635 MiB, past the
pool's 23019, so they never run together; each chat model runs alone (§6.2). A model with no `capacities` would take nothing and start beside any
other, so ai-ctl writes one for every model; a margin that leaves the pool nothing is refused by
`doctor`'s configuration check, `gateway config` and `up`.

Decided: the capacity router, in place of the `matrix` sets ai-ctl computed from the same
budgets, one per largest combination of models that fit together, and of their bound of 20000
sets (the user, 2026-11-07, in phase 0 of `capabilities-status-and-updates`). The router does
natively what the sets computed, with no list to grow: on the shipped inventory's 13 models made
fake, behind v270, both kept the same models running after each of 19 requests across every
model (probe of 2026-11-07). Set aside: the sets, which reimplemented what llama-swap now does
and grew combinatorially with the models that fit beside another, so that v263 read 53000 of them
in 19.5 s and 84000 in 53.5 s, past the 30 s `up` waits for it (probed in the fixes of
`audio-image-backends`' review); and with them the bound of 20000 sets decided on 2026-11-05,
which refused the shipped inventory with about 26 more speech models of its sizes.

### 6.5 Settings Not to Miss

On llama-server:

- **`parallel = 1`**: requests arriving during a generation wait their turn. To chat in OpenWebUI
  while an agent runs, set `parallel = 2` **and** `kv-unified = true`. Without `kv-unified`, a fixed
  `parallel` splits the context into equal parts. MTP is less effective when two slots generate at
  once.
- **`reasoning-effort = medium`**: Qwen3.8's default `xhigh` is too long on a laptop. If the option
  has no effect, use `chat-template-kwargs = {"reasoning_effort":"medium"}`.
- **`--fit`** is on by default, with a 1024 MiB margin (`--fit-target`). When VRAM runs short it
  moves layers to the CPU instead of failing. **Check the logs** on the first start.
- **KV in q8_0**: if outputs turn incoherent or generation becomes very slow, go back to f16 and
  lower `ctx-size` to 49152.
- **MTP**: check in the logs that `draft-mtp` is loaded. The acceptance rate comes from `/metrics`
  (`llamacpp:spec_decode_num_accepted_tokens_total` against
  `llamacpp:spec_decode_num_draft_tokens_total`). Try `spec-draft-n-max` from 1 to 4 (the server's
  default is 3); beyond 2, acceptance drops sharply according to Unsloth.
- **`cache-ram = 16384`** (the default is 8192): essential when sequential. When a client goes
  back from agent B to agent A, A's context is still in RAM and its prefill is not redone.
- **Hybrid models and the cache**: llama.cpp resumes the state from checkpoints
  (`--ctx-checkpoints`, 32 per slot by default). When a client edits the beginning of the history
  (OpenCode compaction, an edit in OpenWebUI), it restarts from the nearest checkpoint.
- **One model ID at a time** for every client. Asking for the other model triggers a reload of a
  few tens of seconds.
- **Idle unload**: the gateway's `ttl` stops an idle backend after 30 minutes; the next request
  starts it again. llama-server's own `--sleep-idle-seconds` is not used: it keeps the process and
  would reload the model on the next request, whatever else holds the VRAM by then. Basalt's own,
  `idle-unload` and `idle-sleep`, are refused in the inventory for the same reason.

On Basalt, by `[defaults.basalt]` unless a model says otherwise:

- **`max-running = 1`**: one request at a time, which gets the whole context.
- **`kv = "nvfp4"`**: about half of `int8`'s memory, which lets the contexts of §6.2 fit the card
  (the user's decision, 2026-12-17). Its answers on real work are still to be looked at: should
  they turn incoherent at long contexts, go back to `int8` with a smaller `ctx_size`, 98,304 for
  the 27B, which peaked at 22583 MiB (probes of 2026-12-17, roadmap `basalt-adoption`).
- **`vision = "dynamic"`**: Basalt's vision is `off` by default, which reads no image (Basalt's
  configuration reference at v0.8.0); the model's declared capabilities follow the setting ([gpu/llama-swap.md](gpu/llama-swap.md#what-each-model-can-do)).
- **`fit-max-tokens = true`**: a request whose `max_tokens` runs past the context gets an answer
  cut to the room left, not a 400; clients send a large `max_tokens` by habit.
- **`reasoning-effort = "medium"`** on the 27B, as on llama.cpp. Qwen4-35B-A3B's levels are
  `xhigh`, `high`, `low` and `off`, `high` by default (Basalt's guide at v0.8.0).

---

## 7. Client Configuration

How llama-swap and llama-server handle an API key was checked on 2026-10-16, with llama-swap
v263 and llama-server `b11538` in front of a fake upstream that logged each request's headers:

- llama-swap with `apiKeys` takes a key as `Authorization: Bearer <key>` or as
  `x-api-key: <key>`. It answers 401 without one on every route but `/health`,
  `/upstream/<model>/…` included.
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

**Never type the key into the login prompt a browser shows for llama-swap's web UI**, in a browser
used for browsing. llama-swap also takes the key as HTTP Basic credentials, and asks for them with
`WWW-Authenticate: Basic` on every 401. A browser that keeps them can attach them to a request a
page sends to the gateway, such as a form posted to `/api/models/unload`. Since v277, llama-swap
refuses such a request when the browser marks it as another site's; a browser without Fetch
Metadata marks none, and its `GET` still runs
([security.md §3](security.md#what-it-does-not-guard)). ai-ctl and the clients below never need
that prompt.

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

- The model is the client's setting, one of the shipped inventory's chat models,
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
  content at the end. On llama-server, each response's `timings.cache_n` tells how many tokens
  were reused.

### 7.2 OpenCode

[`deploy/opencode.json`](../deploy/opencode.json) goes to `~/.config/opencode/opencode.json`:

- the `@ai-sdk/openai-compatible` provider pointing at `http://127.0.0.1:8080/v1`, the gateway,
  with `"apiKey": "{file:~/.local/state/ai-ctl/api-key}"`: OpenCode reads ai-ctl's key from its
  file, `~` expanded and the final newline dropped (checked with OpenCode 1.19.0 on 2026-10-16);
- the inventory's model IDs: llama-swap routes a request on its `model` field, and llama-server
  answers to the same name (`--alias`);
- each model's limits, its context and 24,576 tokens of output within its `ctx_size`: 139,264 for
  `qwen3.8-27b-basalt`, 499,712 for `qwen4-35b-a3b-basalt`, 73,728 for `qwen3.8-27b-llama`; the
  default model and `small_model` `qwen3.8-27b-basalt`, which the gateway loads at its start;
- `"reasoning": true` and `"interleaved": {"field": "reasoning_content"}` to send the reasoning back
  in the history;
- **`small_model` pointing at the local model.** Otherwise OpenCode uses a remote model by default
  (gpt-5-nano through Zen) to title sessions, and data leaves the machine;
- `"share": "disabled"`.

OpenCode's install script (`https://opencode.ai/install`) downloads the latest release from
the project's GitHub releases without checking it. Download the release's
`opencode-linux-x64.tar.gz` instead, check its SHA-256 against the digest GitHub publishes for the
asset, then install the binary with the script's `--binary <path> --no-modify-path` into
`~/.opencode/bin`.

Checked with OpenCode 1.19.0 on 2026-10-12, through the gateway on the 27B: `grep`, `read`,
`edit` with multi-line code, and `bash` calls, a continued session, and the session title from
`small_model`, with no template error. The turn after a tool call reuses the whole context, the
reasoning sent back included.

### 7.3 OpenWebUI

OpenWebUI, in a podman container, reaches the gateway at `http://10.0.2.2:8080/v1`.
[openwebui.md](openwebui.md) says how to run it and set its chat, speech and images: the
connection, the empty task model and autocomplete turned off among them.

---

## 8. Upstream and ai-ctl's Place

### 8.1 What llama-server Now Does

| llm-ctl v1 feature | Native equivalent (October 2026) |
|---|---|
| `model list/info/switch` | INI presets, `GET /models`, `POST /models/load` and `/unload`, automatic switch with `--models-max 1` |
| Readiness | `/health` (503 while loading), model states in `GET /models` |
| `--lora` | `--lora`, `--lora-scaled`, `lora` per request on `/completion` |
| `--draft` | `--spec-type` (`draft-mtp`, `draft-simple`, `draft-eagle3`, `ngram-*`…), `--spec-draft-model` |
| `--warm` (prefix warming) | Automatic prompt cache in RAM; `--slot-save-path` with `POST /slots/{id}?action=save\|restore` |
| Fitting into VRAM | `--fit` (on by default), `--fit-target` |
| Freeing VRAM when idle | `--sleep-idle-seconds` |
| OpenAI gateway | Chat completions, completions, Responses API, Anthropic Messages, routing by `model`. No Ollama API. |
| Model registry and downloads | `-hf`, local cache, downloads through the router |

### 8.2 Neighbouring Tools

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

### 8.3 What ai-ctl Keeps

| Piece | Why upstream does not cover it |
|---|---|
| `doctor` | Driver, toolkit and compiler versions, CDI, power profile, display on the iGPU, model files: outside llama.cpp's scope |
| Native builds | Exact commit, `120a` kernels, versioned builds with rollback, the CUDA 13.2 guard |
| Gateway | llama-swap's configuration generated from the inventory, each model's VRAM budget in the `capacity` router's pool; the gateway run between `up` and `down`, `down` returning once the VRAM is free |
| Bench | Multi-turn agent sessions measured through `timings.cache_n`, MTP acceptance from `/metrics`, and the runtime of each run — which neither llama-benchy nor GuideLLM records |

### 8.4 Corrections to the March 2026 Analysis

| March 2026 claim | October 2026 |
|---|---|
| llama.cpp: "basic per-session" KV, no sharing between requests | Wrong: prompt cache in RAM, slots, unified KV pool |
| llama-server: sequential processing, flat throughput whatever the concurrency | Wrong: continuous batching on by default |
| vLLM excluded because SGLang is faster on one GPU | On consumer Blackwell with hybrid Qwen models, vLLM is the most credible second engine (NVFP4 W4A4, MTP, Unsloth recipes); SGLang the least |
| RadixAttention computes a system prompt sent 20 times only once | vLLM (prefix caching) and llama.cpp (prompt cache) do it too; sequentially, the advantage disappears |
| Prebuilt llama.cpp binaries target sm_89, so compile for `120` | The official images ship `120a-real` kernels; a native build must target `120a` to match them |

---

## 9. Checklist

The items on the logs, `/metrics` and `timings.cache_n` are llama-server's.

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
roadmap `basalt-adoption` built it; it shapes §1 and §4 to §7.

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

### 2026-11-14 — llama.cpp built from its releases `vX.Y.Z`

Decided with the user at the opening of the roadmap `release-0-3-1`, built in its phase 0: ai-ctl
builds llama.cpp at its releases `vX.Y.Z`, which `latest`, `build outdated` and `build update`
take, and never at its nightly tags `b<N>`. A release is built with `LLAMA_BUILD_IS_DEV=OFF`, as
llama.cpp asks of a build from a release tag, so that `--version` prints `1.0.0` and not
`1.0.0-dev`; llama.cpp's own binaries and images of a release are those of the nightly on its
commit, which print `1.0.0-dev`. An installed `b<N>` build is not migrated: it reads as built from
a commit, `build update` builds the newest release beside it, and `build use` goes back to it. It
shapes §1, §4.4 and [toolchain.md §5](toolchain.md#5-machine-setup), and the recipe in
[commands.md](commands.md#build).

- Set aside: the nightly tags `b<N>`, several a day, pre-releases built as development builds: a
  production with several users runs the releases a project publishes, not its nightlies.
- Set aside: code that recognises an installed `b<N>` build by its commit and renames it after
  its release; building the release beside it costs a rebuild of the same commit, 16 s with
  ccache on 2026-11-14.
- Set aside: `LLAMA_BUILD_IS_DEV=OFF` among the options an installed build is compared with,
  which would have had `doctor` fail, and `up` refuse, every installed nightly; the option only
  changes the version the server prints.
- Facts: llama.cpp has published a release `vX.Y.Z` each week since v0.8.0, of 2026-10-28,
  marked Latest on GitHub; its `b<N>` are pre-releases, 99 of the 100 releases on its GitHub
  page on 2026-11-14. `v1.0.0`, `b12359` and `v1.0.0-b12359-b1b770d` name one commit,
  `b1b770d` (`git ls-remote`, 2026-11-14). `LLAMA_BUILD_IS_DEV`, on by default, sets the version
  alone, its comment asking it off "when making a release from a release tag" (`CMakeLists.txt`
  at `v1.0.0`), and `docs/release.md` asking it of "distributors building from a release tag".
  The release `v1.0.0` links to the binaries of the nightly `b12359`, on its commit, and its
  images are that nightly's, tagged again; `release.yml` and the Dockerfiles leave the option on
  (`make-release.yml` and `release.yml` at `v1.0.0`, read in the review of 0.3.1, 2026-11-25).
  llama.cpp's own CUDA 13 binaries have been built with CUDA 13.5 since 2026-11-06 (the backend
  updates tour, 2026-11-13 and 2026-11-14).
- Revisit: when llama.cpp stops publishing `vX.Y.Z` each week, or a fix ai-ctl needs waits in a
  nightly for longer than a release.

---

## Sources

- [OCTO Talks! — Llama.cpp, SGLang, vLLM: quel framework pour votre assistant de code ?](https://blog.octo.com/llama.cpp-sglang-vllm--quel-framework-d%27inference-llm-choisir-pour-votre-assistant-de-code)
- [llama.cpp — llama-server README (options, router mode, API)](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- [llama.cpp — CUDA Dockerfile](https://github.com/ggml-org/llama.cpp/blob/master/.devops/cuda.Dockerfile), [image workflow](https://github.com/ggml-org/llama.cpp/blob/master/.github/workflows/docker.yml), [CUDA architectures](https://github.com/ggml-org/llama.cpp/blob/master/ggml/src/ggml-cuda/CMakeLists.txt)
- [llama.cpp — Docker images](https://github.com/ggml-org/llama.cpp/blob/master/docs/docker.md)
- [llama.cpp PR #23269 — MTP and parallel decoding](https://github.com/ggml-org/llama.cpp/pull/23269)
- [llama.cpp issue #21255 — CUDA 13.2 and IQ3_S](https://github.com/ggml-org/llama.cpp/issues/21255)
- [llama.cpp discussion #27164 — Qwen3.8 corrupted output on older CUDA builds](https://github.com/ggml-org/llama.cpp/discussions/27164)
- [llama.cpp issue #22364 — presets and `load-on-startup`](https://github.com/ggml-org/llama.cpp/issues/22364)
- [Llama-server router mode (glukhov.org)](https://glukhov.org/llm-hosting/llama-cpp/llama-server-router-mode/)
- [Unsloth — Qwen3.8-27B GGUF](https://huggingface.co/unsloth/Qwen3.8-27B-GGUF)
- [Unsloth — Qwen3.6 guide (MTP, NVFP4, sampling)](https://unsloth.ai/docs/models/qwen3.6)
- [Unsloth — Qwen3.8 guide](https://unsloth.ai/docs/models/qwen3.8)
- [Unsloth — MTP guide](https://unsloth.ai/docs/models/mtp)
- [Qwen — Qwen3.8-27B chat template](https://huggingface.co/Qwen/Qwen3.8-27B/blob/main/chat_template.jinja)
- [llama.cpp — `gguf-dump`](https://github.com/ggml-org/llama.cpp/blob/master/gguf-py/gguf/scripts/gguf_dump.py)
- [Pillar Security — LLM backdoors at the inference level: poisoned templates](https://www.pillar.security/blog/llm-backdoors-at-the-inference-level-the-threat-of-poisoned-templates), [chat template backdoors across 18 models and 4 engines](https://www.pillar.security/blog/from-discovery-to-large-scale-validation-chat-template-backdoors-across-18-models-and-4-engines), [arXiv 2602.04653](https://arxiv.org/pdf/2602.04653v3)
- [Atomic Chat — Qwen 3.8 27B locally (architecture, benchmarks)](https://atomic.chat/blog/guides/how-to-run-qwen-3-8-locally)
- [OrcaRouter — Qwen3.8-27B with vLLM](https://www.orcarouter.ai/de/blog/qwen-3-8-27b-vllm)
- [NVIDIA — Qwen3.6-27B-NVFP4](https://huggingface.co/nvidia/Qwen3.6-27B-NVFP4)
- [vLLM issue #40696 — prefix caching of hybrid models](https://github.com/vllm-project/vllm/issues/40696)
- [vLLM PR #46384 — prefix matching for hybrid models](https://github.com/vllm-project/vllm/pull/46384)
- [LMCache — Qwen3.5 / 3.6 / 3.8 recipe](https://docs.lmcache.ai/recipes/qwen3_5.html)
- [packet.ai — vLLM prefix caching on by default](https://packet.ai/blog/vllm-prefix-caching)
- [llama-swap](https://github.com/mostlygeek/llama-swap), [the `capacity` router (#1242)](https://github.com/mostlygeek/llama-swap/pull/1242), [quickstart](https://www.glukhov.org/llm-hosting/llama-swap/), [configuration reference](https://github.com/mostlygeek/llama-swap/blob/v270/docs/config.example.yaml)
- [llama-swap issue #1205 — 502 `proxy error: EOF` after a streamed response](https://github.com/mostlygeek/llama-swap/issues/1205), [PR #1211 — `disableKeepAlives`](https://github.com/mostlygeek/llama-swap/pull/1211)
- [llama.cpp issue #29680 — keep-alive advertised, connection closed after a stream](https://github.com/ggml-org/llama.cpp/issues/29680)
- [llama-benchy (NVIDIA forums)](https://forums.developer.nvidia.com/t/new-tool-llama-benchy-llama-bench-style-benchmarking-for-any-llm-backend-vllm-sglang-llama-cpp-etc/356698)
- [GuideLLM](https://github.com/vllm-project/guidellm)
- [OpenCode — provider configuration](https://opencode.ai/docs/providers/)

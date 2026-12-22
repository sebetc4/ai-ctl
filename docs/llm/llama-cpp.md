# LLM: llama.cpp

llama.cpp's `llama-server` serves GGUF models. ai-ctl builds it, `ai-ctl build llama.cpp`, or runs
its official images, and the gateway serves the inventory's `llama-server` models with it: today
`qwen3.8-27b-llama`, the 27B should Basalt fail ([stack.md](../stack.md#decisions), 2026-12-15).
This document says why llama.cpp, weighed against vLLM and SGLang in October 2026 before Basalt
was measured; how it runs, from a native build or an official image; the 27B's VRAM budget; its
arguments and settings behind the gateway; and what llama-server does natively. The models, the
gateway's common settings and the clients are in [stack.md](../stack.md), Basalt in
[basalt.md](basalt.md), the GPU's sharing in [gpu/llama-swap.md](../gpu/llama-swap.md).

---

## 1. llama.cpp, the GGUF Engine

| Argument | Detail |
|---|---|
| VRAM | GGUF quantizes everything, including the large embedding table (248K-token vocabulary). Qwen3.8-27B fits in 16.5 GB in UD-Q4_K_M. vLLM's recipe for the same model in NVFP4 announces 24.6 GiB (weights + FP8 KV) on one GPU: above 24 GB. |
| Preallocation | vLLM and SGLang reserve VRAM up front. The April 2026 bench on Qwen3.5-9B showed it: 7.1 GB for llama-server in Q5_K_M against 23.6 GB for SGLang in AWQ. |
| RAM put to use | Prompt cache in RAM (`--cache-ram`), MoE expert offload (`--n-cpu-moe`): the 64 GB serve a purpose. |
| Router mode | Several models behind one endpoint, one in VRAM, switched by the request's `model` field. |
| MTP | With one request, about 1.4× announced on dense models with 2 draft tokens. |
| Startup | Loading in ~10–20 s *(estimated)*, against minutes for vLLM and SGLang (compilation, preallocation). |

## 2. vLLM: a Second Engine, Tested on a Criterion

**What would make it interesting:**

- **NVFP4 W4A4** on Blackwell really uses the FP4 tensor cores. It speeds up **prefill** above all,
  the weak point of a laptop GPU facing 40K-token agent prompts.
- NVIDIA publishes `Qwen3.6-27B-NVFP4` (June 2026) and Unsloth an NVFP4 Qwen3.6-27B with MTP.

**What holds it back here:**

- vLLM's recipe of Qwen3.8-27B in NVFP4 does not fit in 24 GB (§1): it would mean going back to
  Qwen3.6-27B, clearly weaker at agentic work ([stack.md §5](../stack.md#5-models)). Basalt's own
  NVFP4 pack of the 27B fits ([basalt.md](basalt.md)).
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
vLLM" with "Qwen3.8-27B + llama.cpp" using the protocol of [bench.md](../bench.md).

## 3. SGLang: Abandoned for This Machine

- Same constraints as vLLM (everything in VRAM, Hugging Face formats), with no advantage of its own
  here.
- RadixAttention shines when **many concurrent requests** share a prefix. Sequentially, llama.cpp's
  prompt cache already covers the case of an agent sending the same system prompt 20 times.
- Few reliable reports on consumer RTX 50 cards. LMCache does not validate it for the hybrid Qwen
  models.
- **Only exception**: an orchestrator written with SGLang's frontend language.

## 4. Native Build or Official Image

Facts checked on 2026-10-08 in the llama.cpp repository:

| | Native build | Official image |
|---|---|---|
| Freshness | Any commit, including an unmerged pull request; ai-ctl takes the releases `vX.Y.Z`, one a week | Rebuilt **once a day** (`cron: '12 4 * * *'`, "rather than on every push because it is expensive"); a failed run leaves it one or two days behind. Nightly tags (`b####`) come out about ten times a day. |
| Blackwell kernels | `CMAKE_CUDA_ARCHITECTURES=120a-real` on an RTX 50, each other card taking [its own architecture](../builds.md#build) | `server-cuda`: CUDA 12.8.1, default architecture list including `120a-real`. `server-cuda13`: CUDA 13.4.1. |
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
`<ai-ctl> guard --model <model> [--ram-mib <n> --reserve-mib <n>] --container -- podman run --rm
--replace --name ai-ctl-<model> --pull=never --no-healthcheck --network host --security-opt
label=disable --device nvidia.com/gpu=all --oom-score-adj 1000 --env LLAMA_API_KEY --volume
<models_dir>:<models_dir>:ro <image>`, and stops it with `podman stop ai-ctl-<model>`. The shipped inventory names each image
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
- `ai-ctl guard ... --container --`: the guard checks the machine's RAM when the model declares
  its `ram_mib` and the inventory its `ram_reserve_mib`, then gives its place to podman; the server
  is neither put in a scope nor limited, podman running it in a group of its own
  ([gpu/ram.md](../gpu/ram.md)).
- `--oom-score-adj 1000`: the server is the first program stopped when the RAM runs out, as the
  guard marks a native one.
- `--env LLAMA_API_KEY`: the key's variable, which llama-swap sets for the model's command, passes
  into the container.

## 5. The 27B's VRAM Budget

Estimated from its parts:

| Item | GiB |
|---|---|
| UD-Q4_K_M weights | 15.4 |
| MTP head + draft context | ~2.0 |
| KV q8_0, 96K tokens | 3.2 |
| DeltaNet state (1 slot) | ~0.15 |
| Compute buffers (ubatch 1024) | ~1.5 |
| **Total** | **~22.2** |

Measured on 2026-12-20 by `ai-ctl bench run`, llama.cpp v1.2.0's native build, on the upload of
2026-11-11, the context filled to its limit: 20876 MiB at its peak, 1.8 GiB under the estimate,
and the inventory's `vram_mib` since; a 2048×2048 image read at the end of a conversation of 91K
tokens raised nothing, the projector being on the CPU. It leaves 3.1 GiB of the GPU's 24043 usable
MiB, provided the display runs on the iGPU.

## 6. Arguments Behind the Gateway

ai-ctl writes each `llama-server` model's command as below, `<model flags>` holding its files,
its context size and its flags:

```
llama-server --host 127.0.0.1 --port ${PORT} --alias <model id> --metrics <model flags>
```

`--alias` makes llama-server name the model as clients do. The key reaches it as `LLAMA_API_KEY`
in its environment, which a `podman run` passes into its container with `--env LLAMA_API_KEY`
([stack.md §6.4](../stack.md#64-server-and-gateway-arguments)).

A llama-server entry sets **`disableKeepAlives: true`** unless it runs a native build of llama.cpp
v1.1.0 or later. An earlier llama-server, the shipped images `b11541` among them, advertises
keep-alive on a streamed response, then closes the connection, and llama-swap writes the next
request to that closed connection when it arrives within a few tens of milliseconds: 502
`proxy error: EOF`, 3 in 156 streamed requests in llama-swap #1205. An agent sends its requests
back to back. The cost is one loopback connection per request. The cause, llama.cpp #29680, is
fixed by #30492, commit `cf9a9957d` of 2026-11-15, which v1.1.0 and later hold. On 2026-12-20,
through llama-swap v284, the 27B on the native v1.2.0 kept the connection of each of ten streamed
responses open for the 5 s it advertises, and on the `b11541` image closed it at once each time
(#29680's own check, on the model's port; roadmap `basalt-adoption`). 600 streamed requests
through the gateway, without the setting, failed on neither: the window lasts about a millisecond,
too short for a probe to show, so the server's close decides. A native build that is not a
release, such as one from a commit, keeps the setting, its fix unknown.

## 7. Settings Not to Miss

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
- **Idle unload**: the gateway's `ttl` stops an idle backend after 30 minutes; the next request
  starts it again. llama-server's own `--sleep-idle-seconds` is not used: it keeps the process and
  would reload the model on the next request, whatever else holds the VRAM by then.


## 8. What llama-server Now Does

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

## 9. Corrections to the March 2026 Analysis

| March 2026 claim | October 2026 |
|---|---|
| llama.cpp: "basic per-session" KV, no sharing between requests | Wrong: prompt cache in RAM, slots, unified KV pool |
| llama-server: sequential processing, flat throughput whatever the concurrency | Wrong: continuous batching on by default |
| vLLM excluded because SGLang is faster on one GPU | On consumer Blackwell with hybrid Qwen models, vLLM is the most credible second engine (NVFP4 W4A4, MTP, Unsloth recipes); SGLang the least |
| RadixAttention computes a system prompt sent 20 times only once | vLLM (prefix caching) and llama.cpp (prompt cache) do it too; sequentially, the advantage disappears |
| Prebuilt llama.cpp binaries target sm_89, so compile for `120` | The official images ship `120a-real` kernels; a native build must target `120a` to match them |

---

## Decisions

### 2026-11-14 — llama.cpp built from its releases `vX.Y.Z`

Decided with the user at the opening of the roadmap `release-0-3-1`, built in its phase 0: ai-ctl
builds llama.cpp at its releases `vX.Y.Z`, which `latest`, `build outdated` and `build update`
take, and never at its nightly tags `b<N>`. A release is built with `LLAMA_BUILD_IS_DEV=OFF`, as
llama.cpp asks of a build from a release tag, so that `--version` prints `1.0.0` and not
`1.0.0-dev`; llama.cpp's own binaries and images of a release are those of the nightly on its
commit, which print `1.0.0-dev`. An installed `b<N>` build is not migrated: it reads as built from
a commit, `build update` builds the newest release beside it, and `build use` goes back to it. It
shapes §4 here, [stack.md §1](../stack.md#1-decisions-at-a-glance),
[toolchain.md §5](../toolchain.md#5-machine-setup), and the recipe in [builds.md](../builds.md).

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

- [llama.cpp — llama-server README (options, router mode, API)](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)
- [llama.cpp — CUDA Dockerfile](https://github.com/ggml-org/llama.cpp/blob/master/.devops/cuda.Dockerfile), [image workflow](https://github.com/ggml-org/llama.cpp/blob/master/.github/workflows/docker.yml), [CUDA architectures](https://github.com/ggml-org/llama.cpp/blob/master/ggml/src/ggml-cuda/CMakeLists.txt)
- [llama.cpp — Docker images](https://github.com/ggml-org/llama.cpp/blob/master/docs/docker.md)
- [llama.cpp PR #23269 — MTP and parallel decoding](https://github.com/ggml-org/llama.cpp/pull/23269)
- [llama.cpp issue #21255 — CUDA 13.2 and IQ3_S](https://github.com/ggml-org/llama.cpp/issues/21255)
- [llama.cpp issue #22364 — presets and `load-on-startup`](https://github.com/ggml-org/llama.cpp/issues/22364)
- [Llama-server router mode (glukhov.org)](https://glukhov.org/llm-hosting/llama-cpp/llama-server-router-mode/)
- [llama.cpp issue #29680 — keep-alive advertised, connection closed after a stream](https://github.com/ggml-org/llama.cpp/issues/29680)
- [llama-swap issue #1205 — 502 `proxy error: EOF` after a streamed response](https://github.com/mostlygeek/llama-swap/issues/1205), [PR #1211 — `disableKeepAlives`](https://github.com/mostlygeek/llama-swap/pull/1211)
- [Unsloth — Qwen3.6 guide (MTP, NVFP4, sampling)](https://unsloth.ai/docs/models/qwen3.6)
- [Unsloth — MTP guide](https://unsloth.ai/docs/models/mtp)
- [OrcaRouter — Qwen3.8-27B with vLLM](https://www.orcarouter.ai/de/blog/qwen-3-8-27b-vllm)
- [NVIDIA — Qwen3.6-27B-NVFP4](https://huggingface.co/nvidia/Qwen3.6-27B-NVFP4)
- [vLLM issue #40696 — prefix caching of hybrid models](https://github.com/vllm-project/vllm/issues/40696)
- [vLLM PR #46384 — prefix matching for hybrid models](https://github.com/vllm-project/vllm/pull/46384)
- [LMCache — Qwen3.5 / 3.6 / 3.8 recipe](https://docs.lmcache.ai/recipes/qwen3_5.html)
- [packet.ai — vLLM prefix caching on by default](https://packet.ai/blog/vllm-prefix-caching)

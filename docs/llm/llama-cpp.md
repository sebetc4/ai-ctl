# LLM: llama.cpp

llama.cpp's `llama-server` serves GGUF models, on every card ai-ctl supports. ai-ctl builds it,
`ai-ctl build llama.cpp`, or runs its official images, and the gateway serves the inventory's
`llama-server` models with it. This document says what llama.cpp brings; how it runs, from a native
build or an official image; and its arguments and settings behind the gateway. The gateway's common
settings and the clients are in [stack.md](../stack.md), Basalt in [basalt.md](basalt.md), the
GPU's sharing in [gpu/llama-swap.md](../gpu/llama-swap.md), and a model's way into the inventory in
[models.md](../models.md). What it says of llama.cpp is read at v1.2.0.

---

## 1. llama.cpp, the GGUF Engine

| What it brings | Detail |
|---|---|
| One file a model | A GGUF holds the weights at one quantization, the tokenizer and the chat template: a model in 8 or 4 bits is a file a small card holds, and the same file runs on an RTX 20 as on an RTX 50 |
| Memory by need | The weights, then the context asked for: a shorter `ctx_size` gives a smaller model on the card ([models.md §1](../models.md#1-choose-a-model-the-card-holds)) |
| The APIs | OpenAI's `/v1/chat/completions`, `/v1/responses` and `/v1/embeddings`, and Anthropic's `/v1/messages`, with tool calls and a reasoning kept apart from the answer |
| RAM put to use | Past conversations kept in RAM (`--cache-ram`), so that a client going back to an earlier one finds its context computed; the experts of an MoE model kept on the CPU (`--n-cpu-moe`) |
| Speculative decoding | A draft checked by the model, several tokens a step: from a second, smaller model, or from a model's own MTP head (`--spec-type draft-mtp`) |

Its router mode, several models behind one server, is not used: llama-swap alone swaps
([gpu/llama-swap.md](../gpu/llama-swap.md)).

## 2. Native Build or Official Image

| | Native build | Official image |
|---|---|---|
| Freshness | Any commit; ai-ctl takes the releases `vX.Y.Z` | Rebuilt once a day by llama.cpp's workflow (`cron: '12 4 * * *'`), under tags `server-cuda-b<N>` and `server-cuda13-b<N>` |
| The card's kernels | Compiled for the machine's card alone, [its own architecture](../builds.md#build) | Compiled for ggml's default list, which holds every card from the RTX 20 to the RTX 50 series; `server-cuda` on CUDA 12.8.1, `server-cuda13` on CUDA 13.5.0 |
| Host needs | NVIDIA driver, CUDA toolkit, a host compiler `nvcc` accepts, CMake, git | NVIDIA driver, podman, NVIDIA Container Toolkit, a CDI specification |
| Rollback | Versioned builds kept side by side | The image's tag, pinned by digest |
| Failure modes | A toolkit's bugs (CUDA 13.2), a compiler too new for `nvcc` | A CDI specification left on an older driver, SELinux labels, mounted paths |

Neither is faster by construction: both run kernels compiled for the card, and what differs, the
CPU backend, every variant of it in the image, which picks one for the processor as it starts,
and the one compiled for the machine in a native build, does not count while the whole model is on
the card. ai-ctl builds natively by default, for the exact commit and
the control over the options, and takes an image as a second runtime, so that
[the bench](../bench.md) compares the two on one model and the same flags. An image is a backend of
the inventory whose `source` names it, for `llama-server` alone
([README](../../README.md#the-inventory)).

The gateway runs an image with the same llama-server arguments as a native build, after
`<ai-ctl> guard --model <model> [--ram-mib <n> --reserve-mib <n>] --container -- podman run --rm
--replace --name ai-ctl-<model> --pull=never --no-healthcheck --network host --security-opt
label=disable --device nvidia.com/gpu=all --oom-score-adj 1000 --env LLAMA_API_KEY --volume
<models_dir>:<models_dir>:ro <image>`, and stops it with `podman stop ai-ctl-<model>`. Name each
image in the inventory by tag and digest, `<image>:<tag>@sha256:<digest>`: podman runs the content
of the digest, which no registry can move as it moves a tag, and `ai-ctl up` warns of an image named
by its tag only.

- `--security-opt label=disable`: under SELinux, a confined container reads the models only when
  their directory carries a container's label. Without SELinux separation it reads them as they
  are, and no label on the host changes; the container stays rootless and the mount read-only.
- `--network host`: the server binds `127.0.0.1:${PORT}` as a native build does, with no port
  forwarder between the gateway and the server the bench measures.
- `--no-healthcheck`: the image's `HEALTHCHECK` probes `localhost:8080`, which on the host's
  network is the gateway. llama-swap runs its own check.
- `--pull=never`: a first pull, several GB, would outlast llama-swap's health check, so `ai-ctl up`
  pulls a missing image before starting the gateway.
- `--replace`: a container left behind by a crash does not block the next start. llama-server
  stops on SIGTERM, which `podman stop` sends first.
- `ai-ctl guard ... --container --`: the guard checks the machine's RAM when the model declares
  its `ram_mib` and the inventory its `ram_reserve_mib`, then gives its place to podman; the server
  is neither put in a scope nor limited, podman running it in a group of its own
  ([gpu/ram.md](../gpu/ram.md)).
- `--oom-score-adj 1000`: the server is the first program stopped when the RAM runs out, as the
  guard marks a native one.
- `--env LLAMA_API_KEY`: the key's variable, which llama-swap sets for the model's command, passes
  into the container.

## 3. Arguments Behind the Gateway

ai-ctl writes each `llama-server` model's command as below, `<model flags>` holding its files,
its context size and its flags:

```
llama-server --host 127.0.0.1 --port ${PORT} --alias <model id> --metrics <model flags>
```

`--alias` makes llama-server name the model as clients do, and `--metrics` opens `/metrics`, which
the bench reads. The key reaches it as `LLAMA_API_KEY` in its environment, which a `podman run`
passes into its container ([stack.md §3.3](../stack.md#33-server-and-gateway-arguments)).

**A model that embeds**, one whose entry holds an `[models.embedding]` table, runs on the CPU, for a
text of up to its `ctx_size` tokens. ai-ctl writes after its files, in place of
`[defaults.llama-server]`, whose flags are a chat model's:

```
--ctx-size <ctx_size> --embeddings --device none --n-gpu-layers 0 --batch-size <ctx_size> --ubatch-size <ctx_size> --parallel 1
```

- **`--device none`** keeps the card untouched: under `--n-gpu-layers 0` alone, llama-server still
  computes on it. On an RTX 5090 Laptop, EmbeddingGemma 2, a file of 310 MB, then holds 1.2 GiB of it.
- **The ubatch holds the whole window**: a model that does not pool its last token, such as
  EmbeddingGemma 2, refuses a text longer than its ubatch, 512 tokens by default. One that does, such
  as Qwen3-Embedding, is bounded by its context alone, and refuses a text that fills it.
- **`threads`** stays the inventory's. On an RTX 5090 Laptop's processor, 16 threads in place of
  llama-server's default take EmbeddingGemma 2 from 9.1 s to 6.6 s on a document of 4,000 tokens; a
  sentence stays at about 40 ms.

Its flags may not undo what its clients read: `embeddings` and `rerank`, which decide what the server
answers; `device`, `mmproj-device` and `n-gpu-layers`, which choose where it runs; `batch-size`,
`ubatch-size` and `parallel`, which cut its window; and `embd-normalize`, are refused, by any of
their names. So is `pooling` at `none` or `rank`, under which `/v1/embeddings` answers 400 to every
request; `mean`, `cls` and `last` can be set. Without the flag, llama-server takes the pooling the
model's file names, and `none` when it names none.

The inventory refuses the flags ai-ctl sets, `host`, `port`, `alias`, `metrics`, `ctx-size`,
`model`, `api-key` and `api-key-file`, and those that in llama-server v1.2.0 replace the model,
move the server, unload it or give a request more than the model (`common/arg.cpp`,
`tools/server/`):

- **Another model.** `hf-repo` and `docker-repo` download a model and load it in place of
  `--model`'s, and a repository that holds a `preset.ini` makes the server llama-server's own
  router of models. `model-url` and `mmproj-url` download to the path `--model` or `--mmproj`
  gives: the file there is removed when the URL's server names an `ETag` for it, none being
  recorded beside a file llama-server did not download (`common/download.cpp`). Each preset,
  `embd-gemma-default`, `fim-qwen-1.5b-default`, `fim-qwen-3b-default`, `fim-qwen-7b-default`,
  `fim-qwen-7b-spec`, `fim-qwen-14b-spec`, `fim-qwen-30b-default`, `gpt-oss-20b-default`,
  `gpt-oss-120b-default`, `vision-gemma-4b-default` and `vision-gemma-12b-default`, names a
  repository, and sets a port of its own and its context.
- **The routes and the listener.** `api-prefix` moves every route, `/health` included.
  `ssl-key-file` and `ssl-cert-file`, given together, make the listener TLS, which the gateway
  does not speak, and stop a server built without it. `reuse-port` binds the port with
  `SO_REUSEPORT`, under which a second socket binds it too. `connect` starts `llama-connect`,
  which opens the server to a remote browser, and stops the start where that program is not found.
- **Its own unloading.** `sleep-idle-seconds`, which the gateway's `ttl` replaces
  ([§4, Idle unload](#4-settings-not-to-miss)).
- **More than the model to whoever holds the key.** There is one key and no roles
  ([security.md §3](../security.md#3-the-api-key)), so that each of these would be every client's.
  `tools` and `agent` open `/tools`, by which a request holding the key reads and writes the
  user's files and runs a shell command, `read_file`, `write_file` and `exec_shell_command` among
  its tools. `mcp-servers-config` and `mcp-servers-json` run the programs they name and open the
  same route to their tools. `ui-mcp-proxy`, its other name `webui-mcp-proxy`, and `agent` open
  `/cors-proxy`, which fetches the URL a request names. `media-allow-private-urls` lets the URL of
  a request's image, sound or video name a host of the machine's own networks, loopback included,
  which llama-server refuses otherwise. `up` keeps their variables, `LLAMA_ARG_TOOLS` among them,
  out of the gateway's environment.

Three flags stay the inventory's, each opening a folder its owner names to every client that holds
the key: name there a folder that holds nothing else. `path`, the folder of static pages: a
request reads each file under it at `/upstream/<model>/<file>`, and its `index.html` answers at
`/` on the server's port without the key. `media-path`: a request's `file://` URL names a file
under it, which the server reads as the request's media. `slot-save-path`: `POST
/slots/<n>?action=save` writes there a file the request names, and `action=restore` reads one
back.

**ai-ctl builds llama-server without its video input**, which llama.cpp turns on by default
(`MTMD_VIDEO`). A request's media is then a sound, or an image the server's own decoder reads, PNG,
JPEG, GIF, BMP, TGA or Netpbm; a video and a WebP are refused. With that input, llama-server v1.2.0
gives what its decoders do not read to `ffprobe`, then `ffmpeg`, with no format named and no
whitelist: a DASH manifest sent as an `image_url` has `ffmpeg` read a video by the path it names,
and fetch an `http` address, the machine's loopback and local network included (ffmpeg 8.1.4).

A model in an official image keeps that input: the image's own `ffprobe` and `ffmpeg` read what a
request sends a model with a projector, in its container, the key in their environment. Such a
manifest reaches there the videos of the image and of `models_dir`, and, the container being on the
host's network, the same addresses.

A flag, or a file's flag, that is none of the long options
`llama-server --help` lists at v1.2.0 is not refused: `doctor` and `up` warn of it
([commands.md](../commands.md#doctor)), for an image's llama-server as for a build's, whatever
release the image holds.

A llama-server entry sets **`disableKeepAlives: true`** unless it runs a native build of llama.cpp
v1.1.0 or later. An earlier llama-server advertises keep-alive on a streamed response, then closes
the connection, and llama-swap writes the next request to that closed connection when it arrives
within about a millisecond: a 502, `proxy error: EOF`, for a client such as an agent, which sends
its requests back to back (llama.cpp #29680, llama-swap #1205). With the setting, llama-swap opens
one loopback connection a request. An image, and a native build that is not a release, such as one
from a commit, keep the setting, ai-ctl not knowing whether they hold the fix.

## 4. Settings Not to Miss

Each is a flag of a chat model's `[models.flags]`, or of `[defaults.llama-server]` for all of them.
The inventory `init` installs sets one, `cache-ram`, in its chat example: the others are llama-server's
own defaults until a model needs otherwise.

- **`cache-ram`**, the RAM its past conversations may take, in MiB: 8192 by default, more than a
  machine of 16 GB has left for it, and counted in the model's `ram_mib`
  ([models.md §6](../models.md#6-measure-its-vram-and-ram)). llama-server makes room before each
  save and skips a conversation larger than the limit. A larger one serves a client that goes from
  one long conversation to another and back: the first is still in RAM and its prefill is not
  redone.
- **`fit`** is on by default, with a margin of 1024 MiB (`fit-target`): when the card lacks room
  for the model and that margin, llama-server moves layers to the CPU instead of failing, with no
  line in its log. The model answers many times slower. `fit = "off"` makes such a load fail, which
  [models.md §4](../models.md#4-declare-it) uses while a model is measured.
- **`parallel`**: unset, llama-server takes four slots that share one context, so that each request
  may take the whole `ctx_size`, and four may run at once, each slower. `parallel = 1` makes them
  wait their turn. A `parallel` above 1 without `kv-unified = true` splits the context into equal
  parts.
- **The KV cache's type**, `cache-type-k` and `cache-type-v`, f16 by default: `q8_0` takes less of
  the card for the same context. If a model's answers turn incoherent or slow on it, go back to
  f16 and lower `ctx_size`; either way the budgets are measured again.
- **`reasoning-effort`** sets the level a model's template reasons at when a request gives none:
  `minimal`, `low`, `medium`, `high`, `xhigh` or `max`, as the template knows them. A model whose
  default is its longest is slow on a small card.
- **Speculative decoding**, for a model that comes with an MTP head: `spec-type = "draft-mtp"`,
  which takes the head inside the model's own GGUF, or the one a `model-draft` file of the model
  holds when it has one, and `spec-draft-n-max`, the tokens drafted a step, 3 by default.
  `ai-ctl bench run` gives the share of drafts accepted, from `/metrics`
  (`llamacpp:spec_decode_num_accepted_tokens_total` against
  `llamacpp:spec_decode_num_draft_tokens_total`): compare the speeds of one run a value.
- **An edited history**: for a client that changes the beginning of a conversation, as a
  compaction does, llama-server keeps the part both versions start with and computes the rest
  again. A model whose memory cannot be cut back at any position, one with a sliding attention
  window or a recurrent or hybrid memory, gets checkpoints of its slot's context
  (`ctx-checkpoints`, 32 a slot by default) and restarts from the last one that lies before the
  change, from nothing when none does.
- **Idle unload**: the gateway's `ttl` stops an idle model's server, which frees the card
  entirely; the next request starts it again. llama-server's own `sleep-idle-seconds` is not used,
  and the inventory refuses it: it keeps the process and loads the model again at the next
  request, whatever else holds the card by then.

---

## Sources

- [llama.cpp — llama-server's README (options, API)](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/README.md), [its options, `common/arg.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/common/arg.cpp)
- [llama.cpp — a model downloaded, `common/download.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/common/download.cpp), [the router and the features behind a flag, `tools/server/server.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server.cpp), [the listener and the routes' prefix, `tools/server/server-http.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-http.cpp), [`llama-connect`, `tools/server/server-connect.h`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-connect.h), [the tools, `tools/server/server-tools.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-tools.cpp), [the MCP servers, `tools/server/server-mcp.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-mcp.cpp), [the proxy, `tools/server/server-cors-proxy.h`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-cors-proxy.h), [a request's media, `tools/server/server-common.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-common.cpp)
- [llama.cpp — CUDA Dockerfile](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/.devops/cuda.Dockerfile), [image workflow](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/.github/workflows/docker.yml), [CUDA architectures](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/ggml/src/ggml-cuda/CMakeLists.txt)
- [llama.cpp — the prompt cache, `tools/server/server-slot-sched.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-slot-sched.cpp), [the context checkpoints, `tools/server/server-context.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-context.cpp)
- [llama.cpp — speculative decoding, `docs/speculative.md`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/docs/speculative.md), [where the MTP head is read from, `common/speculative.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/common/speculative.cpp)
- [llama.cpp issue #21255 — CUDA 13.2 and IQ3_S](https://github.com/ggml-org/llama.cpp/issues/21255)
- [llama.cpp issue #29680 — keep-alive advertised, connection closed after a stream](https://github.com/ggml-org/llama.cpp/issues/29680)
- [llama-swap issue #1205 — 502 `proxy error: EOF` after a streamed response](https://github.com/mostlygeek/llama-swap/issues/1205), [PR #1211 — `disableKeepAlives`](https://github.com/mostlygeek/llama-swap/pull/1211)

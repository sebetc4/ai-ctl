# Image and Video Generation: stable-diffusion.cpp

stable-diffusion.cpp's `sd-server` generates images and videos on the GPU from a diffusion model,
a VAE and one or more text encoders, on every card ai-ctl supports. It answers OpenAI's image
endpoints, the stable-diffusion-webui API and job routes of its own, which make the videos.
ai-ctl builds it, `ai-ctl build stable-diffusion.cpp`, and the gateway serves the inventory's
`sd-server` models with it. This document says how it builds, runs, gets ready and answers, and
what guards it. What it says of stable-diffusion.cpp is read at `master-1307-0a45f1e`, with
ai-ctl's three patches applied, and what it says of llama-swap at v287, the release ai-ctl pins.

---

## 1. Build

- **Repository and releases.** `https://github.com/leejet/stable-diffusion.cpp.git`, MIT. Its
  releases are the tags `master-<N>-<hash>`, several a day, ordered by `<N>`; `ai-ctl build
  stable-diffusion.cpp` takes the newest. A model's budgets hold for the release they were
  measured on.
- **Patches.** The recipe applies three, and refuses a release one of them does not apply to:
  `reuse-address.patch` (§2, Binding its port), `wait-for-job.patch` (§2, Jobs) and
  `z-image-parts.patch`, which loads Z-Image's attention weights as their publisher splits them,
  in three parts. A build made without one of them, or without one of the recipe's options, is off
  its recipe, and `doctor`, `gateway config` and `up` refuse it with the command that builds it
  again.
- **Submodules.** The recipe checks out two of the project's five: `ggml`, from
  `https://github.com/leejet/ggml.git`, a fork, and `thirdparty/cutlass`, NVIDIA's CUTLASS, from
  `https://github.com/NVIDIA/cutlass.git` at `v3.9.2`, BSD-3-Clause, whose headers the project's
  own CUDA kernels are compiled with: CMake stops without them, `CUTLASS headers not found at …`.
  The three others, the server's web frontend and the WebP and WebM libraries, are left out.
- **Options.** The builder's own
  ([whisper-cpp.md §1](../audio/whisper-cpp.md#1-build)), plus:
  - `SD_CUDA=ON`, which sets `GGML_CUDA`;
  - `SD_BUILD_EXAMPLES=ON`: the server is the target `sd-server`, its binary `bin/sd-server`;
  - `SD_SERVER_BUILD_FRONTEND=OFF`. It defaults on, and with `pnpm` on the `PATH` the build would
    run `pnpm install` in the frontend: packages fetched from npm and run at build time;
  - `SD_WEBP=OFF` and `SD_WEBM=OFF`;
  - `SD_OPENSSL=OFF`. A request holding the key can ask `sd-server` to download over HTTPS the
    model files a script names, `POST /sdcpp/v1/dgl/downloads`; built without OpenSSL, it answers
    501, `this server was built without HTTPS download support`, so that ai-ctl's gateway fetches
    no model ([security.md §7](../security.md#7-what-ai-ctl-runs)).
- **Version and devices.** `--version` exits 0 and prints
  `stable-diffusion.cpp version <release>, commit <hash>`; `--list-devices` prints one
  `name<TAB>description` line per device. The recipe's smoke test runs the first.
- **RAM.** One step of this build, a CUDA kernel, takes about 7 GiB by itself
  ([builds.md](../builds.md#build)).

---

## 2. Serving

- **Options.**
  - `-l/--listen-ip` (default `127.0.0.1`), `--listen-port` (8368) and `--serve-html-path`.
  - The model's files: `-m/--model`, `--diffusion-model`, `--vae`, `--llm` (an LLM text encoder)
    and `--llm_vision` (its projector), `--clip_l`, `--clip_g` and `--t5xxl`.
  - The defaults of a generation: `--steps` (20), `--cfg-scale` (7.0), `--sampling-method`, and
    `--sigmas`, a list of values or a model's preset.
  - Memory: `--offload-to-cpu`, `--max-vram`, `--eager-load`, `--max-ram`, a budget in GiB for
    the weights held in RAM, and `--weight-residency-ttl`, off by default, the seconds after its
    last job at which an idle server unloads its weights from the RAM and the card
    (`examples/server/async_jobs.cpp`).
  - The key and the origins: `--api-key`, `--api-key-file` and `--cors-origins` (§3).
  - The jobs' files: `--model-dir`, `--dgl-dir`, `--output-dir`, and `--autodl`, off by default
    (Jobs, below).
- **Placement, `--auto-fit`, on by default.** Each component computes on the GPU, and the weights
  that do not fit the free VRAM read at the start stay in RAM, then on disk, by its guide, rather
  than the start failing. So a model started while another holds part of the card would run with
  weights left in RAM, slower: its
  `vram_mib` is what keeps llama-swap from starting it there.
- **The weights load before the server listens**, under the `--eager-load` ai-ctl gives it: it
  reads the weights the card and the RAM hold, then listens, and ends with 1 when the model does
  not load. Its readiness then covers the load, and the memory llama-swap sees after the start is
  the model's.
- **Routes** (`examples/server/`):
  - `GET /`, a line of text, or the web frontend where one is built;
  - `GET /v1/models` answers one fixed model, `sd-cpp-local`;
  - `/v1/images/generations` and `/v1/images/edits`, OpenAI's;
  - `/sdapi/v1/txt2img` and `/sdapi/v1/img2img`, the stable-diffusion-webui API;
  - `/sdcpp/v1/…`, its own: `capabilities`, the jobs `img_gen` and `vid_gen`, `jobs/<id>`, the
    scripts and media of DGL, and the model catalog, `recipes`, `model-files`, `models/refresh`
    and `models/status`.

  There is no `/health`: `GET /` is the one route that answers without the key, the `OPTIONS`
  preflight aside (§3). Behind the gateway, a client reaches the routes llama-swap does not route
  by `/upstream/<model>/…`.
- **Another model than the entry's cannot be loaded.** A native job may name a `model`, a recipe
  and files of the server's catalog, which then stays the server's model. The catalog's files are
  those under `--model-dir`, by default `models` in the current directory; the server runs in the
  gateway's directory, which holds no `models`, and ai-ctl reserves `model-dir`: such a request is
  refused, `missing required model`, the entry's model still answering. A model loaded that way
  would sit outside llama-swap's arbitration of the card.
- **Jobs, and videos.** `POST /sdcpp/v1/img_gen` and `POST /sdcpp/v1/vid_gen` queue a job and
  answer 202 at once with its `id` and a `poll_url`; `GET /sdcpp/v1/jobs/<id>` gives its stages,
  then its result, the whole file in `result.b64_json` for a video; `POST
  /sdcpp/v1/jobs/<id>/cancel` cancels it. A job kept 600 s after its end answers 410 after that.
  - The server reads from the weights what it makes, which `GET /sdcpp/v1/capabilities` tells
    (`supported_modes`): no flag tells it that a model makes video. The inventory's `output =
    "video"` tells the gateway's clients
    ([gpu/llama-swap.md](../gpu/llama-swap.md#what-each-model-can-do)).
  - A video request holds `prompt`, `width`, `height`, `video_frames`, `fps`, `seed`, an
    optional `init_image`, the first frame as a data URI, and `output_format`: left out, an AVI
    in MJPEG; `mp4`, H.264, or `webm`, VP9, both encoded by `ffmpeg`, the one `SD_FFMPEG_PATH`
    names or else the first on the gateway's `PATH`. A request's `sample_params` override the
    steps, guidance and schedule of the command line.
  - **`?wait=true`, by a patch of ai-ctl's**, `wait-for-job.patch`: the submission of an image or a
    video answers once its job has ended, 200 with the job as `GET /sdcpp/v1/jobs/<id>` gives it,
    a failed generation included, to read in its `status`; a client that leaves cancels its job.
    The reason is llama-swap's (Behind llama-swap, below).
  - **DGL jobs.** `POST /sdcpp/v1/dgl/jobs` runs a script of the project's own language over the
    loaded model. A script reads by their path the images, sounds, videos, tensors and media
    metadata the user can read; a WAV or an AVI is read by the project's own readers, and
    `ffmpeg`, which also writes the encoded clips, reads what they do not, held to format and
    protocol whitelists. It loads no model file but those the server was started with, the shards
    of an index among them, and those of the model directories, and writes only under
    `--output-dir`, by default `output` in the gateway's directory. `POST /sdcpp/v1/dgl/script`
    saves a script, any text under a name ending in `.dgl`, its folders created, under
    `--dgl-dir`, by default `dgl` in the gateway's directory, and
    replaces one only when the request's `previous_source` is the text on disk, 409 otherwise;
    `GET` reads it back. `POST /sdcpp/v1/media/upload?name=<file>` saves an image, a video or a
    sound of up to 256 MiB, its header matching its extension, under `input/web-uploads/` in the
    gateway's directory, named after the file and its content's hash. No bound is set on their
    number, and ai-ctl removes none. A DGL job answers 202 at once, with or without `wait`, so
    that llama-swap does not see it run, and another client's request or the model's `ttl` may
    stop its server in the middle.
- **The OpenAI route.** `POST /v1/images/generations` reads `prompt`, `n`, `size` (`WxH`),
  `output_format` (`png` by default) and `output_compression`. It ignores `model` and
  `response_format`, and always answers `data[].b64_json`. Steps, CFG and the sampler come from
  the server's command line, the model's flags in the inventory. `POST /v1/images/edits` takes
  reference images, for a model that reads them.
- **The sdapi route.** `POST /sdapi/v1/txt2img` reads `prompt`, `negative_prompt`, `seed`,
  `steps`, `batch_size`, `cfg_scale`, `width`, `height`, `clip_skip`, `sampler_name` and
  `scheduler`, the webui's hires fields, `lora` and `extra_images`, and answers `images`, `info`
  and `parameters`.
- **What a request may ask.** An image of 4096 pixels a side at the most, 1 to 8 images, 1 to 100
  steps; the server bounds no video's width nor height. A model's own limits, and the card's,
  come first, and a size too large for the card can end the server. On the OpenAI and sdapi
  routes, a prompt may embed `<sd_cpp_extra_args>{…}</sd_cpp_extra_args>`, JSON that sets a
  generation's parameters within those bounds; a job of `/sdcpp/v1` takes them in its body.
- **Parentheses and brackets in a prompt** are attention weights, `(important)`, `[less]`,
  `(word:1.3)`, for the families whose text encoder reads them: a client escapes literal ones,
  `\(` and `\)`.
- **Readiness.** `GET /` answers 200 without the key once the server listens, after its weights
  (above). SIGTERM ends it with 143: it installs no handler on a TCP address.
- **Binding its port.** A port it cannot bind ends it with 1, `failed to listen on: <address>`.
  Its cpp-httplib sets `SO_REUSEPORT` in place of `SO_REUSEADDR` on Linux, as whisper.cpp's does:
  a second `sd-server` would bind a port the first still listens on, the kernel sharing the
  connections between them, and the server could not bind a port where another server's connection
  is in TIME-WAIT, for up to 60 s. ai-ctl binds it with `SO_REUSEADDR` alone, as llama-server
  does, by `reuse-address.patch`.
- **Behind llama-swap.** Each model runs as
  `sd-server --listen-ip 127.0.0.1 --listen-port ${PORT} --eager-load --api-key-file <key file>
  <files> <flags>`, with a `checkEndpoint` on `/`. The inventory refuses the flags `listen-ip`,
  `listen-port`, `eager-load`, `model`, `diffusion-model`, `model-dir`, `api-key`,
  `api-key-file` and `weight-residency-ttl`, the files being the entry's `files`. An idle model
  is unloaded by llama-swap's `ttl`, which stops its server; the server's own unloading would
  have the next generation read the weights again, as without `--eager-load`. A flag, or a
  file's flag, that is none of the long options of the server's option tables at
  `master-1307-0a45f1e` is not refused: `doctor` and `up` warn of it
  ([commands.md](../commands.md#doctor)).
  - `POST /v1/images/generations`, `/v1/images/edits`, `/sdapi/v1/txt2img` and
    `/sdapi/v1/img2img` are routed by the `model` of their body: llama-swap stops the model in the
    way, starts the one named and forwards the request.
  - **A video is asked in one request, or in a job that is polled.** In one request, by `POST
    /upstream/<model>/sdcpp/v1/vid_gen?wait=true`. In a job, by llama-swap's own route, `POST
    /sdcpp/v1/vid_gen`, or `/sdcpp/v1/img_gen` for an image, the inventory's name in the body's
    `model`, which llama-swap takes out before `sd-server` reads it as a recipe; the job is then read
    at its `poll_url`, `GET /sdcpp/v1/jobs/<id>`, and cancelled by `POST /sdcpp/v1/jobs/<id>/cancel`,
    neither naming the model. A job submitted through `/upstream/<model>/…` is polled there alone, a
    `/upstream/<model>` its `poll_url` lacks. `/v1/videos`, OpenAI's video API, has no route on
    `sd-server`: the model is started and the server's 404 comes back.
  - **llama-swap keeps the model of a job of its own route, and does not see one submitted through
    `/upstream/<model>/…`.** It polls the first until it ends, then waits until the client has read
    the finished job, 60 s at the most, its `async.wait`, which ai-ctl leaves at its default; until
    then another client's request for a model that does not fit the card beside it waits, and the
    `ttl` does not run. The job counts against the model's `concurrency_limit` as long: under a limit
    of 1, a finished job nobody reads has every other request to the model refused, in 429, for those
    60 s. A job that failed or was cancelled lets the model go within 2 s. The second has no request
    in flight between two polls: such a request stops its server at once, the job lost, and so does
    its `ttl` when nobody polls. With `?wait=true` its request stays open until the clip is done, as
    an image's by `/v1/images/generations`, and protects it as well. On llama-swap's own route
    `?wait=true` holds the model 60 s too long: the result it answers does not count as read.
  - **A server that dies during a job** gives the held request a 502 with an empty body; a later
    request starts the server again.
  - **A poll never starts a model.** ai-ctl writes llama-swap's `upstream.ignorePaths` on
    `^/sdcpp/v1/jobs/` when the inventory holds an `sd-server` model: through
    `/upstream/<model>/…`, the poll of a job whose server was stopped answers 409, no model started,
    where starting it would evict another model to find no job. llama-swap's own route answers 404,
    `job <id> not found`, and starts none either.
  - **The origin.** llama-swap forwards the client's `Host` and `Origin`, and the server answers
    403 `Request origin is not allowed` to a request whose `Host` is neither `localhost`, its
    listen address nor an IP address, a machine's name for one, and to a page's request whose
    `Origin` is not `http://<Host>`; `localhost`, `127.0.0.1` and `10.0.2.2`, the address
    OpenWebUI's container reaches the gateway by, pass. A client that reaches the gateway by a
    host name, with `expose = true` or from a container, needs that origin in the `sd-server`
    models' flags, `cors-origins = "http://<name>:<port>"` under `[defaults.sd-server]`, and a
    page served from another origin needs its own there. The flag lifts that 403 and no more:
    llama-swap removes the CORS headers the server answers a named origin with and sends its own,
    the same for every backend ([security.md §5](../security.md#5-cors)).

---

## 3. The Key

- **The server guards itself**, by `--api-key`, or `--api-key-file`, a file of keys, one a line.
  Every route needs the key, as `Authorization: Bearer` or `X-Api-Key`, but `GET /` and the
  `OPTIONS` preflight, answered 204; a request from a foreign origin gets 403 before the key is
  asked, and no `Access-Control-*` header goes to an origin `--cors-origins` does not name.
- **ai-ctl gives it the gateway's key file**, `--api-key-file` with the file `ai-ctl up` keeps
  the key in ([security.md §3](../security.md#3-the-api-key)), and reserves the flags `api-key`
  and `api-key-file`. No patch carries the key, and the command line shows a path, never the
  key. llama-swap checks `GET /`.
- **The key is read when a model starts**, where the other backends but Basalt hold the key the
  gateway was started with: a model of `sd-server` started after the key file changed takes the
  new key, the gateway keeping the old one, and answers 401 to the gateway's clients until
  `ai-ctl down` and `ai-ctl up`.

---

## 4. OpenWebUI

Read in OpenWebUI 0.13.0, in its images router (Sources). How to set OpenWebUI is in
[openwebui.md §7](../openwebui.md#7-images).

- **What it sends.** With the image engine `openai`, OpenWebUI sends
  `POST {base}/images/generations` with the key as a bearer token. The JSON holds `model`, the
  setting, or `dall-e-2` while it is empty, `prompt`, `n`, `size` (`512x512` by default) and
  `response_format: "b64_json"`, unless the model matches `^gpt-image`.
- **An edit**, with the edit engine `openai`, is `POST {base}/images/edits`, a multipart form with
  the edit's own key: `model`, `prompt`, `response_format` as above, `size` when the edit's
  setting or the tool gives one, and the images, one as `image`, a list as `image[]`. sd-server
  reads both, and makes an edit that names no size at its first image's.
- **What it reads.** `data[].url`, or else `data[].b64_json`. Its model list is a fixed list of
  OpenAI's models, so the model is typed by hand.
- **The fit.** sd-server always answers `data[].b64_json`, which OpenWebUI reads. The size is
  OpenWebUI's setting, unless the chat model gives its image tool one of its own, and the steps
  come from the server's command line.

---

## Sources

- [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp) at `master-1307-0a45f1e`: [the server's API, `examples/server/api.md`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/server/api.md), [its key and origins, `examples/server/server_access.cpp`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/server/server_access.cpp), [its options, `examples/common/common.cpp`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/common/common.cpp), [`examples/server/runtime.cpp`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/server/runtime.cpp), [its jobs and the idle unloading, `examples/server/async_jobs.cpp`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/server/async_jobs.cpp) and [`examples/common/dgl_model_sources.cpp`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/common/dgl_model_sources.cpp), [its backends and memory, `docs/guides/backend.md`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/docs/guides/backend.md), [DGL, `docs/dgl.md`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/docs/dgl.md), and a page a model family under [`docs/models/`](https://github.com/leejet/stable-diffusion.cpp/tree/master-1307-0a45f1e/docs/models)
- [llama-swap](https://github.com/mostlygeek/llama-swap) at v287: [its routes, `internal/server/server.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/server.go), [its video route and the jobs it follows, `internal/server/videos.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/videos.go), [`/upstream/<model>/…` and `upstream.ignorePaths`, `internal/server/api.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/api.go), [a model's proxy, its requests in flight and its `ttl`, `internal/process/process_command.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/process/process_command.go), [when a request stops another model, `internal/router/scheduler/fifo.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/router/scheduler/fifo.go), [the CORS headers it removes, `internal/swaputil/cors.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/swaputil/cors.go)
- [OpenWebUI](https://github.com/open-webui/open-webui) at `v0.13.0`: [`backend/open_webui/routers/images.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/routers/images.py), its images router; [`backend/open_webui/config.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/config.py), its settings' defaults; [`backend/open_webui/tools/builtin.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/tools/builtin.py), the chat model's image tools

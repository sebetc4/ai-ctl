# Image and Video Generation: stable-diffusion.cpp

stable-diffusion.cpp's `sd-server` generates images and videos on the GPU from a diffusion model,
a VAE and one or more text encoders. It answers OpenAI's image endpoints, the
stable-diffusion-webui API and job routes of its own, which make the videos.
ai-ctl builds it, `ai-ctl build stable-diffusion.cpp`, and the gateway serves the inventory's
`sd-server` models with it. This document says how it builds, runs, gets ready and answers, and what
guards it, and what it meets with each model measured; [models.md](models.md) gives the models it
serves. This machine built and measured
release `master-1203-da1c031` (2026-12-06), whose facts are dated 2026-12-06 and 2026-12-07, probed with nvcc 13.5.37, g++ 16.2.1 and
llama-swap v277; it serves `master-1278-f5917dd`, built on 2026-12-21, whose facts are dated so. Every other fact below was probed on this machine
on 2026-10-20 unless dated otherwise, at release `master-975-95b3090` (commit `95b30906`,
2026-10-18), with nvcc 13.4.92, g++ 16.2.1 and llama-swap v263.

---

## 1. Build

- **Repository and releases.** `https://github.com/leejet/stable-diffusion.cpp.git`, a personal
  account, MIT, 747 tags. 539 are `master-<N>-<hash>` releases, published several times a day.
  The rest are 206 older `master-<hash>` tags and two `workflow-` tags. A pattern of
  `master-<N>-<hash>`, ordered by `<N>`, picks the releases.
- **The release built.** `master-1278-f5917dd` is the current build, the one the gateway serves.
  The models of [models.md](models.md) were measured on `master-1203-da1c031`, which can no longer
  be built (below). `master-1257-9496c7b`, the newest release on 2026-12-18, is installed beside
  the current build for Ideogram 4.6 dev, which #2565 adds in `master-1218`, its bench run on it
  (roadmap `image-video-models`); no other model was measured on it. `ai-ctl build
  stable-diffusion.cpp` takes the newest release. Between `master-1098-b521db4`, built until
  then, and `master-1203`: #2436 loads
  LTX's INT8 ConvRot checkpoints, the only form of LTX-2.5's transformer the gateway serves; #2407 removes
  HiDream-O1-Image's speckles; #2492 fixes a crash of the VAE's decode from 2048×2048 up; #2538
  gives the server `--max-ram`, which bounds the weights two video models hold in RAM; #2537 and
  #2541 lower MiniMax-H3's VRAM. `ai-ctl build stable-diffusion.cpp` built it on 2026-12-07 in
  468 steps and 9 min 52 s, the four patches of its recipe then applied (§2, [security.md §7](../security.md#7-what-ai-ctl-runs)), into a 126.2 MB `sd-server` whose
  `--version` prints `stable-diffusion.cpp version master-1203-da1c031+, commit da1c031`. It built
  `master-1257-9496c7b` on 2026-12-18 in 479 steps and 9 min 24 s with CUDA 13.5.79, its three
  patches applied, into a 131.1 MB `sd-server` whose `--version` prints
  `stable-diffusion.cpp version master-1257-9496c7b+, commit 9496c7b`. The recipe builds the releases
  from `master-1213` on, `reuse-address.patch` applying to the bind #2540 brought, checked at
  `master-1218`, `master-1223` and `master-1257` (2026-12-18), and `master-1278` (2026-12-21):
  `master-1203-da1c031` cannot be built again. The recipe builds with `SD_OPENSSL` off: since #2632,
  in `master-1257`, a request holding the key can make `sd-server` download the model files a DGL
  script declares, over HTTPS (`examples/server/routes_dgl.cpp:117-124`, `:395-473`), and without
  OpenSSL it answers 501 ([security.md §7](../security.md#7-what-ai-ctl-runs)). Every build made
  before that option, OpenSSL linked, is off the recipe, and `doctor` and `up` refuse it: `ai-ctl build
  stable-diffusion.cpp` builds the newest release in its place.
- **Submodules.** There are four:
  - `ggml` comes from `https://github.com/leejet/ggml.git`, a fork, on its branch `sd.cpp`
    (`dc998771`, 2026-10-17, ggml 0.27.0);
  - `thirdparty/libwebp` and `thirdparty/libwebm`;
  - `examples/server/frontend` comes from `leejet/sdcpp-webui`.

  Only `ggml` is needed: `git submodule update --init --filter=blob:none -- ggml`.
- **CUTLASS.** Since `master-1024-77b72a2` (2026-10-28), the fork has a submodule of its own,
  `src/ggml-cuda/vendors/cutlass`: NVIDIA's CUTLASS, `https://github.com/NVIDIA/cutlass.git`,
  BSD-3-Clause, at `v3.9.2` (`ad7b2f5e`), 143 MB of headers checked out. ggml's
  `GGML_CUDA_CUTLASS_PATH` defaults to that folder, and CMake stops when the headers are not
  there: "CUTLASS headers not found at …". With them, ggml builds an INT8 GEMM (`mul-mat-i8.cu`)
  and a CuTe FlashAttention (`fattn-cute.cu`), which `ggml_cuda_flash_attn_ext` prefers when it
  supports the case; an empty `GGML_CUDA_CUTLASS_PATH` builds without both.
  On 2026-11-01 (#2253) the project took CUTLASS over: `thirdparty/cutlass`, a submodule of its
  own from the same repository at the same `v3.9.2`, its path in `SD_CUDA_CUTLASS_PATH`; the fork
  no longer holds it, and CMake stops the same way without it (`master-1071-cfdf3cf`, built on
  2026-11-09). The recipe names `thirdparty/cutlass` alone: a release whose fork held CUTLASS
  takes none of the recipe's patches.
  `ai-ctl build stable-diffusion.cpp` built that release in 307 steps and 2 min 47 s, 150 CUDA
  objects with those two among them, into a 94.9 MB `sd-server`. FLUX.3 Image Klein made a
  1024×1024 image in 9.9 s, 16 steps at CFG 1.0. Its attention, head size 128 over 4096 tokens
  and more, takes the CuTe kernel: its sampling took 9.2 s, and 10.0 s with
  `GGML_CUDA_DISABLE_CUTE_FATTN=1`, two images each. sd.cpp's own
  `flash attention auto: CUDA0 -> on (CUDA MMA)` line says only that attention is on.
- **Options.** The builder's options for llama.cpp, plus:
  - `SD_CUDA=ON`, which sets `GGML_CUDA`;
  - `SD_BUILD_EXAMPLES=ON`;
  - `SD_SERVER_BUILD_FRONTEND=OFF`. It defaults on, and with `pnpm` on the `PATH`, as it is on
    this machine, the build would run `pnpm install` in the frontend: packages fetched from npm
    and run at build time;
  - `SD_WEBP=OFF` and `SD_WEBM=OFF`, which default on only when their submodule is there.
- **The build.** `cmake --build … --target sd-server --parallel 24`: 266 steps, 147 CUDA objects,
  251 s.
  - Warnings: nvcc's `#174-D` in `ggml/src/ggml-cuda/sageattention/attn_utils.cuh`,
    `-Wstringop-overflow` in `thirdparty/stb_image.h`, and `wstring_convert` deprecated in
    `src/core/util.cpp`.
  - The binary is `bin/sd-server`, 92.0 MB. It links the same CUDA 13.4 libraries as
    whisper-server. Its 147 cubins are all `sm_120a`, with no PTX.
- **Version and devices.**
  - `--version` (exit 0) prints `stable-diffusion.cpp version master-975-95b3090, commit 95b3090`.
  - `--list-devices` (exit 0) prints ggml's CUDA banner on stderr, then one
    `name<TAB>description` line per device on stdout:
    `CUDA0<TAB>NVIDIA GeForce RTX 5090 Laptop GPU` and `CPU`.
  - Both are captured with `--help` in `tests/fixtures/`, as listed in its README.

---

## 2. Serving

- **Options.**
  - `-l/--listen-ip` (default `127.0.0.1`), `--listen-port` (1234) and `--serve-html-path`.
  - The model's files: `-m`, `--diffusion-model`, `--vae`, `--llm` (an LLM text encoder),
    `--clip_l`, `--clip_g` and `--t5xxl`.
  - The defaults of a generation: `--steps` (20), `--cfg-scale` (7.0) and `--sampling-method`.
  - `--lora-model-dir`, and `--rpc-servers`, which sends the work to remote ggml RPC servers.
  - Memory: `--offload-to-cpu`, `--max-vram` and `--eager-load`; at `master-1203`, `--max-ram`, a
    budget in GiB for the weights held in RAM, the rest read again from their files between a
    generation's stages.
  - At `master-1203`, the key and the origins, `--api-key`, `--api-key-file` and `--cors-origins`
    (§3); the jobs' files, `--model-dir`, `--dgl-dir`, `--output-dir` and `--autodl`, off by
    default (Jobs, below).
- **Placement, `--auto-fit`, on by default.** Each component is placed by the free VRAM read at
  the start ("CUDA0 free 23798 MiB, budget 23286 MiB"): on the GPU first, then in RAM, then on
  disk. Here everything went to `CUDA0`. On a GPU that already holds a backend, the log and
  `--help` say it would place weights in RAM instead of failing; not probed.
- **The weights load before the server listens.** Since `master-1277` (#2672), under
  `--eager-load` the server reads every weight before it listens: `master-1278` read Z-Image
  Turbo's three files in 2.1 s and answered `GET /` 2.4 s after its start, holding then 256 MiB of
  VRAM, its weights in RAM under `--offload-to-cpu` until the generation (probed on 2026-12-21).
  At `master-1203` it listened before it read a weight, `--eager-load` given or not: "ready" held
  no weight, the first request carried the load, which its job reported as its `loading` stage,
  and the VRAM llama-swap saw after the start was not the model's; with `--eager-load` that first
  job read every weight at once, without it each weight on its first use. Up to
  `master-1098`, `--eager-load` loaded the weights before the server listened. [models.md](models.md) gives
  each model's load.
- **Routes** (`examples/server/main.cpp`, `examples/server/routes_openai.cpp`):
  - `/`;
  - `GET /v1/models` answers one fixed model, `sd-cpp-local`;
  - `/v1/images/generations` and `/v1/images/edits`;
  - `/sdapi/v1/*`, the stable-diffusion-webui API;
  - `/sdcpp/v1/*`, for jobs, video and upscaling.

  There is no `/health`: at `master-1203`, `GET /` is the one route that answers without the
  key, the `OPTIONS` preflight aside (§3). `master-1017-be48649` (2026-10-28) adds model routes:
  `/sdcpp/v1/model-files`, `/sdcpp/v1/models/load`, `/unload`, `/refresh`, `/status`, and
  `/sdcpp/v1/recipes`. The key guards them (§3). Behind the gateway, probed on 2026-10-29 at
  `master-1024-77b72a2`:
  - A client reaches them only by `/upstream/<model>/…`: llama-swap answers 404 to
    `/sdcpp/v1/models/load` with the model in the body.
  - A load takes its files from the server's catalog, the files under `--model-dir`
    (`examples/server/model_catalog.cpp`), by default `models` in the current directory. The
    server runs in llama-swap's, the gateway's directory, which holds no `models`: the
    catalog is empty, and each of the 108 builtin recipes was refused, "missing required
    model", the model in use still answering. ai-ctl reserves `model-dir`, which would let a
    client load another model in place of the inventory's, outside llama-swap's arbitration
    of the VRAM.
  - An unload empties the server: its VRAM is freed, the route llama-swap checks still answers
    200 and llama-swap keeps the model running, so that each image request answers 503
    `model_not_loaded` until llama-swap stops it, at its `ttl`, a swap or `down`.
- **Jobs, and videos.** `POST /sdcpp/v1/img_gen` and `POST /sdcpp/v1/vid_gen` queue a job and
  answer 202 at once with its `id` and a `poll_url`; `GET /sdcpp/v1/jobs/<id>` gives its stages,
  then its result, the whole file in `result.b64_json` for a video; `POST
  /sdcpp/v1/jobs/<id>/cancel` cancels it. Probed on 2026-12-07 at `master-1203` with LTX-2.5
  distilled, 121 frames at 832×480 and 24 fps:
  - The server reads from the weights what it makes (`supported_modes: ["vid_gen"]` in its
    status): no flag tells it that a model makes video.
  - A video request holds `prompt`, `width`, `height`, `video_frames`, `fps`, `seed`, an
    optional `init_image`, the first frame as a data URI, and `output_format`: left out, an AVI
    in MJPEG (3.8 MB); `mp4`, H.264 (1.1 MB); `webm`, VP9 (1.1 MB), the last two encoded by
    `ffmpeg`, the one `SD_FFMPEG_PATH` names or else the first on the gateway's `PATH`. A request's `sample_params` override the steps, guidance and
    schedule of the command line.
  - `model` in a job's body chooses a recipe of the server's catalog, kept empty: 400
    `invalid_model_config`.
  - **`?wait=true`, by a patch of ai-ctl's**, `wait-for-job.patch`: the submission answers once
    its job has ended, 200 with the job as `GET /sdcpp/v1/jobs/<id>` gives it, a failed
    generation included, to read in its `status`; a client that leaves cancels its job. The
    reason is llama-swap's (Behind llama-swap, below).
  - **DGL jobs.** `POST /sdcpp/v1/dgl/jobs` runs a script of the project's own language over
    the loaded model. Read in the server's source, then probed: a script reads by their path
    the images, sounds, videos, `.npy` tensors and media metadata the user can read, an image
    outside the model's directory coming back, a text file refused as an image and as a tensor;
    a sound or a video is read by `ffmpeg`, as an encoded clip is written, the file piped whole
    to its demuxers, held to its format and protocol whitelists. A script writes only under
    `--output-dir`, by default `output` in the gateway's directory; it loads only the model's
    own files, and downloads none, `--autodl` being off. `POST /sdcpp/v1/dgl/script` saves a
    script, any text under a name ending in `.dgl`, its folders created, under `--dgl-dir`, by
    default `dgl` in the gateway's directory, and replaces one only when the request's
    `previous_source` is the text on disk, 409 otherwise; `GET` reads it back.
    `POST /sdcpp/v1/media/upload?name=<file>` saves an image, a video or a sound of up to
    256 MiB, its content matching its extension, under `input/web-uploads/` in the gateway's
    directory, named after the file and its content's hash. No bound is set on their number,
    and ai-ctl removes none (`examples/server/routes_dgl.cpp` and `routes_media.cpp` at
    `master-1278`, probed on 2026-12-21).
  - **`?wait=true` holds two of the three submissions**, `img_gen` and `vid_gen`: a DGL job
    answers 202 at once, with or without it, so that llama-swap does not see it run, and
    another client's request or the model's `ttl` may stop its server in the middle (Behind
    llama-swap, below).
- **The OpenAI route.** `POST /v1/images/generations` reads `prompt`, `n`, `size` (`WxH`),
  `output_format` (`png` by default) and `output_compression`. It ignores `model` and
  `response_format`, and always answers `data[].b64_json`. Steps, CFG and the sampler come from
  the server's command line.
- **The sdapi route.** `POST /sdapi/v1/txt2img` takes `width`, `height` and `steps` from the
  request (512², 8 steps: 3.2 s), and answers `images`, `info` and `parameters`.
- **Arguments inside the prompt.** A prompt may embed
  `<sd_cpp_extra_args>{…}</sd_cpp_extra_args>`, JSON read by
  `SDGenerationParams::from_json_str` (`examples/common/common.cpp`). It sets `width`, `height`
  and `batch_count` with no bound, and `ad_model`, a model path on the host.
- **Readiness.** `GET /` answers 200 without the key once the server listens, after its weights
  since `master-1277` (above); at `master-1203` it listened at once, no weight read. Up to `master-1098` the context was built before
  `listen`, so nothing answered while it loaded; then `GET /v1/models` answered 200
  `{"data":[{"id":"sd-cpp-local",…}]}`. SIGTERM ends it with 143: it installs no handler.
- **A port it cannot bind ends it with 1** since `master-1213` (#2540, the Unix socket): `main.cpp`
  binds with `bind_to_port`, then listens with `listen_after_bind`, and a failed bind logs
  `failed to listen on: <address>` and returns 1 (`examples/server/main.cpp:396-426` at
  `master-1257-9496c7b`). Until `master-1203` it logged "listening on" before `svr.listen` and
  returned 0 on its failure (2026-10-21), which ai-ctl's `listen-failure.patch` turned into 1,
  the patch taken out of the recipe on 2026-12-18 (Decisions).
  - The vendored cpp-httplib sets `SO_REUSEPORT` in place of `SO_REUSEADDR` on Linux, as
    whisper.cpp's does, so the server cannot bind a port where another process's
    connection is in TIME-WAIT, for up to 60 s. Reproduced with `python3 -m http.server` on the
    port, stopped after one request: `sd-server` exited 0, and started again once the TIME-WAIT
    expired, it was ready. llama-server replaces its cpp-httplib's options with `SO_REUSEADDR`,
    `SO_REUSEPORT` only under `--reuse-port`. It still does at `master-1257-9496c7b`
    (`thirdparty/httplib.h:2303`), the server setting no socket option.
  - A server binds a port a server of its own kind still listens on (2026-10-28,
    `master-1017-be48649`): both listen, and the kernel shares the connections between them.
  - Decided: ai-ctl binds it with `SO_REUSEADDR` alone, as llama-server, by a patch of its own,
    `reuse-address.patch` (§3; the user, 2026-10-28), set before `bind_to_port` since
    `master-1213`. Probed on 2026-12-18 on `master-1257-9496c7b` as ai-ctl built it, Anima Turbo
    loaded: a second `sd-server` on the first's port exited 1 with
    `[E] failed to listen on: http://127.0.0.1:18977`, and one started on a port in TIME-WAIT after
    `python3 -m http.server` answered within 2 s.
- **Behind llama-swap.** Each model runs as
  `sd-server --listen-ip 127.0.0.1 --listen-port ${PORT} --eager-load --api-key-file <key file>
  <files> <defaults>`, with a `checkEndpoint` on `/`, the route that needs neither the key nor
  a model loaded (§3). The four probes below are of 2026-10-20; the video's, of 2026-12-07 on
  llama-swap v277, and a clip asked the same way through v280 came whole on 2026-12-09.
  - `POST /v1/images/generations` with `model: qwen-image-2.1` answered 200 in 41.1 s, the load
    included, then 36.7 s.
  - Then `model: flux-3-image-klein` answered in 16.9 s: llama-swap stopped Qwen-Image, loaded
    FLUX and made one image, and `GET /running` listed FLUX alone.
  - `POST /sdapi/v1/txt2img` with `model` in the body is routed.
  - `GET /sdapi/v1/sd-models` gets llama-swap's 404, with or without `?model=`, and
    `/upstream/<model>/…` reaches any path.
  - **A video is asked by `POST /upstream/<model>/sdcpp/v1/vid_gen?wait=true`.** llama-swap has
    no video route that reads the model from the body: `POST /sdcpp/v1/vid_gen`, `/v1/videos`
    and `/v1/videos/generations` get its 404, and its releases up to v285 add none. By
    `/upstream/<model>/…` the submission answers 202 in 0.04 s once the server runs, its
    `poll_url` lacking the `/upstream/<model>` a client must put back.
  - **llama-swap does not see a job run**: it counts the requests in flight, and a job has none
    between two polls. With the sampling started, another client's image request stopped the
    video's server at once, the job lost; the next poll then started the video model again,
    evicting the image model, to answer 404 `job not found`. A job nobody polled under a `ttl`
    of 10 s was stopped the same way. An image asked by `/v1/images/generations` has no such
    fault, its request staying open. With `?wait=true` the request stays open too: an image
    asked by another client 8 s into a clip waited, the clip whole in 42.4 s and the image
    after it; a clip under a `ttl` of 10 s came whole; a request held for a whole LingBot-Video
    clip, 811 s, got its answer; a client gone after 45 s of a 361-frame clip had its job
    cancelled, the next clip answered in 4.5 s.
  - **A server that dies during a clip**, LTX-2.5 at 361 frames killed 40 s in: the held request
    got a 502 with an empty body at once, and so did one sent right after it; a request some
    50 s later started the server again.
  - **A poll never starts a model.** ai-ctl writes llama-swap's `upstream.ignorePaths` on
    `^/sdcpp/v1/jobs/` when the inventory holds an `sd-server` model: the poll of a job whose
    server was stopped answers 409, no model started.
  - **The origin.** llama-swap forwards the client's `Host`, and the server answers 403
    `Request origin is not allowed` to a request whose `Host` is neither `localhost`, its listen
    address nor an IP address, `host.containers.internal:8080` or `laptop.lan:8080` for one;
    `localhost`, `127.0.0.1` and `10.0.2.2`, the address OpenWebUI's container reaches the gateway
    by, pass. A client that reaches the gateway by a host name, with `expose = true` or from a
    container, needs that origin in the `sd-server` models' flags, `cors-origins =
    "http://<name>:<port>"` under `[defaults.sd-server]`: its requests then pass, and the server
    answers that origin's pages with CORS and credentials, so that a page of that origin that holds
    the key reads the images. Probed on 2026-12-09 through the gateway on `127.0.0.1:8089`, with
    `Host: laptop.lan:8089`: 200 with `cors-origins = "http://laptop.lan:8089"`, 403 without it
    and for `other.lan:8089`.

---

## 3. The Key

- **The server guards itself** since `master-1131` (2026-11-25, #2367), by `--api-key`, or `--api-key-file`,
  a file of keys, one a line. Every route needs the key, as `Authorization: Bearer` or
  `X-Api-Key`, but `GET /` and the `OPTIONS` preflight, answered 204; since `master-1133`, a
  request from a foreign origin gets 403 before the key is asked, and no
  `Access-Control-*` header goes to an origin `--cors-origins` does not name.
- **ai-ctl gives it the gateway's key file**, `--api-key-file` with the file `ai-ctl up` keeps
  the key in ([security.md §3](../security.md#3-the-api-key)), and reserves the flags `api-key`
  and `api-key-file`. No patch carries the key, and the command line shows a path, never the
  key. llama-swap checks `GET /`.
- **The key is read when a model starts**, where every other backend holds the key the gateway
  was started with: a model of `sd-server` started after the key file changed takes the new
  key, the gateway keeping the old one until `ai-ctl down` and `ai-ctl up`. Probed on
  2026-12-07, the file changed under a running gateway: Anima Turbo, started after it,
  answered 401 to the gateway's key, and llama-swap 401 to the new one; the file put back and
  the model started again, 200.
- **Probed on 2026-12-07** on the server ai-ctl built, on the backend's port of each of five
  models served through the gateway: `GET /` answers 200 without the key; `GET /v1/models` and
  a `POST /sdcpp/v1/dgl/jobs` 401 without it, the first 200 with it; a `POST` with the key from
  `Origin: https://attacker.example` 403.
- **Up to `master-1098`** the sources held no key, and a pre-routing handler echoed the
  request's `Origin` with `Access-Control-Allow-Credentials: true`: any page could generate
  images on the GPU and read them. ai-ctl's builds of those releases carried a patch of its
  own, `api-key.patch`, which the release's own key replaced (Decisions).

---

## 4. OpenWebUI

These facts come from the OpenWebUI image installed on this machine, version 0.12.3
(`backend/open_webui/routers/images.py`). How to set OpenWebUI is in
[openwebui.md §7](../openwebui.md#7-images).

- **What it sends.** With image engine `openai`, OpenWebUI sends `POST {base}/images/generations`
  with the key as a bearer token. The JSON holds `model`, `prompt`, `n`, `size` (`512x512` by
  default) and `response_format: "b64_json"`, unless the model matches `^gpt-image`.
- **What it reads.** It reads `data[].b64_json`, or `data[].url`. Its model list is a fixed list
  of OpenAI's models, so the model is typed by hand.
- **The fit.** sd-server always answers `data[].b64_json`, which OpenWebUI reads. The size is
  OpenWebUI's setting, unless the chat model gives its image tool one of its own
  (`routers/images.py:614–618`, `:913–917`), and the steps come from the server's command line.

---

## 5. What Each Model Meets

What stable-diffusion.cpp met with each model this machine measured, served
([models.md](models.md)) or set aside ([models-set-aside.md](models-set-aside.md),
[first-three-models.md](first-three-models.md)): the release it was seen at, and the project's issue
that reports it, None where this machine knows of none. A fault probed again at
`master-1278-f5917dd`, the build ai-ctl serves, says so; the others were not.

| Model | What it meets | Seen at | Upstream |
|---|---|---|---|
| Z-Image Turbo | Its publisher's attention weights, in three parts, are not loaded: `invalid tensor part`, the loader reading the first part alone (`ZImageConfig::detect_from_weights`) | `master-1196`, 2026-12-06 | None; ai-ctl's `z-image-parts.patch` (§1, Decisions) |
| Z-Image Turbo | A reference sent to `POST /v1/images/edits` ends its server at the first step, `z_image.hpp:871: GGML_ASSERT(txt->ne[1] + img->ne[1] == pe->ne[3])`, with a core dump of 10.2 GB; llama-swap answers 502 and starts it again at the next request | `master-1203`, 2026-12-10; again at `master-1278`, 2026-12-21 | None |
| The families without an edit | Nothing refuses a reference at the route: Z-Image L2P answers 500 `diffusion compute failed`, Krea 2 Turbo 500 `this text encoder accepts at most 0 media images`, Anima Turbo a mosaic of the photograph's colours, HiDream-O1-Image Dev, Iris-3B Turbo, ERNIE-Image Turbo, MOSS-Image SFT and SenseNova U1.5 an image that ignores it | `master-1203`, 2026-12-10 | None; their entries declare `image_input = false` |
| HiDream-O1-Image Dev | Its edit ignores the reference, the native path dropping it, with the entry's sampler as with Euler and its publisher's noise for editing | `master-1203`, 2026-12-07 | None |
| FLUX.3 Image Klein, Qwen-Image 2.1 Turbo | A mask sent to `POST /v1/images/edits` answers 500 at once, `mask_image requires init_image`: the route sends its images as references | `master-1203`, 2026-12-10 | #2603, in `master-1235`, sends a masked edit's first image as its `init_image`; not measured |
| SenseNova U1.5 | It aborts at its first step, `GGML_ASSERT` in `conv2d.cu`: its convolutions stay in BF16, which CUDA's direct convolution, the `auto` choice, does not take | `master-1196`, 2026-12-06 | None; its entry sets `conv-direct = "auto,diffusion=off"` |
| MiniMax-H3 FL2VA, HyperFlow H3 Flash FL2VA | At 1920×1088 and 124 frames, the fewest HyperFlow takes, the server dies as sampling begins, `CUDA error: an illegal memory access` in `ggml_backend_cuda_synchronize`, which the kernel logs as Xid 31, a write to an unmapped address. The clip's length decides it: at one step, 90 and 107 frames answer 200. With `--flash-attn off`, 124 frames abort on `ggml.c:7251: GGML_ASSERT(cgraph->n_nodes < cgraph->size)` | `master-1203`, 2026-12-06; HyperFlow again at `master-1278`, 2026-12-21 | None, #2225 being a split across GPUs; the family's largest size here 1280×736 |
| LTX-2.5 distilled | It lost the prompt from about 25 frames on, where Lightricks' pipeline follows it on the same grid; gone at `master-1278`, two briefs followed at 121 frames, 2026-12-21 | `master-1203`, 2026-12-06 | #2220, fixed by #2594 in `master-1234` |
| LTX-2.5 distilled | At 1920×1088 the VAE's decode asks 38,760 MiB in one buffer, is retried in temporal tiles and ends the server without a line | `master-1203`, 2026-12-06 | None; its largest size here 1280×736 |
| LingBot-Video Dense | The still of an image-to-video job no longer reaches the text encoder since #2396, the move to DGL of 2026-11-22, the model's page still saying it does; a request passes it by `prompt_images` and `<image:…>` | `master-1203`, 2026-12-07; again at `master-1278`, 2026-12-21, the still's job taking the text encoding cached for the same prompt without it | None |
| Fibo 2.0 Dev | A reference is refused from 2048×2048 on, "Reference images exceed the 4096-token context", where `master-1098` served it | `master-1203`, 2026-12-07 | #2623, fixed by #2627 in `master-1253`; not measured |
| ERNIE-Image Turbo | Its publisher's text encoder, its tensors named `language_model.model.…`, is not loaded | `master-1203`, 2026-12-09 | None; a third party's repackaging ([models.md](models.md#2026-12-09--ernie-image-turbo-is-served-on-baidus-text-encoder-as-aratako-repackages-it)) |
| Z-Image, ERNIE-Image | Their pages under `docs/` link Qwen3-4B-Instruct-2507 and Ministral-3-3B-Instruct-2512, where their publishers' encoders are Qwen3-4B and Ministral-3-3B-Base-2512; on the Instruct model ERNIE-Image Turbo's image lacked the laptop its prompt asked for | `master-1203`, 2026-12-07 | None |
| Qwen-Image 2.1 | The guidance of 6.0 and the 20 steps of `docs/qwen_image_2.1.md` make a dark prompt's image near black | `master-1203`, 2026-12-06 | None |

---

## Decisions

### 2026-12-18 — sd-server's failed bind is its own; ai-ctl patches its bind alone

The user's word in phase 3 of the roadmap `image-video-models`, on adding Ideogram 4.6 dev to the
bench: ai-ctl's recipe changed so as to build the releases that serve it, the bench's night run on
the working tree's binary and the release waiting for the inventory's task (that phase's report).
The recipe drops `listen-failure.patch` and applies `reuse-address.patch` before `bind_to_port`
(§1, §2).

- Set aside: keeping `listen-failure.patch`, rebased, which would patch what `sd-server` does
  itself since `master-1213`; releasing 0.4.2 before the bench's night; leaving Ideogram 4.6 dev out
  until a later update.
- Facts: `ai-ctl build stable-diffusion.cpp --ref master-1257-9496c7b` stopped on 2026-12-18,
  `listen-failure.patch` not applying, `reuse-address.patch` failing on that patch's context alone
  (`git apply --check` at `master-1218-1f84309` and `master-1257-9496c7b`); the server's failed bind
  returns 1 at `master-1257-9496c7b`; the probes of §2 on the build the new recipe made.
- Revisit: when `sd-server` sets its own socket options, which would end `reuse-address.patch`.

### 2026-12-07 — sd-server takes the key from ai-ctl's file, by its own `--api-key-file`

The session's call in phase 2 of the roadmap `image-video-models`, on moving the build to
`master-1203-da1c031`: no patch carries the key (§3).

- Set aside: a patch reading `LLAMA_API_KEY`, as the two speech servers have, a patch to carry at
  each release; `--api-key`, which shows the key on the command line.
- Facts: since `master-1131`, `sd-server` requires the key by its own option, and since
  `master-1133` answers 403 to a foreign origin (§3, probed on 2026-12-07). It costs an exception to
  [security.md §3](../security.md#3-the-api-key): a model started after the key file changed
  takes the new key while the gateway keeps the old one until `down` and `up`.
- Revisit: when the key's file changes form, or `sd-server` reads its key from its environment.

### 2026-12-07 — Z-Image's attention weights are loaded in three parts, by a patch of ai-ctl's

The session's call in phase 1 of the roadmap `image-video-models`, on 2026-12-06, carried into
ai-ctl's recipe in its phase 2 as `z-image-parts.patch` (§1): sd.cpp's loader sums the three parts
of a Z-Image `qkv` weight, as diffusers' `to_q`, `to_k` and `to_v` give it, where it read the first
part alone. Without it, Z-Image Turbo, converted by sd-cli from its publisher's diffusers shards
([models.md §3](models.md#3-downloads)), does not load: `invalid tensor part`, the loader finding
1 key-value head for 30 (`ZImageConfig::detect_from_weights`). With it, the model made its image in
10.3 s, its load included.

- Set aside: Z-Image Turbo left out until a release loads its publisher's weights, a model phase 1
  kept.
- Facts: no release up to `master-1203-da1c031` sums the parts, and no issue of the project's was
  open on it on 2026-12-06; the patch applies to `master-1204-682da3a` (2026-12-07).
- Revisit: at each move of the build to a newer release, whose notes are read for a loader that
  takes the three parts; the patch is then removed.

### 2026-12-07 — A video is asked by one request that waits for it

The session's call in phase 2 of the roadmap `image-video-models`, put to the user with the note
to ai-task: `POST /upstream/<model>/sdcpp/v1/vid_gen?wait=true`, by ai-ctl's
`wait-for-job.patch`, with `upstream.ignorePaths` written for the jobs' routes (§2). It is the one
form where llama-swap sees the model busy, from the queue to the result.

- Set aside: the polled job as it is, a clip of up to 13 minutes lost to any other client's
  request; a wait on the job's own route, the job unguarded between the submission's answer and
  the wait, which a request already queued takes.
- Facts: the probes of 2026-12-07 through llama-swap v277 (§2).
- Revisit: when llama-swap counts a job as a request in flight, or sd-server's API waits natively.

## Sources

- Phase 0 of the `audio-image-backends` roadmap, whose report records each command, probe and
  measure, with its output; Fibo 2.0 Dev's, in phase 2's report, under 2026-10-29.
- stable-diffusion.cpp at `master-1024-77b72a2`: `docs/fibo2.md`, `docs/edit.md`; its pull
  requests #2180, #2215 and #2216, read on 2026-10-29.
- Fibo 2.0 Dev's model card, `briaai/Fibo-2.0-dev` at `72415bd0`: the architecture, the licence,
  the settings and the negative prompt.
- stable-diffusion.cpp at `master-975-95b3090`: `CMakeLists.txt`, `.gitmodules`,
  `examples/server/main.cpp`, `examples/server/routes_openai.cpp`, `examples/common/common.cpp`,
  `src/name_conversion.cpp`, `docs/flux3.md` and `docs/qwen_image_2.1.md`; and the main branch at
  `0518b34`, fetched on 2026-10-20, for the key.
- The captures of [tests/fixtures/README.md](../../tests/fixtures/README.md), "Audio and Image
  Servers".
- The Hugging Face API, `/api/models/<repo>` and `POST /api/models/<repo>/paths-info/<commit>`,
  read on 2026-10-20 and 2026-10-29, with the token for the gated repositories.
- OpenWebUI 0.12.3, read in its image (digest `sha256:4860ba00…`).

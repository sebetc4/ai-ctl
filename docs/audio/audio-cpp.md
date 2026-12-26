# Audio: audio.cpp

audio.cpp's `audiocpp_server` serves text-to-speech, voice cloning and speech-to-text on the GPU,
among the many model families of its engine, on every card ai-ctl supports. It reads its own GGUF
packages or a publisher's safetensors. ai-ctl builds it, `ai-ctl build audio.cpp`, and the gateway
serves the inventory's `audiocpp_server` models with it. This document says how it builds, runs,
gets ready and answers, what guards it, and what its models ask. What it says of audio.cpp is read
at `v0.9.9`, with ai-ctl's patch applied.

---

## 1. The Project

- **Repository.** `https://github.com/0xShug0/audio.cpp.git`, Apache-2.0, "Copyright 2026 ShugoAI
  LLC". Its README counts 185 families of audio models.
- **Releases.** The releases are the tags `vX.Y.Z`, beside suffixed tags
  (`v0.9.2-drama3-base-small`), older `release-0.N` tags and test tags. A strict `vX.Y.Z` pattern
  picks the plain releases.

---

## 2. Build

- **Sources.** ggml is vendored. One submodule, `external/audio.cpp-server-frontends`, holds
  optional listeners and codecs: the server builds without it, and the recipe fetches none.
- **Options.** The builder's own ([whisper-cpp.md §1](whisper-cpp.md#1-build)), plus
  `ENGINE_ENABLE_CUDA=ON` and `ENGINE_ENABLE_NATIVE_CPU=ON`, from which the project sets ggml's own,
  and `AUDIOCPP_DEPLOYMENT_BUILD=ON`, which compiles every `model_specs/*.json` into the binary.
  Without it the server looks for a family's spec beside the model and from its working directory
  upward, and a model started from the gateway's directory finds none. A GGUF carries its spec
  inside either way.
- **The binary** is the target `audiocpp_server`, `bin/audiocpp_server`.
- **Version and devices.** `--version` prints `audio.cpp dev`, `dev` on a release's tag too, then
  the commit and its date, the build's type, compiler and platform, and its backends;
  `--list-devices` prints `available_devices=<N>`, then a line a device, `CUDA:0 "<name>" [GPU]`.
  Neither needs the key: the recipe's smoke test runs them.

---

## 3. Serving

- **Configuration.** The models come from a JSON file, `--config <server.json>`, whose entry
  `--model`, `--family`, `--task`, `--mode` and `--session-option` would write over on the command
  line, `--model-id` naming the entry, as would the seven `--moe-*` flags, each of which is one
  session option, `--moe-policy` being `moe_policy` (`app/cli/args.cpp`). ai-ctl writes
  `lazy_load: false`, `ui: false`, `voice_dir` when the model has voices, and one model with its
  `id`, `family`, `path` (a GGUF, or a directory of safetensors), and its `task`, `mode` and
  `session_options` when the inventory gives them; the server takes `task` for `tts` and `mode`
  for `offline` otherwise. `--host` and `--port` override the file.
- **Options of note.**
  - `--max-loaded-models` keeps at most that many models resident, and `--idle-unload-ms` unloads
    them after a quiet spell, the next request loading them again; ai-ctl gives each server one
    model, which llama-swap stops, and the inventory refuses `idle-unload-ms`.
  - `--min-free-memory-mb` refuses a load that would leave less free memory.
  - `--busy-timeout-ms`, 300000 by default: a request that finds the model busy for that long gets
    a 503; the one running is not cut.
  - `--cors-origins` is off by default.
  - `--no-ui` turns the web UI off, and `--voice-dir` sets the voice library, over the file's
    `voice_dir`.
- **Model ids.** A request's `model` reaches the server unchanged, so a model's id in llama-swap
  equals its id in this file, which ai-ctl writes from the inventory. An unknown id answers 400,
  `unknown model id: <id>`.
- **Readiness.** A model that is not lazy loads before the server binds its port, so nothing
  answers during the load. Then `GET /health` answers 200, `{"status":"ok","backend":"cuda",
  "models":1,"ui":false,…}`. A port it cannot bind ends it with 1, after the load, and SIGTERM
  with 0. It binds with `SO_REUSEADDR`.
- **Routes this build serves**:
  - `GET /health`, `GET /openapi.json`, the API's description, and `GET /v1/models`, which
    answers each model's path on the host.
  - `POST /v1/audio/speech` takes JSON `model`, `input` and `voice`, and answers `audio/wav`. It
    also takes `language`, `seed`, the sampling options and `instructions`, and a `voice_ref`, a
    reference voice given as a path on the host, read as the server's user, or as base64 data of
    5 MiB at the most, with its transcript, `reference_text`, for a family that asks one.
  - `GET /v1/audio/voices?model=<id>` answers `{"voices":[…]}`, a list of strings: the files of
    the voice library and the model's own, not the presets a family embeds.
  - `POST /v1/audio/transcriptions` takes a multipart `file`, `model`, `language`, `prompt` and
    `stream`. A JSON body names the audio instead by `audio`, `audio_path` or `file`, a path on
    the host, read as the server's user.
  - `POST /v1/tasks/run`, `/v1/tasks/batch` and `/v1/tasks/stream`, the engine's own tasks, and
    `GET /v1/recipes` and `POST /v1/recipes/run`, its built-in recipes over several models.
  - Its live routes, `POST /v1/audio/speech/live`, `/v1/audio/transcriptions/live` and
    `/v1/audio/transcriptions/live/details`, and `POST /v1/audio/transcriptions/details`,
    `/v1/batches/transcriptions` and `/v1/audio/alignments`.
  - `/v1/tasks/unload_models` and `/v1/tasks/unload_all_models`, which empty the server of its
    model: llama-swap (v285), which follows the server's process, still counts it as running,
    and the next request loads it again.
- **Routes it refuses.** `/v1/models/load` and `/unload` answer 403, the build holding no model
  manager; `/v1/ui/upload` and `/v1/ui/path-status` answer 403 with the UI off, as ai-ctl runs it.
- **Transcription takes WAV only, judged by the upload's file name**: a name with another
  extension than `.wav` gets 400, `only WAV audio uploads are currently supported for
  transcription; MP3 support is planned`, and a name with none is read as WAV. A transcription
  request may also name a WAV path on the host.
- **Voices.** A request's `voice` names, in this order, a preset the model's configuration
  declares, `<voice_dir>/<voice>.wav` of the server's voice library, then a preset of the family,
  such as Voxtral's. A library voice's transcript is the line `<voice>|<transcript>` of
  `<voice_dir>/prompt_text`, for a family that takes one. The inventory's `voices` gives the
  library, a directory under the models'.
- **Behind llama-swap.** Each model runs as
  `audiocpp_server --config <file> --no-ui --host 127.0.0.1 --port ${PORT}`, with
  `checkEndpoint: /health`; the file is the one `up` writes for the model. The inventory refuses
  the flags `config`, `model`, `model-id`, `family`, `task`, `mode`, `session-option`,
  `moe-policy`, `moe-cpu-share`, `moe-disk-experts`, `moe-pin-experts`, `moe-expert-cache-size`,
  `moe-disk-expert-read-threads`, `moe-cpu-expert-layers`, `voice-dir`, `host`, `port`, `no-ui`,
  `ui`, `ui-management` and `idle-unload-ms`: a session option is the entry's own, in
  `[models.session_options]`. A flag that is none of the long
  options the server reads of its command line at `v0.9.9` is not refused: `doctor` and `up` warn
  of it ([commands.md](../commands.md#doctor)). The gateway routes
  `/v1/audio/speech`, `/v1/audio/transcriptions` and `/v1/audio/voices?model=<id>` by their model,
  forwards `POST /audioapi/v1/tasks/run` as `/v1/tasks/run`, and reaches any other route by
  `/upstream/<model>/…` ([gpu/llama-swap.md](../gpu/llama-swap.md#what-llama-swap-offers)).

---

## 4. The Key

- **No route checks an `Authorization` header** in audio.cpp itself, and a JSON body is parsed
  whatever its `Content-Type`: a `POST` with `Content-Type: text/plain`, which a web page sends
  without a preflight, is executed. Unpatched, a page can run a synthesis on the GPU or unload the
  model, without reading the answer.
- **A patch of ai-ctl's own** makes the server require the key, as for whisper.cpp
  ([whisper-cpp.md §3](whisper-cpp.md#3-the-key)). ai-ctl's recipe applies it to every build:
  `src/domain/patches/audio.cpp/api-key.patch`.
- **What it changes** (`app/server/request_dispatch.h`, `app/server/main.cpp`):
  - the server refuses to start, before its models load, when `LLAMA_API_KEY` is empty;
  - the check sits at the top of the dispatch both its runtimes share: `GET /health` is exempt,
    and every other request, an `OPTIONS` preflight, a `text/plain` `POST` and the unload routes
    included, gets 401 unless its `Authorization` is `Bearer <key>` or its `X-Api-Key` is the key;
  - a 401 carries no `Access-Control-*` header;
  - the body is read before the dispatch, so a request without the key is refused only once its
    body is received, within the server's `max_request_body_bytes`, 2 GiB by default; a live
    route's chunked body is read by the route, so its 401 comes before the body.

  Behind llama-swap, with `env: ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]`, the health check
  passes without a key, and a speech and the voice list answer 200 with it.

---

## 5. Models

A model's files are its publisher's when audio.cpp reads their format, failing that the project's
own GGUF conversions in `audio-cpp/audio.cpp-gguf`, each checked as
[models.md §3](../models.md#3-check-its-files) says. An entry names its `family`, which the server
does not tell from the files, and its `task`. Four families among those v0.9.9 runs, as examples:

- **Qwen3-TTS** (`qwen3_tts`) reads Qwen's own safetensors, the eight files of audio.cpp's package
  `qwen3_tts_1_7b_base_safetensors`. This variant, Base, clones a voice: a request without a
  reference fails with 500, `Qwen3 base TTS requires voice clone reference audio`, and one without
  the reference's transcript with `Qwen3 voice clone ICL mode requires reference text`, so a
  library voice needs its line of `prompt_text` (§3). The family's two others, CustomVoice and
  VoiceDesign, need no reference. The session option `qwen3_tts.weight_type`
  quantizes at load (`native`, `f32`, `f16`, `bf16`, `q8_0`): two entries over the same files
  serve two precisions. A request's `language` reaches the talker, `Auto` when
  the request gives none.
- **Qwen3-ASR** (`qwen3_asr`), speech to text, reads Qwen's safetensors or a GGUF, and detects the
  language when the request gives none.
- **Fish S2 Pro** (`fish_audio`) and **Voxtral** (`voxtral_tts`) each run from one GGUF of the
  project's, their spec embedded.
  - Fish clones a voice, and takes directions written in square brackets in the text, such as
    `[whispering]` or `[laughing]`, which its chunking keeps whole.
  - Voxtral's 20 voices are presets embedded in the GGUF (`voice_id`, default `casual_male`),
    which the voice list does not show. It speaks en, fr,
    es, de, it, pt, nl, ar and hi. With no `seed` in the request, the acoustic seed is random, so
    two runs of one sentence differ.

The inventory `init` installs gives Voxtral as its example, with its download at a commit and its
licence.

---

## 6. OpenWebUI

Read in OpenWebUI 0.13.0, in its audio router (Sources). Its speech-to-text requests are in
[whisper-cpp.md §5](whisper-cpp.md#5-openwebui). How to set OpenWebUI is in
[openwebui.md §6](../openwebui.md#6-text-to-speech).

- **Text-to-speech, engine `openai`.** OpenWebUI sends `POST {base}/audio/speech` with JSON
  `model` (the configured one), `voice`, `input` and the configured parameters, and the key as a
  bearer token. An answer that is not MP3, as audio.cpp's `audio/wav`, is transcoded to MP3 by
  pydub, unless pydub is bypassed ([whisper-cpp.md §5](whisper-cpp.md#5-openwebui)).
- **Model and voice lists.** The model list (`GET {base}/audio/models`, then `{base}/models`) and
  the voice list (`GET {base}/audio/voices`, without `?model=`) are requested without the key.
  Through the gateway, `{base}/audio/models`, which llama-swap has no route for, gets 404 and the
  two others 401, and OpenWebUI falls back to `tts-1`, `tts-1-hd` and OpenAI's
  six voices, so the model and the voice are typed by hand. audio.cpp's voice list is a list of
  strings, where OpenWebUI reads `voices[].id` and `voices[].name`.
- **Speech-to-text does not fit.** OpenWebUI converts a recording to MP3, a WAV included
  ([whisper-cpp.md §5](whisper-cpp.md#5-openwebui)), and audio.cpp's transcription takes WAV only
  (§3): a speech-to-text model of audio.cpp cannot serve OpenWebUI as the server stands;
  whisper-server can.

---

## Sources

- [audio.cpp](https://github.com/0xShug0/audio.cpp) at `v0.9.9`: [`app/server/`](https://github.com/0xShug0/audio.cpp/tree/v0.9.9/app/server), its server; [`app/cli/args.cpp`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/app/cli/args.cpp), the options it shares with the CLI; [`docs/gguf.md`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/docs/gguf.md); [`model_specs/`](https://github.com/0xShug0/audio.cpp/tree/v0.9.9/model_specs), a file a family; its guides of the families of §5, [`qwen3_tts.md`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/docs/models/qwen3_tts.md), [`qwen3_asr.md`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/docs/models/qwen3_asr.md), [`fish_audio.md`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/docs/models/fish_audio.md) and [`voxtral_tts.md`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/docs/models/voxtral_tts.md)
- [llama-swap](https://github.com/mostlygeek/llama-swap) at `v285`: [`internal/server/server.go`](https://github.com/mostlygeek/llama-swap/blob/v285/internal/server/server.go), its routes; [`internal/process/process_command.go`](https://github.com/mostlygeek/llama-swap/blob/v285/internal/process/process_command.go), the process it follows
- [OpenWebUI](https://github.com/open-webui/open-webui) at `v0.13.0`: [`backend/open_webui/routers/audio/__init__.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/routers/audio/__init__.py), its audio router

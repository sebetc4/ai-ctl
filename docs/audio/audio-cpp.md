# Audio: audio.cpp

audio.cpp's `audiocpp_server` serves text-to-speech, voice cloning and speech-to-text on the GPU,
among the many model families of its engine. It reads its own GGUF packages or a publisher's
safetensors. ai-ctl builds it, `ai-ctl build audio.cpp`, and the gateway serves the inventory's
`audiocpp_server` models with it. This document says how it builds, runs, gets ready and answers,
what guards it, and which models it serves. Every fact below was probed on this
machine on 2026-10-20 unless dated otherwise, at release `v0.9.2` (commit `0097d365`,
2026-10-15), with nvcc 13.4.92, g++ 16.2.1 and llama-swap v263. ai-ctl's build has been at
`v0.9.5` (commit `61c7838b`, 2026-11-14) since 2026-11-16, with nvcc 13.5.37.

---

## 1. The Project

- **Repository.** `https://github.com/0xShug0/audio.cpp.git`, a personal account. The repository
  was created on 2026-06-23 and is Apache-2.0, "Copyright 2026 ShugoAI LLC", which GitHub reports
  as NOASSERTION.
- **Releases.** 28 tags. The releases are `vX.Y.Z`, beside suffixed tags
  (`v0.9.2-drama3-base-small`, `v0.8.2-audio8-perf-hotfix`), older `release-0.N` tags and test
  tags. A strict `vX.Y.Z` pattern picks the plain releases.

---

## 2. Build

- **Sources.** ggml is vendored in `external/ggml` (version 0.12.0). The one submodule,
  `external/audio.cpp-server-frontends`, is declared with an SSH URL (`git@github.com:`), so it
  cannot be fetched without an SSH key. It holds optional modules (MP3 and FLAC decoding, an
  HTTPS listener), and the server builds without it.
- **CUDA.** CUDA is `ENGINE_ENABLE_CUDA` and native CPU code `ENGINE_ENABLE_NATIVE_CPU`.
  `CMakeLists.txt` sets `GGML_CUDA` and `GGML_NATIVE` from them with `FORCE`, yet a `GGML_CUDA`
  given on the command line becomes `ENGINE_ENABLE_CUDA`'s default (lines 60–89). Configured with
  the builder's options for llama.cpp alone, the cache holds `ENGINE_ENABLE_CUDA=ON`,
  `GGML_CUDA=ON` and `GGML_NATIVE=ON`, and the log says "Including CUDA backend".
- **`AUDIOCPP_DEPLOYMENT_BUILD=ON`** compiles every `model_specs/*.json` of the built commit into
  the binary (`CMakeLists.txt:16–40`, `docs/gguf.md`).
  - Without it, a model from a safetensors package fails at start, exit 1: "model spec not found
    for family 'qwen3_tts' (provide --model-spec-override, embed it in the GGUF, enable
    AUDIOCPP_DEPLOYMENT_BUILD, or install model_specs/qwen3_tts.json)". The server looks for
    `model_specs/` from its working directory upward.
  - An audio.cpp GGUF carries its spec in `audiocpp.model_spec.*` metadata, and its config and
    tokenizer as embedded sidecars, so one GGUF is the whole model.
  - The probes gave each safetensors model a `model_spec_override`, the source tree's spec at
    `v0.9.2`. The deployment build, which ai-ctl's recipe makes, was probed on 2026-10-28 at
    `v0.9.3`: Qwen3-TTS from Qwen's safetensors, with no `model_spec_override`, started and spoke
    an English and a French sentence.
- **The build.** `cmake --build … --target audiocpp_server --parallel 24`: 1190 steps, 143 CUDA
  objects, 343 s.
  - Warnings come from libstdc++, sentencepiece's protobuf-lite and several model sessions, and
    CMake warns that `external/sentencepiece` asks for a CMake older than 3.10.
  - The binary is `bin/audiocpp_server`, 100.6 MB. Its 142 cubins are all `sm_120a`, with no PTX.
  - Besides the CUDA libraries whisper.cpp links, it links `libcufft.so.12`, for two CUDA
    objects of its own outside ggml (`istft_cuda_runtime.cu`, `torch_random_cuda_runtime.cu`).
  - At `v0.9.5` with nvcc 13.5.37 (2026-11-16), `ai-ctl build audio.cpp` compiled 1365 steps in
    7 min 33 s; `--version` prints `git: 61c7838b 2026-11-14`.
- **Version and devices.**
  - `--version` (exit 0) prints `audio.cpp dev`, then `git: 0097d36 2026-10-15`,
    `build: Release, gcc 16.2.1, Linux x86_64` and `backends: cpu,cuda`. It says "dev" on the
    release tag.
  - `--list-devices` (exit 0) prints ggml's CUDA banner on stderr. On stdout it prints
    `available_devices=2`, then one line per device: `CUDA:0 "NVIDIA GeForce RTX 5090 Laptop GPU"
    [GPU]` and `CPU:0 "…" [CPU]`.
  - Both are captured with `--help` in `tests/fixtures/`, as listed in its README.

---

## 3. Serving

- **Configuration.** The models come from a JSON file, `--config <server.json>`. Its keys are
  `host`, `port`, `backend`, `device`, `threads`, `lazy_load`, `max_loaded_models`, `ui`,
  `ui_management` and `voice_dir`, plus `models`. Each model has an `id`, a `family`, a `task`,
  a `mode`, a `path` (a GGUF, or a directory of safetensors), an optional
  `model_spec_override` and its `session_options`. `--host` and `--port` override the file.
  Without `--config`, `lazy_load` is forced on. `v0.9.5` adds `models_root`, the web UI's models
  folder, which ai-ctl does not write, the UI being off (`app/server/config.cpp`, read on
  2026-11-16).
- **Options of note.**
  - `--max-loaded-models` keeps at most that many models resident, and `--idle-unload-ms` unloads
    them after a quiet spell.
  - `--min-free-memory-mb` refuses a load that would leave less free memory.
  - `--busy-timeout-ms` answers 503 after a request has been busy for 300000 ms by default.
  - `--cors-origins` is off by default.
  - `--no-ui` turns the web UI off, and `--voice-dir` sets the voice library.
- **Model ids.** A request's `model` reaches the server unchanged, so a model's id in llama-swap
  must equal its id in this file. An unknown id answers 500 "unknown model id: …", a 500 for a
  client's error.
- **Readiness.** A model that is not lazy loads in `ServerState`'s constructor, before the server
  listens (`app/server/runtime.cpp:131`), so nothing answers during the load. Then `GET /health`
  answers 200
  `{"status":"ok","backend":"cuda","models":1,"ui":false,"ui_management":false}`. SIGTERM ends it
  with 0.
- **Routes this build serves** (`--help`, `app/server/request_dispatch.h`,
  `app/server/runtime.cpp`, `app/server/main.cpp:210–240`):
  - `GET /health`, and `GET /v1/models`, which answers each model's host path.
  - `POST /v1/audio/speech` takes JSON `model`, `input` and `voice`, and answers `audio/wav`. It
    also takes `language`, `seed`, the sampling options and `instructions`
    (`app/server/server_protocol.cpp:67–89`, read on 2026-10-23), and a `voice_ref` that names
    a reference voice by a path on the host, as a string or `{"type": "path", "path": …}`,
    read as the server's user (`:176–190`, v0.9.3, read on 2026-11-06).
  - `GET /v1/audio/voices?model=<id>` answers `{"voices":["jfk"]}`, a list of strings.
  - `POST /v1/audio/transcriptions` takes a multipart `file`, `model`, `language`, `prompt` and
    `stream`. A JSON body names the audio instead by `audio`, `audio_path` or `file`, a path on
    the host, read as the server's user (`:1279–1300`, v0.9.3, read on 2026-11-06).
  - `/v1/tasks/run`, `/v1/tasks/batch` and `/v1/tasks/stream`, and the live, batch and alignment
    routes `--help` lists.
- **Routes that are not served.** `--help` lists more than this build serves. The model
  management routes (`/v1/ui/models-root`, `/v1/ui/browse-directories`, install, delete) exist
  only with `AUDIOCPP_HAS_NATIVE_MODEL_MANAGER`, which is off. `/v1/models/load` and `/unload`
  answer 403 without `--ui-management`.
- **Routes open to any client, with no gate:**
  - `/v1/ui/upload` writes the request's file under the server's upload root whenever the UI is
    on, and the UI is on by default with a `--config`;
  - `/v1/ui/path-status`;
  - `/v1/tasks/unload_models` and `/v1/tasks/unload_all_models`.
- **Transcription takes WAV only, judged by the upload's file name**
  (`is_wav_upload_filename`, `app/server/server_protocol.cpp:694`). A WAV sent as `speech-fr.bin`
  got 400 "only WAV audio uploads are currently supported for transcription; MP3 support is
  planned". A transcription request may also name a WAV path on the host. Qwen3-ASR detects the
  language when the request gives none (French and English, probed on 2026-10-21).
- **Voices.** The voice library belongs to the server, not to a family
  (`app/server/server_protocol.cpp:339–375`). A request's `voice` names `<voice_dir>/<voice>.wav`.
  Its transcript is the line `<voice>|<transcript>` of `<voice_dir>/prompt_text`. A name with a
  path in it is refused. A family with embedded presets, such as Voxtral, takes their names
  instead.
- **Behind llama-swap.** Each configuration runs as
  `audiocpp_server --config <file> --no-ui --host 127.0.0.1 --port ${PORT}`, with
  `checkEndpoint: /health`. Probed with Qwen3-TTS; the routes belong to the server, the same for
  every family:
  - `POST /v1/audio/speech` took 4.50 s cold through the gateway, the load included, and a WAV
    came back;
  - `GET /v1/audio/voices?model=<id>` reaches the server;
  - `POST /audioapi/v1/tasks/run` is forwarded as `/v1/tasks/run`;
  - `POST /upstream/<model>/v1/tasks/unload_all_models` unloads the model while llama-swap still
    counts it as running, and the next request reloads it.

---

## 4. The Key

- **No route checks an `Authorization` header**, at `v0.9.2` nor at the head of the main branch
  fetched on 2026-10-20 (`c677d5e`). CORS is off by default: a preflight from
  `https://attacker.example` gets 404. But a JSON body is parsed whatever its `Content-Type`, so
  a `POST` with `Content-Type: text/plain`, which a page sends without preflight, is executed. A
  page can thus run a synthesis on the GPU or `unload_all_models`, without reading the answer.
- **A patch of ai-ctl's own** makes the server require the key, as for
  whisper.cpp ([whisper-cpp.md §3](whisper-cpp.md#3-the-key)).
  ai-ctl's recipe applies it to every build: `src/domain/patches/audio.cpp/api-key.patch`.
- **The prototype**, against `v0.9.2` (`app/server/request_dispatch.h`, `app/server/main.cpp`,
  +29):
  - the check sits at the top of `RequestDispatcher::handle`, which the legacy and the parallel
    runtimes share;
  - `GET /health` is exempt;
  - header names arrive lower-cased from the HTTP layer;
  - `main.cpp` throws before the models load when `LLAMA_API_KEY` is empty;
  - the body is read before the dispatch, so a request without the key is refused only once its
    body is received, within `max_request_body_bytes`.

  Checked on the server's port with a throwaway key:
  - without the key, `/health` answers 200;
  - without the key or with a wrong one, a `GET`, the speech `POST`, an `OPTIONS` preflight, a
    `text/plain` `POST` from `Origin: https://attacker.example`, `unload_all_models` and
    `/v1/audio/voices` all get 401;
  - with `Bearer` or `X-Api-Key`, the speech answers 200;
  - no `Access-Control-*` header reaches any origin.

  Behind llama-swap, with `env: ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]`, the health check
  passes without a key, and a speech and the voice list answer 200 with it.

---

## 5. Models

A model's files are its publisher's when
audio.cpp reads their format, failing that the project's own GGUF conversions in
`audio-cpp/audio.cpp-gguf`, each checked as [stack.md](../stack.md#where-models-come-from) says. The project's GGUF of Qwen3-TTS is therefore not used, since audio.cpp
reads Qwen's safetensors. Fish Audio publishes `fishaudio/s2-pro` as two safetensors shards and a
`codec.pth`, a pickle, under names audio.cpp's spec does not read. Mistral publishes Voxtral as
`consolidated.safetensors` with voices as `.pt` pickles. Both come from the project's GGUF.

- **Qwen3-TTS** is the eight files of audio.cpp's package `qwen3_tts_1_7b_base_safetensors`,
  exactly what Qwen publishes. It clones a voice, and a request without a reference fails with
  500 "Qwen3 base TTS requires voice clone reference audio". The session option
  `qwen3_tts.weight_type` quantizes at load (`native`, `f32`, `f16`, `bf16`, `q8_0`;
  `src/framework/model_spec/options.cpp:14`). Both `native` and `q8_0` are kept, as two entries
  over the same files. A request's `language` reaches the talker, `Auto` when the request gives
  none, and an `options.language` overrides it (`src/models/qwen3_tts/session.cpp:643–645`).
- **Fish S2 Pro and Voxtral** each run from one GGUF, with the spec embedded and no
  `model_spec_override`. Fish is kept at both precisions, Q8_0 and BF16; Voxtral in BF16 alone.
- **Fish S2 Pro's inline tags.** `model_specs/fish_audio.json` announces "inline prosody/emotion
  controls" without their syntax. The model card of `fishaudio/s2-pro` at `1de9996b` gives it:
  free-form descriptions in brackets, such as `[excited]`, `[emphasis]`, `[short pause]`,
  `[chuckle]` and `[delight]`. Sent with the request's `options.text_chunk_mode` `tag_aware`, so
  that no chunk cuts a tag, no tag was spoken as a word (2026-10-23).
- **Voxtral's 20 presets** are embedded in the GGUF (`model_specs/voxtral_tts.json`: `voice_id`,
  default `casual_male`; `fr_male` and `fr_female` among them). It speaks en, fr, es, de, it, pt,
  nl, ar and hi. With no `seed` in the request, the acoustic seed is random, so two runs of one
  sentence differ.

---

## 6. OpenWebUI

These facts come from the OpenWebUI image installed on this machine, version 0.12.3
(`backend/open_webui/routers/audio/__init__.py`). Its speech-to-text requests are in
[whisper-cpp.md §5](whisper-cpp.md#5-openwebui). How to set OpenWebUI is in
[openwebui.md §6](../openwebui.md#6-text-to-speech).

- **Text-to-speech, engine `openai`.** OpenWebUI sends `POST {base}/audio/speech` with JSON
  `model`, `voice`, `input` and the configured parameters, and the key as a bearer token. Any
  audio content type comes back and is transcoded to MP3.
- **Model and voice lists.** The model list (`GET {base}/audio/models`, then `{base}/models`) and
  the voice list (`GET {base}/audio/voices`, without `?model=`) are requested without the key.
  Through the gateway they get 401, and OpenWebUI falls back to `tts-1`, `tts-1-hd` and OpenAI's
  six voices, so the model and the voice are typed by hand. audio.cpp's voice list is a list of
  strings, where OpenWebUI reads `voices[].id` and `voices[].name`.
- **Speech-to-text does not fit.** OpenWebUI sends MP3 or WebM, and audio.cpp's transcription
  takes WAV only (§3). Qwen3-ASR cannot serve OpenWebUI as the server stands; whisper-server can.

---

## Sources

- Phase 0 of the `audio-image-backends` roadmap, whose report records each command, probe and
  measure, with its output.
- audio.cpp at `v0.9.2`: `CMakeLists.txt`, `docs/gguf.md`, `docs/model_licenses.md`,
  `model_specs/qwen3_tts.json`, `model_specs/fish_audio.json`, `model_specs/voxtral_tts.json`,
  `model_specs/qwen3_asr.json`, `app/server/main.cpp`, `app/server/request_dispatch.h`,
  `app/server/runtime.cpp`, `app/server/server_protocol.cpp` and
  `src/models/qwen3_tts/session.cpp`; and the main branch at `c677d5e`, fetched on 2026-10-20,
  for the key.
- The model card of `fishaudio/s2-pro` at `1de9996b`, for Fish's inline tags, read on
  2026-10-23.
- The captures of [tests/fixtures/README.md](../../tests/fixtures/README.md), "Audio and Image
  Servers".
- The Hugging Face API, `/api/models/<repo>` and `POST /api/models/<repo>/paths-info/<commit>`,
  read on 2026-10-20 and 2026-10-21, with each repository's model card for its licence.
- OpenWebUI 0.12.3, read in its image (digest `sha256:4860ba00…`).

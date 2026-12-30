# Speech-to-Text: whisper.cpp

whisper.cpp's `whisper-server` serves OpenAI's transcription endpoint from a ggml model on the GPU,
on every card ai-ctl supports. ai-ctl builds it, `ai-ctl build whisper.cpp`, and the gateway serves
the inventory's `whisper-server` models with it. This document says how it builds, runs, gets ready
and answers, what guards it, and which models it reads. What it says of whisper.cpp is read at
`v1.9.6`, with ai-ctl's two patches applied.

---

## 1. Build

- **Repository and releases.** `https://github.com/ggml-org/whisper.cpp.git`. Releases are the
  tags `vX.Y.Z`, ordered numerically: beside them sit `b<N>` tags, older forms (`1.0.3`,
  `0.0.6-1`), `-pre` tags and test tags, which a strict pattern leaves out.
- **Options.** The builder's own (`CMAKE_BUILD_TYPE=Release`, `GGML_CUDA=ON`, `GGML_NATIVE=ON`,
  `CMAKE_CUDA_ARCHITECTURES` at the card's architecture, `BUILD_SHARED_LIBS=OFF`, the compilers,
  and the two `RPATH` options of [toolchain.md §3](../toolchain.md#3-changing-the-cuda-version)),
  plus `WHISPER_BUILD_TESTS=OFF` and `WHISPER_BUILD_EXAMPLES=ON`. The server is the target
  `whisper-server` of `examples/server`, added under `WHISPER_BUILD_EXAMPLES`;
  `WHISPER_BUILD_SERVER` is declared but read nowhere. The binary is `bin/whisper-server`.
- **No `--version` and no device listing.** `--version` prints `error: unknown argument:
  --version` and the usage, then exits 0, so a smoke test on it passes for any binary that starts.
  ai-ctl's smoke test runs `--help`, which prints on stderr and exits 0, and looks for
  `--inference-path` in it.

---

## 2. Serving

- **Options.** `--host` (default `127.0.0.1`), `--port` (8080), `-m/--model`,
  `--inference-path` (`/inference`), `--request-path` (a prefix for its routes), `-l/--language`
  (`en`), `-t/--threads` (4, or the machine's threads when fewer), flash attention (on). `--public`
  serves a folder of static files at `/` (`examples/server/public`, relative to the working
  directory). `--convert` transcodes each upload to WAV by running `ffmpeg` through `system()` on a
  file in `--tmp-dir` (`.` by default, the gateway's directory). `ffmpeg` takes the upload with no
  format named and no whitelist: one written as an `ffconcat` list has it read a sound it names
  under that folder, and a DASH manifest one it names by its path, anywhere the user can read
  (ffmpeg 8.1.4); an upload it cannot convert stays in the folder. A client that converts its
  recording first ([§5](#5-openwebui)) needs none of it.
- **Routes** (`examples/server/server.cpp`):
  - `GET /` serves a page.
  - `POST <inference-path>` takes a multipart `file` and OpenAI's fields. It ignores the request's
    `model` and answers the `response_format` values `json`, `text`, `verbose_json`, `srt` and
    `vtt`, any other read as `json`. `verbose_json` turns on token timestamps, which make
    `whisper_full` wrap segments at 60 characters on a token boundary, so its `text` can cut a
    word; `json`, the default, which a request naming no `response_format` gets, as OpenWebUI's
    does, does not wrap.
  - `POST /load` takes a multipart `model`, a path on the host, and loads it in place of the
    current model. A file that fails to load makes the server exit 1.
  - `GET /health`.
- **Language.** A request without `language` takes the server's `-l`, `en` by default, and
  another language is then decoded as English. With `--language auto`, the language is detected
  for each request, and a request's `language` still wins. Detection can miss on a dictation of a
  few seconds: a client that knows the language sends it.

  ai-ctl gives `whisper-server` `--language auto` as a default of its own, which the kind's
  `[defaults.whisper-server]` and the model's flags override by their `language`, so that an
  inventory written by hand does not decode another language as English without a word.
- **Audio.** Without `--convert`, the upload is decoded in memory: WAV, MP3, FLAC and Ogg Vorbis.
  It decodes neither Opus nor WebM, a browser's recording: a client converts it first, as
  OpenWebUI does (§5).
- **Readiness.** The model loads before the server binds its port, so nothing answers during
  the load. Then `GET /health` answers 200 `{"status":"ok"}`. During a `/load` it is not ready,
  and its client gets a 404, the server's error handler rewriting the 503 it sets; a `/load` that
  names no file, or one that is not there, leaves it so until a `/load` succeeds.
- **Its errors.** That handler turns every status but 400, 401 and 500 into 404
  `File Not Found (<path>)`, and every 400's body into `Invalid request`: a client learns no more
  of a refused request.
- **Binding its port.** Its cpp-httplib sets `SO_REUSEPORT` in place of `SO_REUSEADDR`, where
  llama-server (v1.2.0) sets `SO_REUSEADDR` alone by default. Under `SO_REUSEPORT`, a second
  `whisper-server` binds a port the first still listens on, the kernel sharing the connections between them without a word, and the server
  cannot bind a port in TIME-WAIT, which another server just left: it exits 1, `couldn't bind to
  server socket`. ai-ctl binds it with `SO_REUSEADDR` alone, by a patch of its own,
  `reuse-address.patch`: a second server on the port exits 1 with that message, and a port in
  TIME-WAIT no longer stops it. The server also binds a unix socket when its host ends in `.sock`,
  which ai-ctl never gives it.
- **Stopping.** Once it listens, a first SIGTERM stops it cleanly, with 0.
- **Behind llama-swap.** Each model runs as
  `whisper-server --host 127.0.0.1 --port ${PORT} --inference-path /v1/audio/transcriptions --model <file>`,
  then its flags in alphabetical order, `--language auto` among them, with `checkEndpoint: /health`. The gateway (llama-swap v287) routes
  `POST /v1/audio/transcriptions` by the multipart form's `model` field. The inventory refuses the
  flags `host`, `port`, `model`, `inference-path` and `request-path`. A flag that is none of the
  long options the server's parser reads at `v1.9.6` is not refused: `doctor` and `up` warn of it
  ([commands.md](../commands.md#doctor)).

---

## 3. The Key

- **The server checks no key of its own.** No option or variable sets one, and every response
  carries `Access-Control-Allow-Origin: *`. Unpatched, any local process or web page can use the
  GPU through it, or `POST /load` a path on the host, and a file that fails to load ends the
  server.
- **A patch of ai-ctl's own**, as for audio.cpp's server
  ([audio-cpp.md §4](audio-cpp.md#4-the-key)); `sd-server` guards itself
  ([stable-diffusion-cpp.md §3](../image/stable-diffusion-cpp.md#3-the-key)). It makes the server
  require the key llama-swap's `env:` hands it, as
  [security.md §3](../security.md#3-the-api-key) says of every backend. ai-ctl's recipe applies it
  to every build: `src/domain/patches/whisper.cpp/api-key.patch`, then `reuse-address.patch` (§2).
- **What it changes** (`examples/server/server.cpp`):
  - the server reads `LLAMA_API_KEY` before the model loads and, without it, exits 1 with
    `error: LLAMA_API_KEY is not set`;
  - a pre-routing handler, which runs before the static files and every route, lets through
    `<request-path>/health`, and any request whose `Authorization` is `Bearer <key>` or whose
    `X-Api-Key` is the key; every other request, an `OPTIONS` preflight and `/load` included, gets
    401 with an OpenAI-style error;
  - the default CORS headers are gone, so no `Access-Control-*` header reaches any origin;
  - the error handler leaves 401 alone.

  Behind llama-swap, with `env: ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]`, the health check passes
  without a key and a transcription with the key answers 200.

---

## 4. Models

whisper.cpp reads its own ggml files, `ggml-<model>.bin`, which its
`models/download-ggml-model.sh` downloads from `ggerganov/whisper.cpp` on Hugging Face, the account
of whisper.cpp's author. A file is checked as [models.md §3](../models.md#3-check-its-files) says,
and against the SHA-1 whisper.cpp's `models/README.md` gives, here for two of the models it
lists, as examples:

| Model | Size | SHA-1 |
|---|---|---|
| `large-v3` | 2.9 GiB | `ad82bf6a9043ceed055076d0fd39f5f186ff8062` |
| `large-v3-turbo` | 1.5 GiB | `4af2b29d7ec73d781377bfd1758ca957a807e941` |

The inventory `init` installs gives `large-v3-turbo` as its example, with its download at a commit.
Each speech-to-text model is an entry of the inventory, and several may be served side by side
([gpu/llama-swap.md](../gpu/llama-swap.md#the-backends)); audio.cpp serves other speech-to-text
models ([audio-cpp.md §5](audio-cpp.md#5-models)).

---

## 5. OpenWebUI

Read in OpenWebUI 0.13.0, in its audio router and its recorder (Sources). How to set OpenWebUI is
in [openwebui.md §5](../openwebui.md#5-speech-to-text).

- **What it sends.** With speech-to-text engine `openai`, OpenWebUI sends
  `POST {base}/audio/transcriptions` with the key as `Authorization: Bearer`. The body is
  multipart by default, with `model` (the configured one), `language` when one is set, and `file`
  under its file name, and no `response_format`. A request that does not answer 200 is sent once
  more, without the language.
- **How it prepares the audio.** The browser records in the first format it supports of WebM,
  Ogg, MP4 and WAV, Opus in WebM first. A file whose codec's name, as ffprobe gives it, is not
  `flac`, `m4a`, `mp3`, `mp4`, `mpeg`, `wav` or `webm` is first converted to MP3 by pydub: a
  recording in WebM, whose codec is `opus`, is converted that way, and so is a WAV, whose codec
  is `pcm_s16le`. Over 20 MiB, the file is re-encoded to 16 kHz mono MP3 at 32 kb/s, and split
  when still over. With `BYPASS_PYDUB_PREPROCESSING` or `USE_SLIM_DOCKER` set to `true`, nothing
  is converted, and the recording goes out as the browser made it.
- **The fit.** `whisper-server` reads MP3, and no WebM (§2): leave pydub on. OpenWebUI sends no
  language unless one is set, so the server needs `--language auto` (§2), and a short dictation
  is surer with OpenWebUI's language set.

---

## Sources

- [whisper.cpp](https://github.com/ggml-org/whisper.cpp) at `v1.9.6`: [`examples/server/server.cpp`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/examples/server/server.cpp), [`examples/server/httplib.h`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/examples/server/httplib.h), its HTTP library, [`examples/common-whisper.cpp`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/examples/common-whisper.cpp), its audio decoders, [`models/README.md`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/models/README.md), [`models/download-ggml-model.sh`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/models/download-ggml-model.sh)
- [llama.cpp](https://github.com/ggml-org/llama.cpp) at `v1.2.0`: [`tools/server/server-http.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-http.cpp), its listener
- [llama-swap](https://github.com/mostlygeek/llama-swap) at `v287`: [`internal/server/server.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/server.go), its routes
- [OpenWebUI](https://github.com/open-webui/open-webui) at `v0.13.0`: [`backend/open_webui/routers/audio/__init__.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/routers/audio/__init__.py), its audio router; [`backend/open_webui/env.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/env.py); [`src/lib/components/chat/MessageInput/VoiceRecording.svelte`](https://github.com/open-webui/open-webui/blob/v0.13.0/src/lib/components/chat/MessageInput/VoiceRecording.svelte), its recorder

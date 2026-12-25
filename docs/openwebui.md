# OpenWebUI

OpenWebUI is the client for daily use of the gateway: chat, dictation, answers read aloud, images
made and edited. ai-ctl does not manage it. This guide says how to run it and how to set each of
these uses, and what each setting does to the gateway. It describes OpenWebUI 0.13.0, the image §1
pins, in its English interface. The model ids are those of the inventory's examples:
yours are your inventory's.

What OpenWebUI sends to each server, and how each fits, is in the server's document:
[whisper-cpp.md §5](audio/whisper-cpp.md#5-openwebui),
[audio-cpp.md §6](audio/audio-cpp.md#6-openwebui) and
[stable-diffusion-cpp.md §4](image/stable-diffusion-cpp.md#4-openwebui).

---

## 1. The Container

OpenWebUI runs in a rootless podman container whose network, `slirp4netns`, reaches the host's
loopback. Fedora's podman does not install that package (`sudo dnf install podman slirp4netns`):

```bash
podman run -d --name openwebui -p 127.0.0.1:18000:8080 \
  --network=slirp4netns:allow_host_loopback=true \
  -v open-webui:/app/backend/data \
  ghcr.io/open-webui/open-webui:main@sha256:5defa46451d991ddb0105211593c075149c7018f193191ad94b52603bda3cf1c
```

- Open `http://127.0.0.1:18000`. After a reboot, `podman start openwebui` starts it again with
  its settings, which live in the volume `open-webui`.
- Publish it on loopback only, `127.0.0.1:18000`: [security.md §6](security.md#openwebui-on-loopback)
  says what `-p 18000:8080` would open.
- Inside the container, `127.0.0.1` is the container itself; `allow_host_loopback` makes the
  host's loopback `10.0.2.2`, so the gateway is **`http://10.0.2.2:8080/v1`**.
- Use the `:main` image (CPU), not `:cuda`, to leave the VRAM to the models.
- The digest, that of the image's linux/amd64 manifest, pins OpenWebUI 0.13.0: podman runs it
  whatever `:main` names now, and the container holds the key (§3). To move to a newer image,
  pull `:main`, check this page with it, and pin the digest
  `podman image inspect --format '{{.Digest}}' ghcr.io/open-webui/open-webui:main` prints.
- Environment variables apply only on the first start; after that, the settings saved in the
  interface win.

---

## 2. The Settings

The avatar's menu, bottom left, opens two places:

- **Settings** opens one dialog holding both your own settings, under **Personal**, and
  OpenWebUI's, under **Admin**: every setting below is there.
- **Admin Panel** opens the users, evaluations and functions first; its
  Settings tab leads to the same dialog.

Each page has its own **Save** button, bottom right.

A value typed in a field is sent as typed: a model saved as `" voxtral-4b-tts"`, a space first, is a
model the gateway does not know. Retype a field that fails rather than looking for another cause
first.

---

## 3. The Key

Every request that reads data or runs a model needs ai-ctl's key
([security.md §3](security.md#3-the-api-key)).
OpenWebUI holds it in five settings, each pasted by hand: the chat's connection (§4), speech to
text (§5), text to speech (§6), image generation and image editing (§7). Copy it to the clipboard
without showing it:

```bash
tr -d '\n' < ~/.local/state/ai-ctl/api-key | wl-copy
```

When the key changes, paste it again in all five. Never type it into a login prompt a browser
shows for the gateway, llama-swap's web UI signing in by a form of its own
([security.md §3](security.md#what-it-does-not-guard)).

---

## 4. Chat

**Admin → Connections**, **OpenAI API**:

| Setting | Value |
|---|---|
| The connection to `https://api.openai.com/v1` created by default | Off |
| A connection to `http://10.0.2.2:8080/v1` | On, ai-ctl's key as its key |
| **Ollama API** | Off |

A connection speaks Chat Completions (`/v1/chat/completions`), and the Responses API
(`/v1/responses`) once its **API Type** is switched to **Responses**. OpenWebUI calls
tools natively: every chat carries its built-in tools, some 7K tokens, evaluated on a chat's first
message and taken from the cache after it, so a chat model needs a `ctx_size` well above that.
After each answer it sends a task request for follow-up questions, and after a chat's first
answer one for the chat's title and one for its tags, each on by default. Reasoning and answer
are streamed.

**Admin → Models** lists every model the gateway serves, the speech and image
models included, and the chat's model selector offers them all, though none of them can chat.
Turn off every model but the chat models: the selector then offers them alone. Speech and images name their model in their own settings (§5 to §7), which
do not read this list. A model added to the inventory appears turned on.

**Admin → Interface**:

- Under **Tasks**, **Task Model**: its two fields, **Local Task Model** and **External Task
  Model**, left on **Current Model**, the chat's own: a title or a follow-up never swaps in
  another model. A model chosen there would be loaded after every answer of another one.
- Under **Generation**, **Title Generation**, **Follow Up Generation** and **Tags Generation**
  each turn one of the task requests off for every user; **Personal → Interface** holds each
  user's own switches, **Title Auto-Generation**, **Follow-Up Auto-Generation** and **Chat Tags
  Auto-Generation**.
- **Autocomplete Generation**, in the same section, left off: it sends a request at every pause
  in typing.

With `parallel = 1` on a llama-server model, a question asked while an agent runs waits for the
agent to finish
([llm/llama-cpp.md §4](llm/llama-cpp.md#4-settings-not-to-miss)).

---

## 5. Speech to Text

**Admin → Audio**, **Speech-to-Text**:

| Setting | Value |
|---|---|
| **Speech-to-Text Engine** | `OpenAI` |
| **API Base URL** | `http://10.0.2.2:8080/v1` |
| **API Key** | ai-ctl's key |
| **Request Format** | **Multipart Upload**, as set by default |
| **STT Model** | `whisper-large-v3-turbo`, typed |

**Personal → Audio**, **STT Settings**:

- **Speech-to-Text Engine** on **Default**, the administrator's engine. **Web API** would use the
  browser's recognition instead.
- **Language** set to the language you speak, by the code `whisper-server` knows it under, its
  ISO 639-1 code for most. OpenWebUI sends a language only when this is set, and `whisper-server`
  guesses it otherwise, which can miss on a dictation of a few seconds, a sentence coming back in
  another language.

To dictate, click the microphone in the input bar, **Voice Input**, speak, then
the ✓ to confirm; the text lands in the input bar. The waveform beside it starts a voice call
instead. The first dictation loads the model.

---

## 6. Text to Speech

**Admin → Audio**, **Text-to-Speech**:

| Setting | Value |
|---|---|
| **Text-to-Speech Engine** | `OpenAI` |
| **API Base URL** | `http://10.0.2.2:8080/v1` |
| **API Key** | ai-ctl's key |
| **TTS Model** | `voxtral-4b-tts`, typed over `tts-1` |
| **TTS Voice** | One of the model's voices, typed over `alloy` |
| **Additional Parameters** | `{}` |
| **Response Splitting** | Punctuation: one request per sentence |

- OpenWebUI asks for the models and the voices without the key, gets llama-swap's 401, and offers
  OpenAI's instead: type the model and the voice.
- A model with voices of its own, such as Voxtral, takes their names. A model that clones a voice
  takes the library's: each `<voice>.wav` in the directory its entry's `voices` names, written
  without `.wav`, with its transcript in `prompt_text`
  ([audio-cpp.md §3](audio/audio-cpp.md#3-serving)).
- **Personal → Audio**: **Text-to-Speech Engine** on **Default**. **Set Voice** holds your own
  voice, the administrator's by default.

To hear an answer, click the speaker under it, **Read Aloud**. A speech model
whose budget does not fit the card beside the chat model's evicts it: the first sentence waits for
the speech model to load, and the next chat message for the chat model to load again
([gpu/llama-swap.md](gpu/llama-swap.md#how-the-gpu-is-shared)).

---

## 7. Images

**Admin → Images**, **Create Image**:

| Setting | Value |
|---|---|
| **Image Generation** | On |
| **Image Generation Engine** | **Default (Open AI)** |
| **API Base URL** | `http://10.0.2.2:8080/v1` |
| **API Key** | ai-ctl's key |
| **Model** | An image model (§8), typed |
| **Image Size** | `1024x1024` |

**Edit Image**, on the same page:

| Setting | Value |
|---|---|
| **Image Edit** | On |
| **Image Edit Engine** | **Default (Open AI)** |
| **API Base URL** | `http://10.0.2.2:8080/v1` |
| **API Key** | ai-ctl's key |
| **Model** | An image model (§8), typed |
| **Image Size** | `1024x1024` |

**Admin → Documents**, **Files**, below the retrieval settings:

| Setting | Value |
|---|---|
| **Image Compression Width** | `1024` |
| **Image Compression Height** | `1024` |

- The image size is the size the image models make. `sd-server` makes up to 4096×4096; a model's
  own limit and the card's come first, and a larger image takes longer
  ([stable-diffusion-cpp.md §2](image/stable-diffusion-cpp.md#2-serving)).
- The compression is the size of the images you attach. The chat model reads an attached image the
  slower the larger it is, a phone's photo much slower than a 1024×1024 image, and slower still
  with its projector kept on the CPU. OpenWebUI compresses an image
  when you upload it from your computer; a file picked from OpenWebUI's own list keeps the size
  it was uploaded at. The image model gets the compressed image too.
- The **Steps** are not sent to an `OpenAI` engine: each model's steps are the
  inventory's.

In a chat, open the input bar's **Integrations** menu and turn **Image** on, then ask for an
image. The toggle shows only when the settings the page loaded have image generation on: reload
the page after turning it on. Without the toggle, the chat model is given no image tool, and says
so. The chat model calls OpenWebUI's `generate_image` tool with a prompt of its own; with an
image attached, its `edit_image` tool, with the image's address, which OpenWebUI lists in the
message it sends. The chat model may give the tool a size of its own, which wins over the
setting: asked to edit an image, it may ask for the image's own size.

An image model evicts the chat model: the request stops it, and the chat model loads again to
write its answer once the image is made, on a card that does not hold both. Loaded again, it reads
the attached image a second time: most of an edit's time can be the chat model's.

---

## 8. Another Model or Voice

OpenWebUI takes one model per engine. To switch, type another model's id in the engine's **Model**
field and save; the next request loads it. The ids are the inventory's.

| Engine | Models that fit | Notes |
|---|---|---|
| Speech to text | A `whisper-server` model ([whisper-cpp.md §4](audio/whisper-cpp.md#4-models)) | A speech-to-text model of audio.cpp does not fit: it reads WAV only, and OpenWebUI converts a recording to MP3 before it sends it |
| Text to speech | An `audiocpp_server` model whose task is `tts` ([audio-cpp.md §5](audio/audio-cpp.md#5-models)) | A model that clones a voice takes the library's voices; one with presets, its own |
| Image generation | An `sd-server` model that makes images | A video model does not fit: OpenWebUI has no video engine |
| Image editing | An `sd-server` model that takes an image | Its entry leaves `image_input` on |

To switch voices, type another voice in **TTS Voice**. A voice added to the library is used
without restarting anything.

---

## Sources

- [OpenWebUI](https://github.com/open-webui/open-webui) at `v0.13.0`, the commit the pinned image
  is built from: the settings in [`backend/open_webui/config.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/config.py)
  and [`models/config.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/models/config.py), speech in
  [`routers/audio/__init__.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/routers/audio/__init__.py), images in
  [`routers/images.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/routers/images.py), the image tools in
  [`tools/builtin.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/tools/builtin.py) and
  [`utils/tools.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/utils/tools.py), the chat's image handling in
  [`utils/middleware.py`](https://github.com/open-webui/open-webui/blob/v0.13.0/backend/open_webui/utils/middleware.py), a connection's API type in
  [`src/lib/components/AddConnectionModal.svelte`](https://github.com/open-webui/open-webui/blob/v0.13.0/src/lib/components/AddConnectionModal.svelte),
  the settings dialog in
  [`src/lib/components/chat/SettingsModal.svelte`](https://github.com/open-webui/open-webui/blob/v0.13.0/src/lib/components/chat/SettingsModal.svelte),
  and the labels in the frontend's
  [English locale](https://github.com/open-webui/open-webui/blob/v0.13.0/src/lib/i18n/locales/en-US/translation.json).
- [whisper.cpp v1.9.6 — `src/whisper.cpp`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/src/whisper.cpp),
  the languages `whisper-server` knows, by code and by name.
- [podman 5.8.11 — `podman run --network`](https://github.com/podman-container-tools/podman/blob/v5.8.11/docs/source/markdown/options/network.md),
  for `slirp4netns` and `allow_host_loopback`.
- [security.md §3](security.md#3-the-api-key) for the key, and
  [stack.md §4](stack.md#4-client-configuration) for the gateway's API.

# OpenWebUI

OpenWebUI is the client for daily use of the gateway: chat, dictation, answers read aloud, images
made and edited. ai-ctl does not manage it. This guide says how to run it and how to set each of
these uses, and what each setting does to the gateway. It describes OpenWebUI 0.13.0, the image §1
pins, in its English and French interfaces. The model ids are those of the inventory's examples:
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

- **Settings** (Réglages) opens one dialog holding both your own settings, under **Personal**
  (Personnel), and OpenWebUI's, under **Admin** (Administrateur): every setting below is
  there.
- **Admin Panel** (Panneau d'administration) opens the users, evaluations and functions first; its
  Settings tab leads to the same dialog.

Each page has its own **Save** (Enregistrer) button, bottom right. The labels below are the
English interface's, the French interface's in parentheses where they differ.

A value typed in a field is sent as typed: a model saved as `" voxtral-4b-tts"`, a space first, is a
model the gateway does not know. Retype a field that fails rather than looking for another cause
first.

---

## 3. The Key

Every request that reads data or runs a model needs ai-ctl's key
([stack.md §4](stack.md#4-client-configuration)).
OpenWebUI holds it in five settings, each pasted by hand: the chat's connection (§4), speech to
text (§5), text to speech (§6), image generation and image editing (§7). Copy it to the clipboard
without showing it:

```bash
tr -d '\n' < ~/.local/state/ai-ctl/api-key | wl-copy
```

When the key changes, paste it again in all five. Never type it into a login prompt a browser
shows for the gateway, llama-swap's web UI signing in by a form of its own
([stack.md §4](stack.md#4-client-configuration)).

---

## 4. Chat

**Admin → Connections** (Connexions), **OpenAI API** (API compatibles OpenAI):

| Setting | Value |
|---|---|
| The connection to `https://api.openai.com/v1` created by default | Off |
| A connection to `http://10.0.2.2:8080/v1` | On, ai-ctl's key as its key |
| **Ollama API** (API Ollama) | Off |

A connection speaks Chat Completions (`/v1/chat/completions`), and the Responses API
(`/v1/responses`) once its **API Type** (Type d'API) is switched to **Responses**. OpenWebUI calls
tools natively: every chat carries its built-in tools, some 7K tokens, evaluated on a chat's first
message and taken from the cache after it, so a chat model needs a `ctx_size` well above that. With
a chat's first message it also sends a short task request, for the chat's title. Reasoning and
answer are streamed.

**Admin → Models** (Modèles) lists every model the gateway serves, the speech and image
models included, and the chat's model selector offers them all, though none of them can chat.
Turn off every model but the chat models: the selector then offers them alone. Speech and images name their model in their own settings (§5 to §7), which
do not read this list. A model added to the inventory appears turned on.

**Admin → Interface** (Interface utilisateur), **Tasks** (Tâches):

- **Task Model** (Modèle pour les tâches) left empty, which OpenWebUI reads as the current chat
  model: a title or a follow-up never swaps in another model. Naming one model there would load
  it after every chat with the other.
- **Autocomplete Generation** (Génération des suggestions) off: it sends a request at every pause
  in typing. Keep **Title Generation** (Génération du Titre).

With `parallel = 1` on a llama-server model, a question asked while an agent runs waits for the
agent to finish
([llm/llama-cpp.md §4](llm/llama-cpp.md#4-settings-not-to-miss)).

---

## 5. Speech to Text

**Admin → Audio**, **Speech-to-Text** (Reconnaissance vocale):

| Setting | Value |
|---|---|
| **Speech-to-Text Engine** (Moteur de reconnaissance vocale) | `OpenAI` |
| **API Base URL** (URL de base de l'API) | `http://10.0.2.2:8080/v1` |
| **API Key** (Clé API) | ai-ctl's key |
| **Request Format** (Format de la requête) | Multipart, as set by default |
| **STT Model** (Modèle de Speech-to-Text) | `whisper-large-v3-turbo`, typed |

**Personal → Audio**, **STT Settings** (Réglages de Speech-to-Text):

- **Speech-to-Text Engine** on **Default** (Par défaut), the administrator's engine. **Web API**
  (API Web) would use the browser's recognition instead.
- **Language** (Langue) `fr`, or the language you speak. OpenWebUI sends a language only when this
  is set, and `whisper-server` guesses it otherwise, which can miss on a dictation of a few
  seconds, a sentence coming back in another language.

To dictate, click the microphone in the input bar, **Voice Input** (Saisie vocale), speak, then
the ✓ to confirm; the text lands in the input bar. The waveform beside it starts a voice call
instead. The first dictation loads the model.

---

## 6. Text to Speech

**Admin → Audio**, **Text-to-Speech**:

| Setting | Value |
|---|---|
| **Text-to-Speech Engine** (Moteur de Text-to-Speech) | `OpenAI` |
| **API Base URL** (URL de base de l'API) | `http://10.0.2.2:8080/v1` |
| **API Key** (Clé API) | ai-ctl's key |
| **TTS Model** (Modèle de Text-to-Speech) | `voxtral-4b-tts`, typed over `tts-1` |
| **TTS Voice** (Voix de Text-to-Speech) | One of the model's voices, such as `fr_male`, typed over `alloy` |
| **Additional Parameters** (Paramètres supplémentaires) | `{}` |
| **Response Splitting** (Division de la réponse) | Punctuation: one request per sentence |

- OpenWebUI asks for the models and the voices without the key, gets llama-swap's 401, and offers
  OpenAI's instead: type the model and the voice.
- A model with voices of its own, such as Voxtral, takes their names. A model that clones a voice
  takes the library's: each `<voice>.wav` in the directory its entry's `voices` names, written
  without `.wav`, with its transcript in `prompt_text`
  ([audio-cpp.md §3](audio/audio-cpp.md#3-serving)).
- **Personal → Audio**: **Text-to-Speech Engine** on **Default** (Par défaut). **Set Voice**
  (Choisir la voix) holds your own voice, the administrator's by default.

To hear an answer, click the speaker under it, **Read Aloud** (Lire à haute voix). A speech model
whose budget does not fit the card beside the chat model's evicts it: the first sentence waits for
the speech model to load, and the next chat message for the chat model to load again
([gpu/llama-swap.md](gpu/llama-swap.md#how-the-gpu-is-shared)).

---

## 7. Images

**Admin → Images**, **Create Image** (Création d'image):

| Setting | Value |
|---|---|
| **Image Generation** (Génération d'image) | On |
| **Image Generation Engine** (Moteur de génération d'image) | **Default (Open AI)** (Par défaut (OpenAI)) |
| **API Base URL** (URL de base de l'API) | `http://10.0.2.2:8080/v1` |
| **API Key** (Clé API) | ai-ctl's key |
| **Model** (Modèle) | An image model (§8), typed |
| **Image Size** (Taille de l'image) | `1024x1024` |

**Edit Image** (Modification d'image), on the same page:

| Setting | Value |
|---|---|
| **Image Edit** (Modification d'image) | On |
| **Image Edit Engine** (Moteur de modification d'image) | **Default (Open AI)** (Par défaut (OpenAI)) |
| **API Base URL** (URL de base de l'API) | `http://10.0.2.2:8080/v1` |
| **API Key** (Clé API) | ai-ctl's key |
| **Model** (Modèle) | An image model (§8), typed |
| **Image Size** (Taille de l'image) | `1024x1024` |

**Admin → Documents**, **Files** (Fichiers), below the retrieval settings:

| Setting | Value |
|---|---|
| **Image Compression Width** (Compression de la largeur de l'image) | `1024` |
| **Image Compression Height** (Compression de la hauteur de l'image) | `1024` |

- The image size is the size the image models make. `sd-server` makes up to 4096×4096; a model's
  own limit and the card's come first, and a larger image takes longer
  ([stable-diffusion-cpp.md §2](image/stable-diffusion-cpp.md#2-serving)).
- The compression is the size of the images you attach. The chat model reads an attached image the
  slower the larger it is, a phone's photo much slower than a 1024×1024 image, and slower still
  with its projector kept on the CPU. OpenWebUI compresses an image
  when you upload it from your computer; a file picked from OpenWebUI's own list keeps the size
  it was uploaded at. The image model gets the compressed image too.
- The **Steps** (Étapes) are not sent to an `OpenAI` engine: each model's steps are the
  inventory's.

In a chat, open the input bar's **Integrations** (Intégrations) menu and turn **Image** on, then
ask for an image. The toggle shows only when the settings the page loaded have image generation on: reload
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
  [English](https://github.com/open-webui/open-webui/blob/v0.13.0/src/lib/i18n/locales/en-US/translation.json) and
  [French](https://github.com/open-webui/open-webui/blob/v0.13.0/src/lib/i18n/locales/fr-FR/translation.json) locales.
- [podman 5.8.11 — `podman run --network`](https://github.com/podman-container-tools/podman/blob/v5.8.11/docs/source/markdown/options/network.md),
  for `slirp4netns` and `allow_host_loopback`.
- [stack.md §4](stack.md#4-client-configuration) for the key and the gateway's API.

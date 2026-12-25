# Documentation

What ai-ctl is and why, by domain, for whoever owns a machine it supports, an NVIDIA card under
Fedora: [builds.md](builds.md) says which cards it compiles for. Each document describes ai-ctl as it
is now; what each release changed is in `CHANGELOG.md`.

---

## Documents

| Document | What it holds | Read it before |
|---|---|---|
| [architecture.md](architecture.md) | Layers, dependency rule, ports, errors, concurrency, testing, repository layout | Changing the structure of the code |
| [audio/](audio/README.md) | [whisper-cpp.md](audio/whisper-cpp.md), whisper.cpp's `whisper-server`, and [audio-cpp.md](audio/audio-cpp.md), audio.cpp's `audiocpp_server`: build, options, routes, readiness, the key, their speech models, OpenWebUI's fit, with sources | Touching whisper.cpp or audio.cpp, a recipe, a kind or their models |
| [bench.md](bench.md) | How the LLM stack is measured: what a comparison holds fixed, the measures `ai-ctl bench run` takes through the gateway, and how its GPU and memory readings read | Changing the bench or reading its runs |
| [builds.md](builds.md) | The native builds: `build` and its subcommands, each project's recipe, the steps of a build | Changing a recipe or a build command, and change it with the command |
| [commands.md](commands.md) | Every command but `build`'s: arguments, options, defaults, output, exit status, files, locks | Changing a command, and change it with the command |
| [gpu/](gpu/README.md) | [llama-swap.md](gpu/llama-swap.md): how the GPU is shared: llama-swap as the only arbiter, ai-ctl and the clients around it, the backends served, several models per use, what each model declares it can do, and why; [ram.md](gpu/ram.md): the guard that checks the machine's RAM before a model starts, and the scope its server runs in | Touching a backend, the gateway, VRAM or the models' RAM |
| [image/](image/README.md) | [stable-diffusion-cpp.md](image/stable-diffusion-cpp.md): stable-diffusion.cpp's `sd-server`: build, options, routes and jobs, readiness, the key, OpenWebUI's fit | Touching stable-diffusion.cpp, its recipe or its kind |
| [llm/](llm/README.md) | [basalt.md](llm/basalt.md), Basalt's `basalt serve`, and [llama-cpp.md](llm/llama-cpp.md), llama.cpp's `llama-server`: each engine's build, memory, readiness, arguments and settings behind the gateway, with sources | Touching Basalt or llama.cpp, a recipe, an image or a chat model's entry |
| [models.md](models.md) | A model from nothing to its first answer: choosing one the card holds, its download at a commit, the checks of its files, its entry in the inventory, the measure of its VRAM and RAM | Adding a model, changing one's context or flags, or trusting a new source of files |
| [openwebui.md](openwebui.md) | OpenWebUI, the client for daily use: its container, the key, and the settings of its chat, speech and images, step by step | Running or setting OpenWebUI |
| [release.md](release.md) | A release: the tag, the workflow that checks, builds and publishes it, what it pins and trusts, how each pin is renewed, and how production installs it | Touching the workflow or one of its pins, making a release or installing one |
| [security.md](security.md) | Who can reach the gateway and the backends; what the API key, loopback, `expose` and CORS guard; what ai-ctl runs and keeps | Touching the key, the gateway's address, the inventory's checks, a download or an image |
| [stack.md](stack.md) | The LLM stack as a whole: the engines, the gateway's common settings, the clients, with sources | Changing an engine, a model, a setting or a client |
| [toolchain.md](toolchain.md) | Driver, CUDA toolkit and compilers: fresh install, version changes, the rest of the machine's setup from the container tooling to the gateway | Changing the toolchain or the machine's setup |

## Records

- [reviews/](reviews/README.md) — the debt register and the recorded mutants of the reviews of
  delivered code.

## Outside `docs/`

- [assets/inventory.toml](../assets/inventory.toml) — the inventory `ai-ctl init` installs, an example of
  each engine in its comments.
- [tests/fixtures/README.md](../tests/fixtures/README.md) — each captured output the parsers are
  tested on, with its capture.

---

## Rules

- **One domain, one place.** A fact lives in the document of its domain; the others link to it.
- **A document says what is true now.** A change to the code changes its document in the same
  commit. No past version, no dated decision, no option set aside: they stay out of the repository.
- **A reason stays, in the present tense,** where a reader would otherwise make the mistake it
  prevents: "13.2 is refused: it is reported to produce wrong output", never the day it was chosen.
- **A document serves every supported machine.** What depends on the card or the RAM is said by card
  or by amount of RAM. A model, a measure or a setting of one machine appears only as an example, and
  says so.
- **Another project's behavior is cited at the version it was read at,** with a link to its source.
- **Working notes are not documentation.** A question under discussion stays out of `docs/` until
  it is settled, and no document cites a working note.
- **The index follows the documents.** A new document gets its line here, in the same commit.

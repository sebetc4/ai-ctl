# ai-ctl

A command-line tool that makes a Fedora machine with one NVIDIA card a local AI server: chat, text
embeddings for search, speech to text, text to speech, images and video, every model behind one
gateway that speaks OpenAI's and Anthropic's APIs. It diagnoses the machine, builds the engines for
its card, runs the gateway,
[llama-swap](https://github.com/mostlygeek/llama-swap), and measures the chat models.

## What It Adds to llama-swap

llama-swap starts a model's server at the request that names it, runs together the models whose
declared memory fits the card, and stops an idle one. It reads a configuration written by hand, and
takes each model's memory as declared: it measures none. ai-ctl is what stands around it, and does
again nothing that it or the engines do: model switching, prompt caching, speculative decoding, the
APIs, routing.

| Part of ai-ctl | What it brings |
|---|---|
| `doctor` | The card, the driver, the CUDA toolkit, the compilers, the RAM, the builds, the models' files and the gateway checked, each problem with the command that fixes it |
| `build` | llama.cpp, whisper.cpp, stable-diffusion.cpp, audio.cpp and Basalt compiled from their releases for the machine's card, each build kept beside the others, one command back to an older one |
| `gateway install`, `up`, `down` | The llama-swap release ai-ctl pins, checked by its hash; its configuration written from one file, the inventory: each model's command, its VRAM budget, what it can do, and an API key every server asks for; nothing running outside `up` and `down`, and `down` returning once the gateway's processes have ended |
| The RAM's guard, at the head of each model's command | A model that declares its RAM started only when the machine holds it, and every model run in a scope of its own that the kernel stops before the desktop: llama-swap decides no start on the RAM |
| `status`, `logs` | The gateway, its models, the card's memory and the RAM in one reading; the log of every model |
| `bench` | A chat model measured through the gateway: its speed by depth of context, a fresh prompt, the cache's reuse across an agent's turns, what the gateway adds, with the card's memory, heat and clocks |

## Which Card Runs What

One NVIDIA card, on Fedora, with any amount of VRAM and RAM. ai-ctl reads the card and builds for
it; a model declares the memory it takes, and one the card or the RAM cannot hold is refused with
its reason.

| Cards | Engines |
|---|---|
| RTX 20, 30 and 40 series | llama.cpp (chat, and embeddings for search on the CPU), whisper.cpp (speech to text), audio.cpp (speech, both ways), stable-diffusion.cpp (images and video) |
| RTX 50 series | The same, and Basalt (chat), which runs on these cards alone |
| Older than the RTX 20 series | None: CUDA 13 compiles for none of them, and `doctor` says so |

Machines with several cards, AMD's and Intel's cards and other systems are not supported.

## A First Answer

From a fresh Fedora to a small chat model that answers, Qwen3-4B on llama.cpp, the first example of
the inventory, for a card of 8 GB or more:

1. **The driver, the CUDA toolkit and the compilers**, by
   [docs/toolchain.md](docs/toolchain.md#2-fresh-install-fedora-44).
2. **ai-ctl**, [built or installed](#build) as `~/.local/bin/ai-ctl`, then the inventory and the
   checks, each with its fix:

   ```bash
   mkdir -p ~/models
   ai-ctl init --models-dir ~/models
   ai-ctl doctor
   ```

3. **The engine and the gateway:**

   ```bash
   ai-ctl build llama.cpp
   ai-ctl gateway install
   ```

4. **The model**, by [docs/models.md](docs/models.md), whose commands are this example's: its
   download at the commit the example names, the checks of its files, then its entry, uncommented
   in `~/.config/ai-ctl/inventory.toml`.
5. **The answer:**

   ```bash
   ai-ctl up
   key() { printf 'Authorization: Bearer %s\n' "$(cat ~/.local/state/ai-ctl/api-key)"; }
   key | curl -s -H @- -H 'Content-Type: application/json' http://127.0.0.1:8080/v1/chat/completions \
     -d '{"model": "qwen3-4b", "messages": [{"role": "user", "content": "Say hello."}],
          "reasoning_effort": "none"}' | jq -r '.choices[0].message.content'
   ```

[docs/models.md](docs/models.md) takes any other model the same way, down to the measure of the
memory it declares: an example's budgets are those of the card it was measured on.
[docs/openwebui.md](docs/openwebui.md) puts a chat interface in front of the gateway, and
[docs/README.md](docs/README.md) indexes the rest: the LLM stack, the speech and image servers, how
the card and the RAM are shared, security.

## Build

The working tree, for development, with the Rust toolchain `rust-toolchain.toml` pins, which
rustup (`sudo dnf install rustup`, then `rustup-init`) installs at the first `cargo` command; the
Makefile's targets run this build, and the last line installs it for the commands of this page:

```bash
git clone https://github.com/sebetc4/ai-ctl && cd ai-ctl
cargo build --release
./target/release/ai-ctl --help
install -Dm 0755 target/release/ai-ctl ~/.local/bin/ai-ctl
```

A release, what production runs: the binary the release workflow built and checked at the tag,
downloaded from the tag's release on the public repository `sebetc4/ai-ctl` with GitHub's CLI
(`sudo dnf install gh`, then `gh auth login`), its `SHA256SUMS` checked, and installed as
`~/.local/bin/ai-ctl` ([docs/release.md](docs/release.md)). The binary holds the shipped
inventory and the patches, so it runs from anywhere.

```bash
dir=$(mktemp -d)
gh release download vX.Y.Z -R sebetc4/ai-ctl -D "$dir"
(cd "$dir" && sha256sum -c SHA256SUMS) && install -Dm 0755 "$dir/ai-ctl" ~/.local/bin/ai-ctl
ai-ctl --version
```

## Usage

### Install the inventory

```bash
ai-ctl init --models-dir ~/models
```

Writes the inventory to `~/.config/ai-ctl/inventory.toml` (`$XDG_CONFIG_HOME` is honoured), with the
models directory and the RAM to keep for the rest of the machine filled in. The directory must exist.
It serves no model yet: uncomment one of its examples, each with the cards it runs on and its
download, or write your own. `init` never overwrites an installed inventory: edit it, or
move it away to install a new one.

### Diagnose the machine

```bash
ai-ctl doctor
ai-ctl doctor --json
```

A read-only check of everything the stack needs, one line per check with a status — `ok`, `warn`,
`fail`, or `skip` when something it depends on is absent — and the command that fixes each
problem. `doctor` never installs anything and never runs `sudo`; it prints the commands instead.

| Section | Checks |
|---|---|
| GPU and driver | The NVIDIA GPU through NVML (fails without a driver, and on a card older than the RTX 20 series, which CUDA 13 no longer compiles for); the driver and the newest CUDA version it supports; processes other than the gateway's holding more than 64 MiB of VRAM, a sign the display runs on the NVIDIA GPU |
| Toolchain | `nvcc`, failing on CUDA 13.2, on a toolkit that does not compile for the card, or on one newer than the driver, with the install steps of [docs/toolchain.md](docs/toolchain.md) for the running Fedora release; a warning for an enabled NVIDIA CUDA repository that offers driver packages, and for an unversioned `cuda-toolkit` meta-package; the GCC `nvcc` accepts, read from the toolkit's `crt/host_config.h`, and the one a build would use; CMake 3.18 and git 2.19.2 at least, and `uv` 0.9.30 when a model runs on Basalt and the card runs it |
| Containers | Podman, the NVIDIA Container Toolkit, and a CDI specification listing `nvidia.com/gpu=all` that mounts the loaded driver's libraries; warnings only, since only a backend run from a container image needs them |
| Power | The AC adapter, and the `performance` power profile, read over D-Bus (`power-profiles-daemon` or `tuned-ppd`); `nvidia-powerd`, the daemon of NVIDIA's Dynamic Boost on a laptop, with a warning and the command that starts it again when its service is enabled and does not run, skipped where no such service is enabled |
| RAM | The RAM available, with a warning within the inventory's `ram_reserve_mib`; what the guard checks a start with, with a warning when the inventory sets no reserve or a model declares no `ram_mib`; the user's systemd, which makes each server's scope (fails when it does not answer, since no model can start); `earlyoom`, which stops a program when another than a model fills the RAM, with a warning and its commands when it is missing, stopped or waits for the swap to fill, or acts before the RAM available falls to `ram_reserve_mib` ([docs/gpu/ram.md](docs/gpu/ram.md)) |
| Builds | Each project's current build holds each patch its recipe applies now, each CMake option it sets, at its value, and its Python, was made for the machine's card, and passes its recipe's smoke test (`--version` for llama.cpp), which also catches CUDA libraries removed with a toolkit; a project a model of the inventory runs on without a current build fails, one no model runs on is skipped, and so is each when the inventory cannot be read; a project that does not run on the card, as Basalt on any but an RTX 50, fails with the models that need it |
| Inventory | The inventory is installed and valid, and every model file it names exists, an `audiocpp_server` model's directory, holding more than `hf download`'s `.cache`, when it names no file, each shard an `sd-server` model's safetensors index names (a `.json` file but its `tokenizer`), within the model's directory, and a model's voices' directory, with the `hf download` command that fetches the missing ones at a pinned commit, to check before use; every flag is one of its server's long options at the release ai-ctl read them at, with a warning naming each that is not, its table and that release ([The Inventory](#the-inventory)) |
| Gateway | llama-swap is installed (fails without it), at the release ai-ctl pins (warns on one behind it, with `ai-ctl gateway install`, and on one ahead of it, which this ai-ctl was not tested with; fails on one older than v267, which cannot read the configuration, on the pinned release when its directory records no check against the pinned digest, and on another release when its directory records no check by the ai-ctl that pins it, as an older ai-ctl's `--version` installed them); the inventory gives a configuration `up` can write (fails on each value llama-swap cannot read, such as `${` in a flag, or a path a container cannot mount, on a model that needs more than the card's memory, and on a margin that leaves the models none of it, all listed in one check; warns of each model that embeds a file of which cannot be hashed, such as one not downloaded yet, whose vectors then have no identity); no configuration file of llama.cpp's own, `/etc/llama.cpp/config.ini` or the user's, exists that a model on a native build of llama.cpp would apply before its command (fails otherwise, since `up` refuses to start); the gateway runs or is stopped, with the hold that keeps it so if one stands, and a warning when it runs on an outdated configuration, when a model it takes for ready holds no model (with `ai-ctl logs <model>`), when whether it does cannot be told (with the reason), or when its record outlived it; the inventory's address is free for `up`; no process an earlier gateway left still runs (fails otherwise, since `up` refuses to start; warns of a server another live gateway runs, beside which `up` refuses too); a "Gateway inspection" warning names what could not be read, such as ai-ctl's containers when podman fails |

The exit code is 1 when any check fails; warnings do not change it. `--json` prints the same checks
with a summary and a `healthy` verdict.

### Build a backend

```bash
ai-ctl build llama.cpp                    # the newest release, such as v1.0.0
ai-ctl build llama.cpp --ref 79e2e74      # a tag, a branch or a commit
ai-ctl build outdated                     # where each current build stands against its newest release
ai-ctl build update                       # build what outdated finds, at the newest release
ai-ctl build list                         # installed builds; * marks the current one
ai-ctl build use llama.cpp v0.9.0         # back to an older build, without compiling
ai-ctl build prune --keep 3               # remove all but the 3 newest and the current one
```

`up` needs the current build of each project a model of the inventory runs on, among five:

```bash
ai-ctl build basalt
ai-ctl build llama.cpp
ai-ctl build whisper.cpp
ai-ctl build stable-diffusion.cpp
ai-ctl build audio.cpp
```

A project no model runs on needs no build: `doctor`'s Builds check names each build the inventory still
needs. Basalt builds and runs on an RTX 50 alone. On any card, `up` refuses to start with a model whose
`vram_mib` exceeds its memory, which `doctor` names.

`build` compiles a project from its sources for the architecture of the machine's card, and
installs the result as a new build that becomes the current one. Each project has a recipe in ai-ctl:
llama.cpp, its `llama-server` target; whisper.cpp, `whisper-server`; stable-diffusion.cpp,
`sd-server`; audio.cpp, `audiocpp_server`; and Basalt, `basalt`, with the Python its server runs
on. [docs/builds.md](docs/builds.md#build) gives
each recipe. A build:

1. is refused on a card its project does not run on, then passes the GPU and Toolchain checks of
   `doctor`, or is refused with their remedies;
2. clones the repository once without file contents (`git clone --filter=blob:none`), or fetches
   it, resolves `latest` to the clone's newest release tag (`vX.Y.Z` for llama.cpp) and checks
   out the commit, with the submodules its recipe names;
3. applies the recipe's patches to the sources, such as those that make `whisper-server` and
   `audiocpp_server` require the gateway's key, or refuses a release one of them does not apply
   to;
4. for Basalt, whose server is written in Python, installs with `uv` a Python of its own in the
   build and the packages its `uv.lock` pins, ahead of a compile that a failed download then does
   not cost;
5. configures a fresh CMake tree with every compiler named — `nvcc`, and the GCC `nvcc` accepts for
   C, C++ and as its host compiler, never ccache's wrapper — and builds the target only, with Ninja
   when it is installed and one job per processor (`--jobs N` to change it);
6. runs the new binary as its recipe says (for llama.cpp, `--version`, which must print
   `version: `, and `--list-devices`, which must list a CUDA device);
7. installs it under its id — the release tag, or the first ten digits of the commit — and points
   the project's `current` link at it.

Nothing is installed when a step fails. The output of CMake and the compilers is in
`~/.local/state/ai-ctl/logs/build-<project>.log`, whose last lines a failed compile's error
quotes; the other steps' errors give their own cause. A build that
exists already is refused unless `--force` is given. One command changes the builds at a time: a
second `build`, `use` or `prune` is refused while one runs, and so is each build of `build update`;
`build update` holds the lock during each project's build only, so another command may run
between two of its projects.

`prune` removes nothing while the running gateway serves one of the builds it would remove: a new
build becomes the current one, but the gateway runs on the build it started with until
`ai-ctl down` then `ai-ctl up` restart it.

```text
~/.local/share/ai-ctl/
  sources/llama.cpp/               the git clone
  work/llama.cpp/                  the CMake tree, kept after a failed build until the next one
  builds/llama.cpp/v1.2.0/         llama-server, build.json, build.log
  builds/llama.cpp/current -> v1.2.0
  builds/whisper.cpp/v1.9.6/       whisper-server, build.json, build.log, patches/
  builds/basalt/v0.11.0/           bin/basalt, serve/, data/, tools/, docs/, python/, build.json, build.log
```

`build.json` records the commit, the CUDA toolkit, the compiler, every CMake option but ccache's launchers, the patches
its recipe applied to the sources, kept in the build's `patches/`, the Python installed in it, when
one is, and the date.
A build loads the CUDA libraries of its toolkit's major version at run time (`libcudart.so.13`):
it keeps working after a minor toolkit change and stops when no toolkit of that major version is
left, which `doctor` reports.

### Install the gateway

```bash
ai-ctl gateway install                    # the llama-swap release this ai-ctl pins, v286
```

llama-swap is the gateway every client talks to, and the only process that starts or stops a
backend. Each release of ai-ctl pins one release of llama-swap, the one its tests ran on, and
llama-swap is updated only through that pin: `gateway install` installs the pinned release and no
other, whatever release is current. It downloads the release's Linux x86_64 archive from GitHub with
`curl` (HTTPS only), checks its SHA-256 against the digest ai-ctl carries for it, unpacks the
`llama-swap` binary, runs it (`-version` must name the release), installs it and points the
`current` link at it. Nothing is installed when a step fails. The pinned release installed already
becomes current again without a download when its directory records the pinned digest, and is
downloaded and checked again otherwise; one installation runs at a time.

```text
~/.local/share/ai-ctl/
  llama-swap/v286/llama-swap
  llama-swap/current -> v286
```

### See the gateway's configuration

```bash
ai-ctl gateway config                     # print llama-swap's configuration
ai-ctl gateway config > /tmp/swap.yaml
# The configuration reads the key from this variable; any value validates.
AI_CTL_API_KEY=x ~/.local/share/ai-ctl/llama-swap/current/llama-swap -validate -config /tmp/swap.yaml
```

ai-ctl generates llama-swap's configuration from the inventory: one entry per model, whose command
runs the current build of its backend on the port llama-swap assigns, with the model's files,
context size and flags. `gateway config` prints it without starting anything; it fails when the
inventory is missing, a backend in use has no current build or one made without a patch its
recipe now applies, one of its CMake options at its value or its Python, a path or value contains `${`, which llama-swap would read as a macro, the
inventory's `vram_margin_mib` leaves the models none of the GPU's memory, a model needs more of it than
the card has or an engine the card cannot run, a build was made for another card, or the GPU cannot be
read, since the models are sized to its memory. Each model takes its VRAM budget from one pool,
which llama-swap's `capacity` router shares among the models it runs together. llama-swap's
`-validate` also checks that its activity store's directory, the gateway's, exists and can be
written: on a machine where no `ai-ctl up` has made it yet, it refuses this configuration
([docs/commands.md](docs/commands.md#gateway-config)).

### Run the gateway

```bash
ai-ctl up                   # start llama-swap; returns once it answers
ai-ctl status               # the gateway, its models, the GPU memory and the RAM; exits 3 when stopped
ai-ctl status --json        # the same as one JSON document, for scripts and clients
ai-ctl logs                 # the gateway's log, every model's output included
ai-ctl logs -f              # follow it until the gateway stops
ai-ctl logs qwen3-4b        # one model's output, then live, until Ctrl-C or the gateway stops
ai-ctl down                 # unload the models and stop llama-swap; returns once their processes have ended
ai-ctl down --hold "<why>"  # the same, and `up` refuses to start it again until `ai-ctl up --lift-hold`
```

`up` writes the generated configuration and starts llama-swap on the inventory's `listen` address,
`127.0.0.1:8080` by default, detached from the terminal in its own process group, then returns
once its `/health` answers: llama-swap is the only process left, and it loads a model when a
request names it, or at once for a model with `preload = true`.
Before that, `up` pulls the images the models run on, and refuses, among the cases
[docs/commands.md](docs/commands.md#up) lists,
when a project a model runs on has no current build, when the GPU cannot be read, when the address
is taken, when a model runs natively and the user's systemd does not answer, as from cron, or when
processes an earlier gateway left still run — a gateway killed with SIGKILL leaves its models
running, and a new model would find less memory than its `vram_mib`, or its port taken. `status` lists them
with the `kill` command that ends them: ai-ctl never stops a backend itself. `up` refuses as well beside
the servers of another gateway of yours, which `status` names with no `kill`. On a running gateway,
`up` does nothing when the configuration is unchanged and refuses otherwise; `down`, then `up`,
applies a changed inventory, build or llama-swap release, a changed file of a model that embeds, or
the configuration of another ai-ctl.

Every request that reads data or runs a model needs ai-ctl's API key, which the first `up` creates in
`~/.local/state/ai-ctl/api-key`, readable by you only; the models' own servers hold it too.
[docs/security.md](docs/security.md) §2 lists the routes that answer without it.
[docs/stack.md](docs/stack.md) §4 says how OpenCode and a program of your own read it,
[docs/openwebui.md](docs/openwebui.md) where OpenWebUI holds it.

`down` asks llama-swap to unload every model — a generation in flight is cut short — stops it
with SIGTERM, then SIGKILL after 40 s, and returns once the gateway's processes have ended.
`up`, `down` and `status` remove the record of a gateway that has exited. The gateway's log keeps
every model's output on disk; llama-swap also keeps each model's recent output in memory while it
runs, which `logs <model>` streams.

```text
~/.local/state/ai-ctl/
  api-key                        the API key every client of the gateway sends
  gateway/gateway.json           the running gateway: PID, binary, address
  gateway/hold.json              what keeps it stopped, set by `down --hold`: its reason and its date
  gateway/llama-swap.yaml        the configuration it runs
  gateway/starts.json            the models the guard checked and started, beside starts.lock
  gateway/audiocpp/<model>.json  the configuration an audiocpp_server model's server reads
  logs/gateway.log               its output and its models'; the previous run's is gateway.log.1
```

### Use the speech, image and search models

The gateway serves them at OpenAI's routes, each request naming its model, here the inventory's
examples; the key goes to curl on its standard input, so that no command line shows it:

```bash
key() { printf 'Authorization: Bearer %s\n' "$(cat ~/.local/state/ai-ctl/api-key)"; }

key | curl -s -H @- http://127.0.0.1:8080/v1/audio/transcriptions \
  -F model=whisper-large-v3-turbo -F file=@speech.mp3

key | curl -s -H @- -H 'Content-Type: application/json' http://127.0.0.1:8080/v1/audio/speech \
  -d '{"model": "voxtral-4b-tts", "input": "Hello.", "voice": "casual_male"}' > speech.wav

key | curl -s -H @- -H 'Content-Type: application/json' http://127.0.0.1:8080/v1/images/generations \
  -d '{"model": "qwen-image-2.1-turbo", "prompt": "…", "size": "1024x1024", "response_format": "b64_json"}' |
  jq -r '.data[0].b64_json' | base64 -d > image.png

key | curl -s -H @- -H 'Content-Type: application/json' http://127.0.0.1:8080/v1/embeddings \
  -d '{"model": "embeddinggemma-2", "input": "task: search result | query: a red car"}' |
  jq -c '.data[0].embedding'
```

A model with voices of its own, such as Voxtral, takes one of their names as `voice`; a model that
clones a voice takes a recording of the inventory's voice library. Each server's routes and options
are in [docs/audio/](docs/audio/README.md) and [docs/image/](docs/image/README.md), and what a program
reads of a search model before it builds an index in [docs/stack.md](docs/stack.md) §4.1.

### Benchmark a model

```bash
ai-ctl bench run my-model                             # every scenario, each measure made 5 times
ai-ctl bench run my-model --repeat 10 --scenario session
ai-ctl bench run qwen3-4b --scenario depth            # one scenario, here on a context of 8192 tokens
ai-ctl bench list                                     # the saved runs, oldest first
ai-ctl bench compare 20261011T154305Z-my-model 20261011T171210Z-my-model
```

`bench run` measures a chat model, of llama-server or Basalt, the running gateway serves, through the
gateway, with the protocol of [docs/bench.md](docs/bench.md). The prompts are a coding agent's at work on
ai-ctl's own code, frozen at one commit, fitted to the token with the model's own template and
tokenizer: two runs send the same tokens, and a request that must miss the prompt cache asks `cache_prompt: false`,
after an unmeasured request of the same prompt, which leaves llama-server no context to save or
load inside the measure.

| Scenario | Measures |
|---|---|
| `depth` | Generation at 8K, 32K and 64K tokens of context and at the context's limit, the context filled once, then 512 tokens generated on it at each repetition |
| `prefill` | The prefill of a fresh 40K-token prompt and the time to its first token |
| `session` | Sessions of 10 turns opening on 8K tokens, each turn sending the history back — the reasoning included, as OpenCode does — and 1K tokens more: the time to the first token and the tokens taken from the cache, turn by turn |
| `overhead` | The same short request sent in turn through llama-swap and straight to the model's own server, 50 times each way: what the gateway adds |

A session needs a context that holds its last turn: about 23K tokens, counted with the model's own
template before the run starts. A model with less is refused the `session` scenario, and `--scenario`
runs the others. On Basalt, a reply ends where the model ends it, before the 512 tokens asked when it
does, and each fresh prompt first empties the conversations Basalt parked in RAM, and on disk where
`conversation-cache-disk-mib` is set ([docs/bench.md](docs/bench.md#basalt)).

Every run also checks the drafts of speculative decoding each request reports against the server's
`/metrics` counters, and reads the GPU every 250 ms: memory, temperature, SM clock, power, and
what slowed the clocks down — the power limit, heat or the hardware. A column of its own gives the
readings NVML puts down to a board or reliability policy ([docs/bench.md](docs/bench.md#reading-the-gpu)).
Each request measured is printed on stderr as it is measured, the overhead's every ten requests each
way, the run's tables on stdout. A request that fails ends the run; the scenarios it completed before
are saved, and the error names the saved run.

A run refuses to start unless the gateway runs the configuration this ai-ctl gives from the
inventory and the current builds, so that it records what it measures: the model's inventory entry, its source —
the build, or the image and its digest —, its command line, and the machine. Comparing a native
build with an image, or one setting with another, is an edit of the inventory, `ai-ctl down` and
`ai-ctl up`, then one run each. `bench compare` sets saved runs side by side, one table per
measure; with two runs, a last column gives the second's change from the first.

```text
~/.local/share/ai-ctl/bench/
  20261011T154305Z-my-model.json    one run: its setup, its plan, every request's timings
```

### Shell completions

```bash
ai-ctl completions bash > ~/.local/share/bash-completion/completions/ai-ctl
ai-ctl completions zsh  > "${fpath[1]}/_ai-ctl"
ai-ctl completions fish > ~/.config/fish/completions/ai-ctl.fish
```

## The Inventory

The declarative list of what the gateway serves: backends, and the models they run, with their
flags and budgets. ai-ctl generates the gateway configuration from it. The one
`init` installs, [assets/inventory.toml](assets/inventory.toml), gives an example of each engine, and
[docs/models.md](docs/models.md) says how a model gets into it; the table below gives every key.

```toml
version = 2
models_dir = "/home/me/models"     # model directories are relative to it

[gateway]
listen = "127.0.0.1:8080"          # optional; this is the default
vram_margin_mib = 1024             # optional; GPU memory models running together leave free
ram_reserve_mib = 8192             # optional; RAM kept for everything that is not a model, here of 64 GiB
expose = false                     # optional; true allows a listen address other machines reach

[defaults.llama-server]            # optional; flags every llama-server model gets
parallel = 1
no-mmproj-offload = true           # true passes the flag alone; false leaves it out

[[backends]]
id = "llama-native"
kind = "llama-server"
source = { build = "llama.cpp" }   # the current native build

[[backends]]
id = "llama-cuda13"
kind = "llama-server"
source = { image = "ghcr.io/ggml-org/llama.cpp:server-cuda13-b11541@sha256:42e80867b03cc22e8cf744c07e0b3194f078838ab6c476095ecdc1621271ec95" }

[[models]]
id = "qwen3-4b"                    # the `model` clients request
backend = "llama-native"
repo = "unsloth/Qwen3-4B-GGUF"     # for the `hf download` remedy
dir = "llm/qwen3-4b"               # relative to models_dir
ctx_size = 8192
vram_mib = 5618                    # its peak on the card, here an RTX 5090 Laptop's
ram_mib = 1372                     # optional; its peak in RAM
ttl = 1800                         # seconds idle before the gateway stops it
preload = true                     # loaded as the gateway starts, before any request

[models.files]                     # llama-server flag -> file in `dir`
model = "Qwen3-4B-Q8_0.gguf"

[models.flags]                     # added to the defaults, overriding them
cache-ram = 1024
```

| Key | Rule |
|---|---|
| `version` | `2`: an inventory of another version is refused by its number, before any key is read; version 2 adds `output` and `image_input` to the `sd-server` models |
| `models_dir` | An absolute path |
| `[defaults.<kind>]` | Flags shared by every model whose backend is of that kind, but one that embeds, so native builds and images run with the same settings |
| `[gateway]` | `listen`, the address of the gateway, on the loopback unless `expose = true`; `vram_margin_mib`, the GPU memory left free when the gateway lets models run together; `ram_reserve_mib`, optional, the RAM kept for everything that is not a model: a model that declares its `ram_mib` starts only when the RAM available beside it holds it ([docs/gpu/ram.md](docs/gpu/ram.md)) |
| `backends` | A unique `id`, a `kind`, named after its server: `llama-server`, `whisper-server`, `sd-server`, `audiocpp_server` or `basalt`; and a `source`: `build` names the project that builds the kind's server, `llama.cpp`, `whisper.cpp`, `stable-diffusion.cpp`, `audio.cpp` or `basalt`; `image`, for `llama-server` only, a container image, best pinned by digest (`<image>:<tag>@sha256:<digest>`), since `up` warns of one named by its tag only |
| IDs | A letter or a digit, then ASCII letters, digits, `.`, `_` and `-`: an ID names a container |
| `models` | A unique `id`; a declared `backend`; a `dir` and `files` relative to the models directory, never leaving it; the weights: a `model` file for `llama-server` and `whisper-server`, its pack as `model` for `basalt`, a `model` or a `diffusion-model` for `sd-server`, a `model` file or else the `dir` itself for `audiocpp_server`, which takes no other file; `ctx_size` above zero, required for `llama-server` and `basalt` and refused for the other kinds; `vram_mib` above zero, for every model but one that embeds; `ram_mib`, optional, above zero, the RAM the model holds at its peak, its anonymous and shared memory without the page cache; `ttl` above zero, or absent to keep the model loaded; `concurrency_limit`, optional, above zero, the requests the model takes at once, llama-swap's own 10 when absent: the next one is refused with a 429; `repo` and `preload` optional |
| Models that embed | `[models.embedding]` makes a `llama-server` model of a native build one that turns a text into a vector, on the CPU: it takes no `vram_mib`, and runs beside any other model. Its three keys are required, and read by the clients: `dimension`, the vector's, above zero; `document` and `query`, what a client puts before a document's text and before a search's, as the model's card gives them, either one possibly empty. Its `ctx_size` bounds the text it takes. It refuses the flags that would undo what they read ([docs/llm/llama-cpp.md](docs/llm/llama-cpp.md#3-arguments-behind-the-gateway)); the other kinds, and an image, refuse the table |
| `sd-server` models | `output`, `"image"`, the default, or `"video"`; `image_input`, `true` by default, `false` for a model that takes no image. A client reads both in the model's capabilities; the other kinds refuse them |
| `audiocpp_server` models | `family`, required, such as `qwen3_tts`; `task` and `mode`, optional; `[models.session_options]`, strings, finite numbers or booleans, such as `"qwen3_tts.weight_type" = "q8_0"`; `voices`, a directory of reference voices relative to the models directory. ai-ctl writes them into the configuration the server reads; the other kinds refuse them |
| Flags | Long names without the leading dashes, as the server spells them: `llama-server`'s with `-`, never `_`, since it reads `_` as `-`; a string, which cannot start with `-`, a finite number, never `nan` or `inf`, or a boolean. A file flag cannot be repeated in `flags`, and the flags ai-ctl sets are refused: `host`, `port`, `alias`, `metrics`, `ctx-size`, `model`, `api-key` and `api-key-file` for `llama-server`, with those that would give it another model, `hf-repo`, `docker-repo`, `model-url`, `mmproj-url` and its presets, `embd-gemma-default`, `fim-qwen-1.5b-default`, `fim-qwen-3b-default`, `fim-qwen-7b-default`, `fim-qwen-7b-spec`, `fim-qwen-14b-spec`, `fim-qwen-30b-default`, `gpt-oss-20b-default`, `gpt-oss-120b-default`, `vision-gemma-4b-default` and `vision-gemma-12b-default`, move its routes or its listener, `api-prefix`, `ssl-key-file`, `ssl-cert-file`, `reuse-port` and `connect`, unload its model by itself, `sleep-idle-seconds`, or give a request holding the key more than the model, `tools`, `agent`, `mcp-servers-config`, `mcp-servers-json`, `ui-mcp-proxy`, `webui-mcp-proxy` and `media-allow-private-urls` ([docs/llm/llama-cpp.md](docs/llm/llama-cpp.md)); `host`, `port`, `model`, `inference-path` and `request-path` for `whisper-server`, which gets `language = "auto"` unless a table sets it; `listen-ip`, `listen-port`, `eager-load`, `model`, `diffusion-model`, `model-dir`, which would give its model routes other files to load, `api-key`, `api-key-file` and `weight-residency-ttl`, its own unloading of an idle model's weights, for `sd-server`; `config`, `model`, `model-id`, `family`, `task`, `mode`, `session-option`, `moe-policy`, `moe-cpu-share`, `moe-disk-experts`, `moe-pin-experts`, `moe-expert-cache-size`, `moe-disk-expert-read-threads` and `moe-cpu-expert-layers`, each of them one session option, `voice-dir`, `host`, `port`, `no-ui`, `ui`, `ui-management` and `idle-unload-ms`, its own unloading, for `audiocpp_server`, whose model, session options and voices come from the entry's own fields; `model`, `python`, `engine-bin`, `host`, `port`, `listen-fd`, `alias`, `api-key`, `api-key-file`, `max-context`, `health-loading`, `image-remote-only`, `config`, `web-host`, `web-port`, `idle-unload`, `idle-sleep`, `lazy`, `model-cache-mib`, `max-loaded-models` and `mock-engine` for `basalt`, whose flags are also refused when written with `=`, which its parser reads as the flag given a value, and whose `vision` is `"dynamic"`, `"off"` or `false`, read trimmed and in lower case, its other modes refused ([docs/llm/basalt.md](docs/llm/basalt.md)). A flag that is none of its server's long options, in a `[defaults.<kind>]` table, a model's `files` or its `flags`, is not refused: `doctor` warns of it, and `up` prints the warning and starts. ai-ctl holds those options as it read them at one release of each project, llama.cpp v1.2.0 for `llama-server`, from a build or an image, whisper.cpp v1.9.6, stable-diffusion.cpp `master-1307-0a45f1e`, audio.cpp v0.9.9 and Basalt v0.11.0: a flag outside them may be misspelled, or newer than that release, and could move the server or replace its model |

Unknown keys are errors. The rules are all checked together, and `doctor` reports every one the
inventory breaks. A backend kind decides which model fields apply.

## Documentation

[docs/README.md](docs/README.md) indexes the documentation by domain: the commands, the builds, the
models, how the card and the RAM are shared, security, the LLM stack, the speech and image servers,
OpenWebUI, the toolchain, a release and the architecture of the code.

## License

MIT, in [LICENSE](LICENSE).

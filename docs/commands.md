# Command Reference

Every command of ai-ctl, with its arguments, options, defaults, output and exit status, but
`build` and its subcommands, which [builds.md](builds.md) gives with each project's recipe. The
[README](../README.md) walks through the same commands in the order of a first install;
`ai-ctl <command> --help` prints each one's options.

| Command | What it does |
|---|---|
| [`init`](#init) | Install the inventory of backends and models into the config directory |
| [`doctor`](#doctor) | Check everything the stack needs on this machine |
| [`build`](builds.md#build) | Build a backend from its sources |
| [`build outdated`](builds.md#build-outdated) | Tell where each current build stands against its project's newest release |
| [`build update`](builds.md#build-update) | Build what `build outdated` finds, each project at its newest release |
| [`build list`](builds.md#build-list) | List the installed builds |
| [`build use`](builds.md#build-use) | Make an installed build the current one, without compiling |
| [`build prune`](builds.md#build-prune) | Remove all but the newest builds |
| [`gateway install`](#gateway-install) | Download the llama-swap release ai-ctl pins, verify it and make it current |
| [`gateway config`](#gateway-config) | Print the configuration `up` gives llama-swap |
| [`up`](#up) | Start the gateway, and return once it answers |
| [`down`](#down) | Stop the gateway and its models, and return once their processes have ended |
| [`status`](#status) | Show whether the gateway runs, its models and the GPU memory in use |
| [`logs`](#logs) | Print the gateway's log, or stream one model's output |
| [`guard`](#guard) | Start a model's server once the machine's RAM holds it; the gateway's configuration runs it |
| [`bench run`](#bench-run) | Measure a chat model, of llama-server or Basalt, the running gateway serves |
| [`bench list`](#bench-list) | List the saved runs |
| [`bench compare`](#bench-compare) | Set saved runs side by side |
| [`completions`](#completions) | Print a shell completion script |

## Conventions

### Global Options

| Option | Effect |
|---|---|
| `-h`, `--help` | Print the help of ai-ctl or of the command it follows |
| `-V`, `--version` | Print ai-ctl's version; top level only |

`ai-ctl help <command>` prints the same help as `ai-ctl <command> --help`.

### Output

A command prints its result on stdout, and its progress, warnings (`warning: …`) and errors
(`error: …`) on stderr: `ai-ctl gateway config > swap.yaml` or `ai-ctl doctor --json | jq` capture
the result alone. `doctor` colours its output only on a terminal, and never when `NO_COLOR` is set
to a non-empty value.

### Exit Status

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | An error, printed on stderr as `error: …` with its causes; for `doctor`, at least one check failed; for `build outdated`, a project's releases could not be read, and for `build update`, a project failed, each with its cause on stdout and the other projects still done |
| `2` | The command line is invalid: an unknown command or option, a missing argument, a value out of range |
| `3` | `status` only: no gateway runs |
| `4` | `build outdated` only: a project has something to build |
| `78` | `guard` only: the machine's RAM does not hold the model |

### Environment

| Variable | Use |
|---|---|
| `XDG_CONFIG_HOME` | Base of the configuration directory, `$XDG_CONFIG_HOME/ai-ctl`; default `~/.config` |
| `XDG_DATA_HOME` | Base of the data directory, `$XDG_DATA_HOME/ai-ctl`; default `~/.local/share` |
| `XDG_STATE_HOME` | Base of the state directory, `$XDG_STATE_HOME/ai-ctl`; default `~/.local/state` |
| `HOME` | The defaults above; an `XDG_*` variable counts only when it holds an absolute path |
| `NO_COLOR` | Non-empty: `doctor` prints without colours |
| `PATH` | Where the programs ai-ctl runs are found, such as `nvcc`, `cmake`, `git`, `curl` and `podman` |

Every command but `completions` fails when neither the `XDG_*` variable nor `HOME` is an absolute
path.

### Files

| Path | Written by | Content |
|---|---|---|
| `~/.config/ai-ctl/inventory.toml` | `init` | The inventory: backends, models, flags, the gateway's address |
| `~/.local/share/ai-ctl/sources/<project>/` | `build` | The project's git clone; for Basalt, whose build writes there, with the last binary built, until the next build |
| `~/.local/share/ai-ctl/work/<project>/` | `build` | The CMake build tree: removed after a build that installs, kept after one that fails, until the next build |
| `~/.local/share/ai-ctl/builds/<project>/<id>/` | `build` | One build: its binary, `build.json`, `build.log`, and `patches/`, a copy of each patch its recipe applied to the sources; for Basalt, `bin/basalt`, the files of the sources its server reads, and `python/`, its own Python |
| `~/.local/share/ai-ctl/builds/<project>/current` | `build`, `build use` | Link to the current build |
| `~/.local/share/ai-ctl/llama-swap/v<N>/llama-swap` | `gateway install` | One llama-swap release |
| `~/.local/share/ai-ctl/llama-swap/current` | `gateway install` | Link to the current release |
| `~/.local/share/ai-ctl/bench/<run>.json` | `bench run` | One saved run |
| `~/.local/state/ai-ctl/api-key` | `up` | The API key every client of the gateway sends, readable by the user only |
| `~/.local/state/ai-ctl/digests.json` | `up`, `status`, `doctor`, `gateway config`, `bench run` | The SHA-256 of each file of a model that embeds, with the inode, the size and the time of change it was read at; removed, it is written again |
| `~/.local/state/ai-ctl/gateway/gateway.json` | `up` | The running gateway's record: PID, binary, address |
| `~/.local/state/ai-ctl/gateway/hold.json` | `down --hold` | What keeps the gateway stopped: its reason and its date; removed by `up --lift-hold` |
| `~/.local/state/ai-ctl/gateway/llama-swap.yaml` | `up` | The configuration the gateway runs |
| `~/.local/state/ai-ctl/gateway/starts.json` | `guard` | The models the guard checked and started in a scope, each with its PID, its start time and its `ram_mib`; `starts.lock` beside it is the lock a check holds |
| `~/.local/state/ai-ctl/gateway/audiocpp/<model>.json` | `up` | The configuration an `audiocpp_server` model's server reads |
| `~/.local/state/ai-ctl/gateway/activity.sqlite` | llama-swap | A line a request, its model, duration and tokens, kept from one `up` to the next ([gpu/llama-swap.md](gpu/llama-swap.md#what-llama-swap-offers)); beside it while the gateway runs, SQLite's `-wal` and `-shm` files |
| `~/.local/state/ai-ctl/logs/gateway.log` | `up` | The gateway's output and its models'; the previous run's is `gateway.log.1` |
| `~/.local/state/ai-ctl/logs/build-<project>.log` | `build` | The output of CMake and the compilers of the last build |

The state directory and every directory under it are created at mode 0700.

### Concurrency

Four locks keep two ai-ctl processes apart. A command that finds one of the first three taken
fails at once, saying what the other ai-ctl is doing, as that one wrote it in the lock's file; it
never waits. The guard waits for the fourth, so that two models starting at once are checked one
after the other ([gpu/ram.md](gpu/ram.md)).

| Lock | Taken by |
|---|---|
| The builds' | `build`, `build update` during each build, `build use`, `build prune` |
| The gateway's | `up`, `down`, `build prune`, `build --force` and `build update` while they install over a build, and `status` while it removes a stale record |
| llama-swap's releases' | `gateway install` |
| The starts', `gateway/starts.lock` | `guard`, while it checks a start against the RAM, and records it when the model runs in a scope |

## init

```text
ai-ctl init --models-dir <DIR>
```

Writes the inventory to `~/.config/ai-ctl/inventory.toml`, with `models_dir` set to the absolute path
of `DIR` and `ram_reserve_mib` to an eighth of the machine's RAM, rounded up to the GiB
([gpu/ram.md](gpu/ram.md#the-reserve)), then prints its path and the next step. It serves no model:
its comments give one example for each engine, a backend and a model, and one of a model for search,
on the backend of llama.cpp's example, each with the cards it runs on, its download and its budgets, to
uncomment or to follow. `up` starts on it as it is.

| Option | Value | Default | Meaning |
|---|---|---|---|
| `--models-dir` | `DIR`, a path | required | Directory holding the models' files, GGUF, safetensors or ggml, one subdirectory per model; it must exist |

`init` never overwrites an installed inventory: it refuses when the file exists, and names the
target of a link that points nowhere. Edit the installed inventory, or move it away to install a new
one. It fails too when the machine's RAM cannot be read.

```bash
ai-ctl init --models-dir ~/models
```

## doctor

```text
ai-ctl doctor [--json]
```

Checks everything the stack needs on this machine and prints one line per check with its status,
`ok`, `warn`, `fail`, or `skip` when something it depends on is absent, and the command that fixes
each problem. `doctor` never installs anything and never runs `sudo`. The sections
are GPU and driver, Toolchain, Containers (image backends only), Power, RAM, Builds, Inventory and
Gateway; the [README](../README.md#diagnose-the-machine) lists each section's checks. Builds and
Inventory cover every backend kind: the build of each project a model runs on, and each model's
files as its server reads them. Inventory's Flags check warns of each flag, in a `[defaults.<kind>]`
table, a model's `files` or its `flags`, that is none of the long options ai-ctl read in its server
at one release of its project, which the [README](../README.md#the-inventory) names: such a flag
may be misspelled, or newer than that release, and could move the server or replace its model; the
warning names the flag, its table and the release.
Toolchain checks `uv` when a model runs on a build of Basalt, the
one whose making needs it, and the card runs it. The checks judge the machine's own card: GPU fails
on one older than the RTX 20 series, which ai-ctl does not support, and Toolchain, Builds and
Gateway configuration are then skipped; CUDA toolkit fails on a toolkit that does not compile for
the card; Builds reports a build made for another card and the models on an engine that does not run
on it; Gateway configuration fails on a model whose `vram_mib` exceeds its usable memory, its build
installed or not, and warns of each model that embeds a file of which cannot be hashed, whose vectors
then have no identity ([gpu/llama-swap.md](gpu/llama-swap.md#what-each-model-can-do)). Gateway also fails while a model on a native build of llama.cpp would apply a
configuration file of llama.cpp's own, `/etc/llama.cpp/config.ini` or the user's, on which `up`
refuses to start ([security.md §3](security.md#3-the-api-key)).
Power warns when `nvidia-powerd`, the daemon of NVIDIA's Dynamic Boost on a laptop, is enabled and
does not run, and skips it where no such service is enabled
([toolchain.md](toolchain.md#power-and-display)).
RAM follows the machine's own: it proposes an eighth of it to an inventory that
sets no `ram_reserve_mib`, gives the commands that have `earlyoom` act at a tenth of it, and warns
of an `earlyoom` that acts before the RAM available falls to the reserve
([gpu/ram.md](gpu/ram.md#the-reserve)).

| Option | Default | Meaning |
|---|---|---|
| `--json` | off | Print the checks as JSON instead of text |

The JSON object holds `healthy`, `true` when no check fails; `summary`, the count of each status
(`ok`, `warn`, `fail`, `skip`); and `sections`, each with its `name` and `checks`, each check with
its `name`, `status`, `detail` and `remedy`.

Exit status: `1` when any check fails; warnings leave it at `0`.

```bash
ai-ctl doctor
ai-ctl doctor --json | jq '.sections[].checks[] | select(.status == "fail")'
```

## gateway

```text
ai-ctl gateway <install|config>
```

### gateway install

```text
ai-ctl gateway install
```

Installs the llama-swap release this ai-ctl pins, `v287`, and no other: llama-swap is updated only
through ai-ctl's pin, whatever release is current, behind or ahead of it. Downloads the release's
Linux x86_64 archive from GitHub with `curl`, HTTPS only, checks its SHA-256 against the digest
ai-ctl carries for it, the only source of trust, unpacks the `llama-swap` binary, runs it
(`-version` must name the release), installs it and makes it current. The steps go to stderr; the
release installed to stdout. Nothing is installed when a step fails. Each release's directory
records the digest its archive was checked against, `archive.sha256`: the pinned release installed
already against the pinned digest becomes current again without a download; one whose directory
holds no record or another digest, as that of a release installed by hand, is downloaded and
checked again. The output names the
current binary and the release it replaces. It takes no option.

```bash
ai-ctl gateway install
```

### gateway config

```text
ai-ctl gateway config
```

Prints, without starting anything, the YAML configuration `up` gives llama-swap, generated from the
inventory. Each model gets one entry. Its command starts with this ai-ctl's [`guard`](#guard), which
checks the machine's RAM and, for a native build of llama.cpp, that no configuration file of
llama.cpp's own exists, then runs the model's server from the current build
of its backend's project, or from the backend's image for `llama-server`. The server listens on
`127.0.0.1` and the port llama-swap gives it, `${PORT}`, with the model's files, its kind's
defaults and its flags. ai-ctl adds to each kind's command:

| Kind | Added |
|---|---|
| `llama-server` | `--alias <model>`, `--metrics`, and the model's `--ctx-size`; for a model that embeds, what keeps it on the CPU and gives one text its whole window, its kind's defaults left out ([llm/llama-cpp.md §3](llm/llama-cpp.md#3-arguments-behind-the-gateway)) |
| `whisper-server` | `--inference-path /v1/audio/transcriptions`, the route llama-swap forwards; `--language auto`, unless a table sets `language` |
| `sd-server` | `--eager-load`, so that it reads every weight before it listens, its readiness check then holding the load; `--api-key-file <file>`, the file `up` keeps the key in |
| `audiocpp_server` | `--config <file>` and `--no-ui`: the file is the JSON `up` writes, `~/.local/state/ai-ctl/gateway/audiocpp/<model>.json`, with the model's `family`, `task`, `mode`, path, `session_options` and voices, loaded at start; the entry carries its content as a comment |
| `basalt` | `serve --python python/bin/python3`, the build's own Python, which `basalt serve` reads from the build's directory; `--alias <model>`, `--api-key-file <file>`, the model's `--max-context` from its `ctx_size`, `--health-loading 503`, so that `/health` answers 503 until the model is loaded, and `--image-remote-only`, so that a request names no file of the machine; `PYTHONNOUSERSITE=1` and an empty `PYTHONPATH` and `PYTHONHOME` in its environment, so that its Python imports none of the user's own packages |

Each entry's readiness check is its server's `/health`, and `/` for `sd-server`, which has no
other route open without the key. The key reaches each server as `LLAMA_API_KEY` in its
environment, never in the file; `sd-server` and `basalt` read it from the key file
([security.md §3](security.md#3-the-api-key)). When the inventory holds an `sd-server` model, the
configuration also sets llama-swap's `upstream.ignorePaths`, so that the poll of a job, `GET
/upstream/<model>/sdcpp/v1/jobs/<id>`, never starts a stopped model
([stable-diffusion-cpp.md §2](image/stable-diffusion-cpp.md#2-serving)). Each entry takes its model's `vram_mib` from the
`capacity` router's one pool, the GPU's usable memory less the inventory's `vram_margin_mib`, and
llama-swap runs models of any kind together while their budgets fit in it; a model whose budget
exceeds the pool, but not the GPU's usable memory, takes all of it, and runs alone, and one that
embeds, on the CPU, takes nothing of it
([stack.md §3.3](stack.md#33-server-and-gateway-arguments)). Each entry declares what its model
can do, its `capabilities` — what it reads and writes, whether it calls tools or embeds, the context
of one request —, and for a model that embeds what its vectors are, its `metadata`, from its kind
and its entry, which llama-swap shows clients in `/v1/models` before any
model is loaded ([gpu/llama-swap.md](gpu/llama-swap.md#what-each-model-can-do)). That `metadata`
holds the SHA-256 of the files of a model that embeds: `sha256sum` reads each whole the first time a
command generates the configuration, `up`, `status` and `doctor` among them, and again once the file
changed, its digest kept in `digests.json` meanwhile. The configuration
sets llama-swap's `store.path` to `activity.sqlite` in the gateway's directory, where llama-swap
keeps a line a request from one `up` to the next
([gpu/llama-swap.md](gpu/llama-swap.md#what-llama-swap-offers)). Each server's options and routes are in its document:
[llm/llama-cpp.md](llm/llama-cpp.md#3-arguments-behind-the-gateway), [llm/basalt.md](llm/basalt.md#2-arguments-behind-the-gateway),
[whisper-cpp.md](audio/whisper-cpp.md), [stable-diffusion-cpp.md](image/stable-diffusion-cpp.md),
[audio-cpp.md](audio/audio-cpp.md).

It fails when the inventory is missing or invalid, when a backend in use has no current build,
one not installed, one that cannot be read or one made without a patch its recipe now applies, one
of its CMake options at its value or its Python, with `ai-ctl build use <project> <id>` first when a build of the current
build's release or a later one, or of any release for a build from a commit or with no current
build, is installed, holds each of them and was made for the machine's card, the newest such release named, then the commands that build it again: `ai-ctl build <project> --ref <ref> --force`, `<ref>` its
release or, for a build from a commit, its full commit, which builds under the release's id once
a release tags it, or `ai-ctl build <project>` at the newest release when its project withdrew
the release or the recipe's patches, rebased since onto a newer one, no longer apply to it; for
a current build that cannot be read, `<ref>` is its id, its commit unreadable with it, and a
build from a commit needs its full commit there once ai-ctl's clone of the project no longer
holds the commit; when a path or value contains `${`, which llama-swap would read as a
macro, or a control character, a line separator, U+FFFE or U+FFFF, which llama-swap's YAML
parser refuses, or a path is not UTF-8, when the gateway's directory holds a `?`,
where llama-swap's SQLite driver would end the path of its activity store, when the GPU cannot be read, since the models
are sized to its memory, or when the inventory's `vram_margin_mib` leaves the pool nothing of it. It
fails too on a card older than the RTX 20 series, whatever the models run on, and on what the card
cannot run: a model whose `vram_mib` exceeds the GPU's usable memory, a
model on an engine that does not run on the card, as Basalt on any but an RTX 50, and a current build
made for another card, with the commands that build it again. The error lists every value the
configuration cannot hold and every model past the card's memory. When a build is missing or
refused, or an engine does not run on the card, the models past the card's memory are named first,
alone.

llama-swap's `-validate` also checks that the store's directory exists and can be written: it
refuses the configuration on a machine where no `ai-ctl up` has made the gateway's directory yet.

```bash
ai-ctl gateway config > /tmp/swap.yaml
# The configuration reads the key from this variable; any value validates.
AI_CTL_API_KEY=x ~/.local/share/ai-ctl/llama-swap/current/llama-swap -validate -config /tmp/swap.yaml
```

## up

```text
ai-ctl up [--lift-hold]
```

Writes the generated configuration and starts the current llama-swap on the inventory's `listen`
address, `127.0.0.1:8080` by default, detached in its own process group, then returns once its
`/health` answers. It prints the address, the release, the PID, the models with `preload = true`
the gateway loads in the background, and the log's path. A model that did not load that way
leaves `failed to preload model <id>: not ready` in the log
([gpu/llama-swap.md](gpu/llama-swap.md#what-llama-swap-offers)). A gateway paused before `down`
comes back paused, its store keeping the pause: the models `up` names do not load, each leaving
`preload: skipping model <id>: all inference is paused`, or `model inference is paused` for a
model paused alone, and every request answers 503 until `POST /api/models/resume` or the UI's
resume. The first `up` creates the API key.

| Option | Default | Meaning |
|---|---|---|
| `--lift-hold` | off | Start a gateway that [`down --hold`](#down) keeps stopped, and remove its hold once the gateway answers, or at once when it already runs and answers. A start that fails leaves the hold; without a hold, the option changes nothing |

Before starting, `up` pulls the images the models run on, and refuses when:

- a hold stands, a gateway still running or not, unless `--lift-hold` is given: the error gives its
  reason, its date and the command that lifts it;
- the inventory, a build or llama-swap is missing, or the current llama-swap is older than v267,
  the first to read the `capacity` router the configuration runs the models on;
- the current llama-swap is the pinned release but its directory records no check against the
  pinned digest, or another release whose directory records no check by an ai-ctl that pins it,
  as that of a release installed by hand, naming `ai-ctl gateway install`;
- a backend in use runs a build made for another card, or without a patch its recipe now applies, one
  of its CMake options at its value or its Python, with the commands that build it again, as `gateway config` gives them;
- the GPU cannot be read, since the models are sized to its memory, or is older than the RTX 20 series;
- a model is on an engine that does not run on the card, as Basalt on any but an RTX 50;
- the inventory gives a configuration `gateway config` refuses, such as a `${` in a flag, a model
  whose `vram_mib` exceeds the GPU's usable memory, or a margin that leaves the models none of it;
- the address is taken; the error says to change the API key when the program that holds it is
  unknown, since it may have taken the key from a client while the gateway was down
  ([security.md §3](security.md#3-the-api-key));
- the key file holds no key its servers read alike, such as one after a blank first line; the
  error says what to write in it ([security.md §3](security.md#3-the-api-key));
- processes an earlier gateway left still run, on the GPU or, for a model that embeds, on the CPU: a
  model started now would not find its memory, or its port; `status` names them, with the `kill`
  command that ends them;
- another gateway of ai-ctl's runs a server, such as one started with an `XDG_STATE_HOME` of its own,
  for the same reason: the error names that gateway's PID and gives no `kill`, the server being in use.
  `ai-ctl down` under the same `XDG_STATE_HOME` stops it. A server in a container cannot be told so, and
  is said to be left ([status](#status));
- a model runs natively and the user's systemd does not answer, as from cron or a session without
  `$XDG_RUNTIME_DIR`: each native server runs in a scope the guard makes through it
  ([gpu/ram.md](gpu/ram.md)), and the error says to run `up` from a login session;
- a model runs on a native build of llama.cpp and a configuration file of llama.cpp's own exists,
  `/etc/llama.cpp/config.ini` or `llama.cpp/config.ini` under `$XDG_CONFIG_HOME`, `~/.config` by
  default: llama-server v1.2.0 applies it before its command, so that an `api-key` in it is a
  second key; the error names the file to remove or rename, and the guard refuses each start of
  such a model on a file written since ([security.md §3](security.md#3-the-api-key)).

Before it starts llama-swap, `up` prints a warning, and starts all the same, for each flag of the
inventory that is none of those ai-ctl read in its server, as [`doctor`](#doctor)'s Flags check
words it, for a current llama-swap behind the pinned release or ahead of it, as `doctor`'s
llama-swap check words it, with the commands that replace it, `ai-ctl gateway install`, then
`ai-ctl down` and the same `up` again ([security.md §7](security.md#llama-swap-releases)), for each model
that embeds a file of which cannot be hashed, whose vectors then have no identity, as `doctor`'s
configuration check words it, and for each image named by its tag only
([security.md §7](security.md#container-images)). A file that cannot be hashed is warned of on a
running gateway too, whose configuration becomes another once a file can no longer be hashed, or can
be since the start, as a model downloaded meanwhile.

On a running gateway, `up` does nothing when the configuration, address and release are unchanged,
its binary not replaced since it started, and its `/health` answers, and refuses otherwise: `down`,
then `up`, applies a changed inventory, build or release, or the configuration of another ai-ctl,
which names its own path as each model's guard, runs the binary `gateway install` checked
again, and restarts a recorded gateway that does not answer; that error quotes the
log's last lines. A gateway that never answers is stopped and its record removed; one that
outlives the stop stays recorded. A gateway that exits or is stopped so may leave a server it had
started: the error names it, with the `kill` command that ends it. An answer on the address counts only from the socket of the
llama-swap `up` started: another program that took the address meanwhile is not taken for the
gateway.

`up` records the gateway, `gateway.json`, right after it starts llama-swap; a record it cannot
write stops that llama-swap. A Ctrl-C or a kill of `up` in between, the time of one file's write
and rename, leaves an llama-swap that ai-ctl does not know: `down` and `status` say no gateway
runs, and the next `up` refuses the address as taken by another program. Once it runs a model,
`status`, `doctor` and `down` name that model's server as run by another gateway, with the
llama-swap's PID and no way to end it. `pgrep -af llama-swap` tells it from another gateway's:
ai-ctl's own release under `~/.local/share/ai-ctl/llama-swap/`, its `-config` in this gateway's
directory, `~/.local/state/ai-ctl/gateway/`. `kill <PID>` ends it, with its models; the key needs no
change for it, since that llama-swap is the gateway the key was made for.

## down

```text
ai-ctl down [--hold <reason>]
```

| Option | Default | Meaning |
|---|---|---|
| `--hold <reason>` | none | Keep the gateway stopped, for this reason, until `ai-ctl up --lift-hold`: `up` refuses meanwhile |

Asks llama-swap to unload every model, which cuts short a generation in flight, stops it with
SIGTERM, then SIGKILL after 40 s, and returns once the gateway's processes have ended: those on the
GPU, the servers the guard started, on the CPU too, and those a request started while llama-swap
stopped. It prints the PID stopped and the GPU memory released, or `No gateway running`, which is
not an error; the processes an earlier gateway left are then named in a warning, and those another
gateway runs in one of their own, with no `kill`. `down` never waits for the latter, a server in a
container aside, which cannot be told so ([status](#status)). A process still
there after 30 s is an error that names it, with the `kill` command that ends it: ai-ctl never stops
a backend itself. While the GPU cannot be read, a container left on it is not seen, which `down`
warns of. A server run by hand is neither waited for nor named. `down` stops only the recorded
gateway: one an interrupted `up` left without its record is ended by hand, as the `up` section says.

A hold tells a stop meant to last, such as for a program that needs the whole card, from any other: a
client that starts the gateway when it finds it stopped is refused. `down --hold` records it before
it stops anything, on a gateway already stopped too, so that no `up` slips in between and an
interrupted `down` leaves it. It never expires. A second `down --hold` is refused while one stands,
with its reason, and stops nothing; `down` alone stops what still runs and leaves the hold. While it
stands, `status`, `doctor`, `bench run` and `logs` give `ai-ctl up --lift-hold` as the command that
starts the gateway.

## status

```text
ai-ctl status [--json]
```

Prints whether the gateway runs, its address and PID, its models and their state, and the GPU
memory in use, with the share the gateway's models hold. A model llama-swap takes for ready whose
server holds none is said to hold no model, with the `ai-ctl logs` command that shows why, as a
model on Basalt whose server refused to load it again after its start
([llm/basalt.md §1](llm/basalt.md#1-the-engine)). `status` asks each ready model's own server, on
its port and without the key. It also says when the inventory, a build, a file of a model that embeds
or llama-swap changed since the gateway started, or another ai-ctl started it, and lists the
processes an earlier gateway left running, with the `kill` command that ends them, then those another
gateway runs, each with that gateway's PID and no `kill`. A native server is another gateway's while
one of its parent processes is a llama-swap `gateway install` installed, other than the gateway
`status` reads; one in a container, whose parent is podman's `conmon`, cannot be told so, and reads as
the running gateway's, or as left when none runs. A hold that keeps
the gateway stopped is shown with its date, its reason and the command that lifts it; one that cannot
be read is an error. Its last lines
tell the machine's RAM ([gpu/ram.md](gpu/ram.md)): what is available, what the guard keeps for the rest of the machine, what
each model the guard checked and started in a scope holds of the RAM it declares, and what
protection is missing, the inventory's reserve or `earlyoom`. A model is checked only when it
declares its `ram_mib` and the inventory its `ram_reserve_mib`; one in a container is checked but
runs in no scope, and is not listed.

| Option | Default | Meaning |
|---|---|---|
| `--json` | off | Print the same reading as one JSON document instead of text |

Exit status: `0` when the gateway runs, `3` when it does not, as text or as JSON; `1` on an error,
with nothing on stdout.

The JSON document, with the gateway running:

```json
{
  "running": true,
  "gateway": {
    "pid": 4242,
    "listen": "127.0.0.1:8080",
    "url": "http://127.0.0.1:8080",
    "models": [{ "id": "qwen3-4b", "state": "ready", "loaded": null }],
    "configuration": { "state": "current", "reason": null },
    "gpu_mib": 5618
  },
  "gpu": { "used_mib": 5640, "usable_mib": 24043 },
  "leftovers": [],
  "hold": null,
  "ram": {
    "available_mib": 43738,
    "reserve_mib": 8192,
    "models": [{ "id": "qwen3-4b", "ram_mib": 1372, "held_mib": 343 }],
    "earlyoom": "acts"
  }
}
```

| Field | Value |
|---|---|
| `running` | Whether the gateway runs, as the exit status says |
| `gateway` | The running gateway; `null` when it is stopped |
| `gateway.pid` | llama-swap's PID, the process that listens on `gateway.listen` once it has bound it |
| `gateway.listen` | The address the gateway listens on |
| `gateway.url` | That address as a URL |
| `gateway.models` | Each model it runs, its `id` and its `state` as llama-swap gives it, such as `starting`, `ready` or `stopping`; `[]` when none is loaded, `null` when the gateway's API did not answer |
| `gateway.models[].loaded` | Whether a `ready` model's server says it holds its model: `false` for Basalt once it refused to load it, its requests then answered 503 with the reason; `null` when the server tells nothing of it, as every other kind's, or for a model not `ready`; `null` too when its server could not be read within 1 s, with a warning on stderr |
| `gateway.configuration` | Its `state`: `current`; `outdated` when the inventory, a build, a file of a model that embeds or llama-swap changed since the gateway started, or another ai-ctl started it, such as a release beside a development build, the configuration naming that ai-ctl as each model's guard; `unknown` when that cannot be worked out, with why in `reason`, `null` otherwise |
| `gateway.gpu_mib` | The GPU memory the gateway's processes hold, `0` when they hold none; `null` when the GPU or the driver does not tell |
| `gpu` | `used_mib` and `usable_mib`; `null` when the GPU cannot be read |
| `leftovers` | The processes an earlier gateway left running and those another gateway runs, `up` starting beside neither: each with its `pid`, its `name`, its `mib` of GPU memory, `null` when the driver does not tell and for a server on the CPU, and `gateway_pid`, the PID of the gateway that runs it, `null` once that gateway is gone |
| `hold` | What keeps the gateway stopped: the `reason` given to `down --hold`, and `since`, its date in UTC, such as `2026-10-09T18:02:11Z`; `null` when no hold stands. While one does, `up` refuses to start |
| `ram` | The machine's RAM; `null` when it cannot be read, with a warning on stderr |
| `ram.available_mib` | What programs can still take without swapping |
| `ram.reserve_mib` | The inventory's `ram_reserve_mib`; `null` when it sets none, no start then being checked, or when it cannot be read |
| `ram.models` | Each running model the guard checked and started in a scope, which needs its `ram_mib` and the inventory's `ram_reserve_mib`, a model in a container never listed: its `id`, its `ram_mib`, and `held_mib`, the anonymous and shared memory its scope holds; `null` when they cannot be read |
| `ram.earlyoom` | `acts` when it runs and ignores the swap; `waits_for_swap`; `stopped`; `missing`; `null` when it cannot be told |

A client can rely on the exit status, `running`, `gateway.pid`, `gateway.listen` and `gateway.url`.
`status` reads the gateway's record and whether its PID still runs llama-swap, and does not look at
the socket: a program can check from these fields that the gateway's PID holds the listening
socket before it sends the key. A field is added, never renamed or removed without a version of ai-ctl that says so
in `CHANGELOG.md`. Warnings, and the removal of a stale record, stay on stderr.

`up`, `down` and `status` remove the record of a gateway that has exited, and say so on stderr.
`status` observes without the gateway's lock, so it never makes an `up` or a `down` wait; it takes
the lock only to remove such a record, and leaves the record, with a warning, while another ai-ctl
holds it.

## logs

```text
ai-ctl logs [-f] [MODEL]
```

Without `MODEL`, prints the gateway's log, `logs/gateway.log`, which holds the output of every
model since the last `up`. With `MODEL`, streams that model's output from the running gateway:
what the gateway kept of it in memory, then its live output, until Ctrl-C or the gateway stops.

| Argument | Default | Meaning |
|---|---|---|
| `MODEL` | none | A model ID of the inventory; needs a running gateway |

| Option | Default | Meaning |
|---|---|---|
| `-f`, `--follow` | off | Keep printing the gateway's log as it grows, until the gateway stops; a `MODEL` stream follows always |

`logs` fails when the gateway has never run, since there is no log yet. A follow ends with a line
on stderr: the gateway stopped, no gateway ran, or a new `up` replaced the log, which
`ai-ctl logs -f` follows again. A reader that leaves, as in `ai-ctl logs | head`, ends `logs`
without an error.

```bash
ai-ctl logs -f
ai-ctl logs qwen3-4b
```

## guard

```text
ai-ctl guard --model <ID> [--ram-mib <MIB> --reserve-mib <MIB>] [--container] [--llama-cpp] -- <COMMAND>…
```

Checks that the machine's RAM holds a model, then replaces itself with the model's server, `COMMAND`, in
a systemd scope of its own ([gpu/ram.md](gpu/ram.md)). With `--llama-cpp` it first refuses the start
while a configuration file of llama.cpp's own exists, which llama-server would apply before
`COMMAND`'s options ([security.md §3](security.md#3-the-api-key)). The gateway's configuration runs it at
the head of each model's command; `--help` does not list it.

| Option | Default | Meaning |
|---|---|---|
| `--model` | required | The model's ID, which names the scope and the refusal |
| `--ram-mib` | unchecked | The RAM the model declares, its `ram_mib`; needs `--reserve-mib` |
| `--reserve-mib` | unchecked | The RAM kept for everything that is not a model, `ram_reserve_mib`; needs `--ram-mib` |
| `--container` | off | `COMMAND` runs a container: checked, then run as it is, in no scope |
| `--llama-cpp` | off | `COMMAND` runs a native build of llama.cpp: not started while `/etc/llama.cpp/config.ini` or the user's `llama.cpp/config.ini` exists; the configuration gives it for each model on such a build |

Exit status: the server's own once it runs; `78` when the RAM left does not hold the model; `1` when the
RAM, the records or the user's systemd cannot be used, and when `--llama-cpp` finds a configuration file
of llama.cpp. Each refusal is one line on stderr, which llama-swap writes to the gateway's log.

## bench

```text
ai-ctl bench <run|list|compare>
```

### bench run

```text
ai-ctl bench run [--repeat <N>] [--scenario <SCENARIO>]… <MODEL>
```

Measures a chat model, of llama-server or Basalt, the running gateway serves, through the gateway, with the protocol
of [docs/bench.md](bench.md), and saves the run. Each request measured is printed on stderr as it
is measured, but the overhead's, printed every ten requests each way; the unmeasured request
that comes before each fresh request, and before the overhead's, is not
([bench.md](bench.md#how-a-measure-is-taken)). The run's tables go on stdout, then the saved run's
id and path.

| Argument | Meaning |
|---|---|
| `MODEL` | Model ID, as the inventory names it |

| Option | Value | Default | Meaning |
|---|---|---|---|
| `--repeat` | `N`, 1 or more | `5` | How many times each measure is made |
| `--scenario` | `SCENARIO`; repeatable | every scenario | Run only this scenario; repeat the option for several |

| Scenario | Measures |
|---|---|
| `depth` | Generation at 8K, 32K and 64K tokens of context and at the context's limit |
| `prefill` | The prefill of a fresh 40K-token prompt and the time to its first token |
| `session` | Sessions of 10 turns, the history sent back at each: the time to the first token and the tokens taken from the cache, turn by turn |
| `overhead` | The same short request through the gateway and straight to the model's server, 50 times each way |

A run refuses to start unless the gateway runs the configuration this ai-ctl gives from the
inventory and the current builds, which needs the GPU read, since the models are sized to its memory. A model that
embeds is refused, answering no chat. A model whose
context cannot hold a session's last turn, about 23K tokens, is
refused the `session` scenario: a run that includes it, as one of every scenario does, ends once the
model is loaded, before any measure, and `--scenario` runs the others. The first request loads the model:
when it fails, the error names `ai-ctl logs`, which gives why a model did not start, such as too
little RAM ([gpu/ram.md](gpu/ram.md#when-a-start-is-refused)). A request that fails ends the run:
the scenarios completed before it are printed and saved as the run, then the command fails with
the request's error. A run that cannot be saved is printed, then fails the command. The run is
saved after each scenario as well, so a run stopped by Ctrl-C keeps the scenarios it completed.
Every run also reads the GPU every 250 ms and checks speculative decoding's drafts against
the server's `/metrics`. On Basalt, each fresh prompt empties first the conversations Basalt parked
in RAM, and on disk where `conversation-cache-disk-mib` is set, of every model it has loaded, and a
reply may end before the tokens asked ([bench.md](bench.md#basalt)).

```bash
ai-ctl bench run my-model
ai-ctl bench run my-model --repeat 10 --scenario depth --scenario prefill
```

### bench list

```text
ai-ctl bench list
```

Lists the saved runs, oldest first, with each one's source (the build, or the image), repetitions
and scenarios. A run that cannot be read is listed with the reason.

### bench compare

```text
ai-ctl bench compare <RUN> <RUN>…
```

Sets saved runs side by side, one table per measure. With two runs, a last column gives the
second's change from the first. Before the measures, it lists what differs between the runs: their
command lines, their machines, and the versions of ai-ctl that made them, two of which may take a
measure differently, as the changelog says of each.

| Argument | Meaning |
|---|---|
| `RUN` | Two or more saved runs, as `bench list` names them; the first is the reference |

```bash
ai-ctl bench compare 20261011T154305Z-my-model 20261011T171210Z-my-model
```

## completions

```text
ai-ctl completions <SHELL>
```

Prints a completion script for a shell. It needs no inventory, build or environment, and works on
any machine.

| Argument | Values |
|---|---|
| `SHELL` | `bash`, `elvish`, `fish`, `powershell`, `zsh` |

```bash
ai-ctl completions bash > ~/.local/share/bash-completion/completions/ai-ctl
ai-ctl completions zsh  > "${fpath[1]}/_ai-ctl"
ai-ctl completions fish > ~/.config/fish/completions/ai-ctl.fish
```

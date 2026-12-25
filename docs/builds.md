# Native Builds

ai-ctl compiles each backend's server from its project's sources, `ai-ctl build`, for the machine's
card, and keeps its builds side by side, one of them current. This document gives
`build` and its subcommands, `outdated`, `update`, `list`, `use` and `prune`, with each project's
recipe. The conventions every command follows — its output, exit status, environment, files and
locks — and the other commands are in [commands.md](commands.md); the toolchain a build needs is in
[toolchain.md](toolchain.md).

## build

```text
ai-ctl build [--ref <REF>] [--force] [--jobs <N>] <PROJECT>
ai-ctl build <outdated|update|list|use|prune> …
```

Compiles a project from its sources for the architecture of the machine's card, and installs the
result as a new build that becomes the current one. The progress goes to stderr, rewritten in
place on a terminal; the build's id, commit, CUDA toolkit, host compiler and duration to stdout,
with the patches applied, the Python it installed, the current binary's path and the build it
replaces.

| Argument | Meaning |
|---|---|
| `PROJECT` | Project to build: one with a recipe in ai-ctl, in the table below |

| Option | Value | Default | Meaning |
|---|---|---|---|
| `--ref` | `REF` | `latest` | Git tag, branch or commit to build; `latest` is the newest release tag, in the form the table below gives |
| `--force` | — | off | Build again a build that is already installed |
| `--jobs` | `N`, above zero | one per processor | Parallel compile jobs |

The architecture is read from the card's compute capability, which `doctor` shows, and `build.json`
records it as `CMAKE_CUDA_ARCHITECTURES`:

| Cards | Compute capability | Architecture |
|---|---|---|
| RTX 20 | 7.5 | `75-real` |
| RTX 30 | 8.6 | `86-real` |
| RTX 40 | 8.9 | `89-real` |
| RTX 50 | 12.0 | `120a-real` |

ai-ctl supports no card older than these, for which CUDA 13 no longer compiles: `build`, `up` and
`gateway config` refuse it, whatever the toolkit and whatever the models run on, and `doctor` fails.

`-real` compiles for that architecture alone, with no PTX the driver could compile for another card:
`doctor`, `up` and `gateway config` refuse a build on a card of another architecture, with the
commands that build it again, since its smoke test, which runs no kernel, passes all the same. The `a` adds the instructions specific to sm_120, such as the FP4
tensor cores.

llama.cpp, whisper.cpp, stable-diffusion.cpp and audio.cpp run on each of these cards; Basalt runs on
the RTX 50 series alone, and `build` refuses it on another card, before any download.

**A build's RAM.** A build runs one compile job per processor unless `--jobs` says otherwise, and its
RAM is that of the jobs running together. As an example, on a machine of 24 threads building for an
RTX 5090 Laptop with CUDA 13.5, 24 jobs:

| Project, at | The build's peak | Its heaviest step |
|---|---|---|
| llama.cpp v1.2.0 | 10.2 GiB | 0.8 GiB |
| whisper.cpp v1.9.6 | 11.5 GiB | 1.1 GiB |
| stable-diffusion.cpp `master-1307-0a45f1e` | 27.1 GiB | 6.8 GiB, one CUDA kernel, `cute_attention.cu` |
| audio.cpp v0.9.9 | 5.6 GiB | 0.9 GiB |
| Basalt v0.11.0 | 12.0 GiB | 1.3 GiB |

The peak is the most anonymous and shared memory the build's processes held together, read four
times a second in a systemd scope of the build's own; the heaviest step is the most resident memory
one of them held in the same readings.

Count half a GiB a job and compare the product with the RAM available, which `ai-ctl status`
gives: when it passes it, lower `--jobs`, as on a machine of 16 GB with many threads. For
stable-diffusion.cpp, count a little under one GiB for each job but one, and 7 GiB for that one,
which its kernel takes whatever the jobs, an RTX 20's architecture included: some 13 GiB with
`--jobs 8`, and 7 GiB with `--jobs 1`. A build short of RAM
has a compiler killed, by the kernel or by `earlyoom`, and fails with the last lines of its log;
nothing is installed, and the same command with fewer jobs builds it.

Each project's recipe:

| Project | Repository, and the submodules built | Release tags | Server | Smoke test | Device listing | Patches |
|---|---|---|---|---|---|---|
| `llama.cpp` | `ggml-org/llama.cpp` | `vX.Y.Z`; its nightly `b<N>` are none | `llama-server` | `--version` prints `version: ` | `--list-devices` | — |
| `whisper.cpp` | `ggml-org/whisper.cpp` | `vX.Y.Z` | `whisper-server` | `--help` names `--inference-path` | — | `api-key.patch`, `reuse-address.patch` |
| `stable-diffusion.cpp` | `leejet/stable-diffusion.cpp`, with `ggml` and CUTLASS, `thirdparty/cutlass` | `master-<N>-<hash>` | `sd-server` | `--version` prints `stable-diffusion.cpp version` | `--list-devices` | `reuse-address.patch`, `wait-for-job.patch`, `z-image-parts.patch` |
| `audio.cpp` | `0xShug0/audio.cpp` | `vX.Y.Z` | `audiocpp_server` | `--version` prints `audio.cpp ` | `--list-devices` | `api-key.patch` |
| `basalt` | `jesdga95/basalt` | `vX.Y.Z`; its test builds `vX.Y.Z-test.…` are none | `basalt`, for the architectures `qwen4exp` and `qwen35` | `doctor` prints `with the packages uv.lock pins` | — | — |

Basalt's server is written in Python, and its build holds all it runs on: the binary in `bin/`, the
files of the sources the server reads, `serve/`, `data/`, `tools/`, `docs/`, which its web console
searches, `pyproject.toml` and `uv.lock`, the licences, and Python 3.13.12 in `python/`, which no other build and no package of the system
shares. `uv` 0.9.30 or newer installs that Python, its PEP 668 mark taken off, since Basalt's `doctor` checks the
versions of the packages only on a Python no package manager claims (v0.11.0), then the packages `uv.lock` pins, wheels only,
each checked against the digest the lock records, the list kept as `requirements.txt`. The smoke
test is `basalt doctor` on that Python, without the packages the user installed for a Python of
their own (`PYTHONNOUSERSITE=1`, `PYTHONPATH` and `PYTHONHOME` left out): at v0.11.0, the driver,
the GPU, cuBLAS, the video input, where a missing FFmpeg is a warning and no failure, the RAM, and
each package at its pinned version; it takes port 0, since it fails on a port in use and its
default is the gateway's. The build takes some 400 MB, and goes whole with `build prune`.

A build passes `doctor`'s GPU and Toolchain checks, `uv`'s with them for Basalt, or is refused with their remedies, then clones
the repository once (`--filter=blob:none`), checks out the commit with the submodules its recipe
names, fetched the same way, none of their own submodules and none the commit does not hold, a submodule a kill left without a commit during its first fetch cloned again, applies the recipe's patches, installs the server's Python for Basalt, ahead of a compile that a
failed download then does not cost, configures a fresh CMake tree with every
compiler named, builds the target, runs the new binary's smoke test, which must exit 0 and print
its text, and its device listing, which must list a CUDA device, and installs it under its id: the
release tag, or the commit's first ten digits. A release's build also takes the options its recipe
sets for a release alone: llama.cpp's `LLAMA_BUILD_IS_DEV=OFF`, with which `--version` prints the
release's version, `1.2.0` at v1.2.0, where a commit no release tags prints `1.2.0-dev`; a commit both forms
tag, such as `b13368`, which `v1.2.0` tags too, is built as `v1.2.0`. Nothing is installed when a step fails: a release one of the patches does not apply to is refused before the
compile, naming the patch, and so is one of Basalt without a file its server reads, such as those before `v0.8.0`, which had no `uv.lock`; a failed compile's error quotes the last lines of
`logs/build-<project>.log`, the other steps' errors their own cause, such as the new binary's
output, and the build tree stays in `work/<project>/` until the next build. A build stopped by a
Ctrl-C or a kill leaves a hidden folder beside the builds, `.staging-<id>-<pid>`, some 200 MB for
Basalt during its compile, which the project's next build removes. A build whose id is
installed already, or whose directory is there but not a readable build, is refused without
`--force`: a release tag given to `--ref` is refused at once, before the checks and the fetch, any
other reference once checked out, since the checkout decides its id. With `--force`, the new build
takes the installed one's place under the same path, so it is refused while the running gateway
serves that build, before the compile and again before the install: the error names `ai-ctl down`.

```bash
ai-ctl build llama.cpp                  # the newest release
ai-ctl build llama.cpp --ref 79e2e74    # a tag, a branch or a commit
ai-ctl build llama.cpp --ref v1.0.0 --force --jobs 8
```

### build outdated

```text
ai-ctl build outdated [PROJECT]
```

Tells where each current build stands, one line per project on stdout: its current build, its
project's newest release and a verdict, then llama-swap's line. It reads and changes nothing, takes
no lock and needs no clone; `doctor`, which stays local and fast, does not make this check. The
newest release comes from `git ls-remote --tags --refs` on the recipe's repository, the tags of the
recipe's form ordered by number, as `build` chooses `latest`.

```text
llama.cpp             v0.9.0               newest v1.0.0               behind
whisper.cpp           v1.9.5               newest v1.9.5               current
stable-diffusion.cpp  master-1024-77b72a2  newest master-1068-fc350be  behind
audio.cpp             v0.9.3               newest v0.9.4               behind
llama-swap            v285                 pinned v285                 current
```

| Argument | Default | Meaning |
|---|---|---|
| `PROJECT` | each project a backend of the inventory builds, in the recipes' order | Only this project, built by the inventory or not; the inventory is not read |

| Verdict | Meaning |
|---|---|
| `current` | At the newest release, or past it, as after a release its project withdrew |
| `behind` | At an older release |
| `not built` | No current build; one a `current` link names but that cannot be read is warned of on stderr, and counts as none |
| `built from a commit` | Built through a `--ref` that no release names, a llama.cpp nightly `b<N>` among them |
| `off its recipe: …` | At the newest release or past it, but built before its recipe applied a patch, set a CMake option or changed its Python, as `doctor` reports it |
| `cannot read its releases: …` | The repository could not be read or holds no release, or ai-ctl has no recipe for the project; the other projects are still told |

Its verdicts read no card: a build made for another one is told by its release alone, `current` at the
newest, and `doctor` reports it with the commands that build it again.

llama-swap's line sets its current release beside the release this ai-ctl pins, and never beside
its project's newest: a newer llama-swap reaches a machine through a release of ai-ctl
([security.md §7](security.md#llama-swap-releases)). Behind the pin, or not installed, it names
`ai-ctl gateway install`, and says when `up` refuses the release for its age, older than v267;
ahead of the pin, the same command, which goes back to it. Whether the release was checked against
a pinned digest is told by `doctor`'s llama-swap check and `up`, never by this line.

Exit status: `0` when each project is `current`; `4` when one is `behind`, `not built`, `built from
a commit` or `off its recipe`; `1` when a project cannot be read, the others printed first, over
`4`. llama-swap's line never changes it.

```bash
ai-ctl build outdated
ai-ctl build outdated llama.cpp
```

### build update

```text
ai-ctl build update [--jobs <N>] [PROJECT]
```

Builds what [`build outdated`](#build-outdated) finds, each project in turn and each as `ai-ctl
build <project>` builds its newest release: the checks, the fetch, the patches, the smoke test.
Each new build becomes the current one, and the build it replaces stays for `build use`, but for a
build off its recipe, which its new build of the same release replaces in place: no other build is
removed. The progress goes to stderr; stdout gets one line per project, built with the build it
replaces, already current, or failed with its cause, then what is left to do.

```text
llama.cpp             built v1.0.0 (was v0.9.0)
whisper.cpp           already current
stable-diffusion.cpp  failed: stable-diffusion.cpp master-1068-fc350be cannot be built: its patch reuse-address.patch does not apply; `--ref` builds a release it applies to: …
audio.cpp             built v0.9.4 (was v0.9.3)
The builds replaced stay installed: `ai-ctl build use <project> <id>` goes back to one.
The running gateway keeps its builds until `ai-ctl down` then `ai-ctl up`.
```

| Argument | Default | Meaning |
|---|---|---|
| `PROJECT` | each project a backend of the inventory builds | Only this project, built by the inventory or not; the inventory is not read |

| Option | Value | Default | Meaning |
|---|---|---|---|
| `--jobs` | `N`, above zero | one per processor | Parallel compile jobs |

A failure stops its project only: a patch that no longer applies, a compile, a smoke test or a
repository that cannot be read is reported and the next project goes on. A project `behind` or
`built from a commit` whose newest release is installed already, which `build use` went back from,
is refused as `build` refuses it, naming `build use`, or `--force` alone for a build made for
another card or off its recipe. A project `off its recipe` is built again at
its own release, never an older one, as `--force` would, so refused while the running gateway
serves that build, the error naming `ai-ctl down`; past the newest release, whose tag the project
withdrew and the fetch drops, it fails, naming `ai-ctl build <project>` for the newest release.
What to build is chosen without the card too: a build made for another one stays `already current`
at the newest release, `ai-ctl build <project> --ref <id> --force` building it again, and a project
that does not run on the card, as Basalt on any but an RTX 50, fails as `build` refuses it when it
has no build at the newest release.
llama-swap is never built or installed here: `ai-ctl gateway install` does it, at the release this
ai-ctl pins.

Exit status: `0` when nothing failed, `1` otherwise.

```bash
ai-ctl build update
ai-ctl build update --jobs 8 llama.cpp
```

### build list

```text
ai-ctl build list [PROJECT]
```

Lists the installed builds of each project, newest first, one line per build: its id, its date, the
commit's first ten digits, the CUDA toolkit and the host compiler; `*` marks the current one. A
project with no build comes with the command that makes one, or with why the machine's card runs
none. A directory that is not a readable build is listed as such. A `current` link that names no
installed build, whether the build is gone or its directory is not a readable build, is a warning on
stderr with its remedy, which proposes no build made for another card. The list itself does not tell
one: `doctor` does, for the current build.

| Argument | Default | Meaning |
|---|---|---|
| `PROJECT` | every project | Only this project's builds |

### build use

```text
ai-ctl build use <PROJECT> <ID>
```

Makes an installed build the current one, without compiling, and names the build it replaces. The
running gateway keeps its build until `ai-ctl down` then `ai-ctl up`. It checks neither the card nor
the recipe: `doctor` reports a build made for another card or off its recipe, and `up` and
`gateway config` refuse it.

| Argument | Meaning |
|---|---|
| `PROJECT` | Project, such as `llama.cpp` |
| `ID` | Build id, as `build list` shows it; it must be installed |

```bash
ai-ctl build use llama.cpp v0.9.0
```

### build prune

```text
ai-ctl build prune --keep <N> [PROJECT]
```

Removes every build but the `N` newest and the current one, which is always kept, and prints what
it removed and kept. Nothing is removed when the running gateway serves one of the builds to
remove: the error names `ai-ctl down` then `ai-ctl up`, which restart it on the current build. A
removal that fails stops the prune, and its error names the builds removed before it.

| Argument | Default | Meaning |
|---|---|---|
| `PROJECT` | every project | Only this project's builds |

| Option | Value | Default | Meaning |
|---|---|---|---|
| `--keep` | `N`, zero or more | required | How many of the newest builds to keep, besides the current one |

```bash
ai-ctl build prune --keep 3
ai-ctl build prune --keep 0 llama.cpp   # only the current build is left
```

---

## Sources

- [llama.cpp v1.2.0 — `CMakeLists.txt`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/CMakeLists.txt), its version and `LLAMA_BUILD_IS_DEV`
- Basalt v0.11.0 — its `doctor` in [`src/program/cli/doctor.cpp`](https://github.com/jesdga95/basalt/blob/v0.11.0/src/program/cli/doctor.cpp), [`doctor_run.cpp`](https://github.com/jesdga95/basalt/blob/v0.11.0/src/program/cli/doctor_run.cpp) and [`serve/doctor.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/doctor.py); its default port in [`data/flags.toml`](https://github.com/jesdga95/basalt/blob/v0.11.0/data/flags.toml)
- Basalt's `uv.lock` — [in v0.8.0](https://github.com/jesdga95/basalt/blob/v0.8.0/uv.lock), and absent from [v0.7.3](https://github.com/jesdga95/basalt/tree/v0.7.3), the release before it
- [stable-diffusion.cpp `master-1307-0a45f1e` — `src/core/cuda/cute_attention.cu`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/src/core/cuda/cute_attention.cu)

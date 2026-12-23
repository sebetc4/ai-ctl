# The Machine's RAM: the Guard

The models share the GPU's memory through llama-swap's `capacity` router, and the machine's RAM with
everything else: the desktop, the editor, the virtual machines. llama-swap reports the machine's RAM
among its performance metrics, `llamaswap_memory_available_bytes` for one, and decides no start on it:
its router reads none of them (v284, read on 2026-12-20). This document says how ai-ctl keeps a model
from taking the RAM the rest of the machine needs, and why that way.

---

## What Happens at a Start

Each model's command begins with `ai-ctl guard`, then holds the server's own command
([commands.md](../commands.md#guard)). llama-swap starts it as it would start the server; the guard
checks the RAM, then gives its place to the server.

1. **One start at a time.** The guard takes a lock and waits for the start that holds it, so that two
   models started together do not both count the same RAM as theirs.
2. **What is left.** It reads the RAM available, the kernel's `MemAvailable`, and takes off it the
   inventory's `ram_reserve_mib`, kept for everything that is not a model, and what the models already
   running have declared and not taken yet: a model still loading, or one whose memory grows with its
   conversations.
3. **The answer.** When what is left does not hold the model's `ram_mib`, the start is refused, with one
   line that names the model, what it needs, what is left and what holds the rest. Otherwise the guard
   records the start and lets the lock go.
4. **The server's scope.** The guard replaces itself with the server, in a transient systemd scope of its
   own, `ai-ctl-<model>-<pid>.scope`, limited to what was left at step 2 and given no swap. A server that
   goes past its limit is killed by the kernel, alone.
5. **The mark.** The server carries the highest `oom_score_adj`, 1000: when the machine runs out of RAM,
   it is the first program the kernel stops, before the desktop or the editor.

No process is added between llama-swap and the server: the PID, the signals and the exit status
llama-swap follows are the server's own. Nothing runs when a model stops; the next start drops the
records whose process is gone.

### The Reserve

`ram_reserve_mib` is what the desktop, the editor and the virtual machines keep. An eighth of the
machine's RAM, `MemTotal`, rounded up to the GiB, suits one that also serves as a desktop: `init`
writes it, and `doctor` proposes it to an inventory that sets none.

| RAM | `ram_reserve_mib` | `earlyoom` acts, at the most |
|---|---|---|
| 16 GiB | 2048 | 1570 MiB available |
| 32 GiB | 4096 | 3190 |
| 64 GiB | 8192 | 6370 |

Raise it for a machine whose own programs take more, lower it for one that serves models alone, above
`earlyoom`'s threshold either way: under it, a model the guard let start may be stopped, which `doctor`
warns of.

### What Is Checked

| The inventory declares | Checked and limited | In its scope, marked |
|---|---|---|
| the model's `ram_mib` and the gateway's `ram_reserve_mib` | yes | yes |
| one of the two, or neither | no | yes |

`ram_mib` is the anonymous and shared memory the model holds at its peak, as its scope counts it:
`anon` and `shmem` of the scope's `memory.stat`. Page-locked memory is in it, to the MiB; the page cache
is not, since the kernel takes it back when a program needs RAM.

A RAM that cannot be read, a record that cannot be written or a `systemd-run` that fails refuses the
start too, with its reason.

**A model in a container** is checked and marked, by podman's `--oom-score-adj`, but neither limited nor
counted for the starts that follow: podman puts its server in a group of its own.

---

## When a Start Is Refused

The client gets llama-swap's HTTP 500, `upstream command exited prematurely`, which does not give the
reason. The gateway's log does (`ai-ctl logs`):

```text
error: model `qwen4-35b-a3b-basalt` needs 8125 MiB of RAM and 7416 MiB are left for it: 15608 MiB are available, less the 8192 MiB kept for the rest of the machine (ram_reserve_mib)
```

The next request tries again. llama-swap makes room before it runs a model's command: when the refused
model needed the GPU memory of another, that one is unloaded already. The RAM it held counts as
available then, its process having ended.

---

## When Another Program Fills the RAM

Nothing in a model's scope shows it, and the kernel stops a program only once the machine has stalled.
`earlyoom`, Fedora's package, watches the RAM available and stops the program with the highest
`oom_score` before that: a model's server first, by its mark. ai-ctl installs nothing; `doctor` gives
the commands, and warns when it is missing, stopped or waits for the swap:

```bash
sudo dnf install earlyoom
sudo sed -i -E "/^EARLYOOM_ARGS=/{s/(^EARLYOOM_ARGS=\"|[[:space:]])-[mMsS][[:space:]]*[0-9.,]+/\1/g; s/^EARLYOOM_ARGS=\"/&-m 10,6 -s 100,100 /; s/--avoid '\^\((qemu-\.\*\|code\.\*\|)*/--avoid '^(qemu-.*|code.*|/}" /etc/default/earlyoom
sudo systemctl enable --now earlyoom
```

The `sed` takes every threshold out of `EARLYOOM_ARGS`, `-m`, `-M`, `-s` and `-S` whatever their values,
then puts ai-ctl's at its head, and VS Code and the virtual machines at the head of Fedora's `--avoid`,
once however often it runs; the line's other options stay.

| Option | Why |
|---|---|
| `-m 10,6` | Asks a program to stop once 10 % of the RAM is available, and kills it at 6 %, on a machine of any size. The share is of what programs can use, `MemAvailable` and `AnonPages`, less than the whole: on a machine of 64 GiB whose programs could take 49,760 MiB, it acts at 4976. The reserve, an eighth of the whole, is above it, so that a start is refused before a running model is in danger |
| `-s 100,100` | Ignores the swap. Fedora's options act only once its free part is under 10 % too, which is the stall itself |
| `--avoid '^(qemu-.*\|code.*\|…)$'` | Chooses a virtual machine or VS Code after the rest: `earlyoom` takes 300 from their score, and keeps the last `--avoid` it is given, Fedora's, which the names join. Never `--ignore`, which spares any program of such a name, and any account names its own: one called `codehog` that fills the RAM is left alone (`earlyoom` 1.9.0 in `--dryrun`, 2026-12-21) |
| `--prefer`, `--avoid`'s other names, `-r 0` | Fedora's own, kept |

Fedora's `-m 4` and `-M` both go: given a share and a size, `earlyoom` acts on the lower (earlyoom(1),
1.9.0).

With no model running, it stops another program at the same threshold, a browser's tab for one. When it
stops Basalt's engine alone, the request gets a 503 that says so, and the next one starts the engine again
in the same scope, under the same limit.

Tried on 2026-12-20 around `qwen3.8-27b-basalt`, another program taking 44 GiB: at 5450 MiB available
`earlyoom` chose Basalt's engine, `oom_score` 1387 by its mark, which ended in 1.0 s and gave its RAM back. It
stopped nothing else, VS Code and the desktop among what lived, and the next request was answered in 4.5 s,
the engine's restart included.

---

## Measuring a Model's RAM

A model declares its peak, read in its own scope while it serves the largest request it is meant for, its
context filled or its largest image made. It is the highest sum of `anon` and `shmem` in:

```text
/sys/fs/cgroup/user.slice/user-<uid>.slice/user@<uid>.service/app.slice/ai-ctl-<model>-<pid>.scope/memory.stat
```

`memory.peak` beside it counts the page cache too, and reads higher. For a native model that
declares its `ram_mib` already, under an inventory that sets `ram_reserve_mib`, `ai-ctl status` shows
what it holds: it lists the models the guard checked and started in a scope.

A chat model keeps its past conversations in RAM: one long prompt does not reach its peak. Each was given
conversations that fill its context, each new, until two in a row added less than 64 MiB.

Measured on 2026-12-20, the Basalt models on 2026-12-21, each model alone, through the gateway and the
guard, its scope read every 50 ms; Basalt v0.10.0, llama.cpp v1.2.0, whisper.cpp v1.9.5, audio.cpp v0.9.5:

| Model | `ram_mib` | What took it there |
|---|---|---|
| `qwen3.8-27b-basalt` | 8896 | Four conversations of 144K tokens, flat at 8415 from the second, then a 2048×2048 image |
| `qwen4-35b-a3b-basalt` | 8125 | Four conversations of 521K tokens, flat at 7972 from the third, then a 2048×2048 image; 8118 after nine, flat too; on v0.8.0 it climbed to 14035 |
| `qwen3.8-27b-llama` | 18784 | Eight conversations of 95K tokens, its 16 GiB prompt cache full at the fifth, then a 2048×2048 image |
| `whisper-large-v3-turbo`, `whisper-large-v3` | 768, 769 | 30 minutes of audio, twice |
| `qwen3-asr-1.7b` | 1255 | The same |
| `voxtral-4b-tts` | 1203 | A text of 1,899 characters, twice |
| `qwen3-tts`, `qwen3-tts-q8` | 4191, 4116 | That text, in the voice library's longest reference, 38.56 s |
| `fish-s2-pro-q8`, `fish-s2-pro-bf16` | 3875, 6358 | Its load; 3107 and 3396 after the same requests |

An image or video model keeps its weights in RAM, which the GPU takes at each step. Each made its
largest request on this machine: an image at 2048×2048, where the measures end
([models.md](../image/models.md), its decision of 2026-12-07), an edit at that size for the two that
take an image, and its largest clip ([§2](../image/models.md#2-requests)). Measured on 2026-12-21 the
same way, on stable-diffusion.cpp `master-1278-f5917dd`:

| Model | `ram_mib` | What took it there |
|---|---|---|
| `sensenova-u1.5` | 2240 | A 2048×2048 image |
| `z-image-turbo` | 11361 | The same |
| `moss-image-sft` | 15396 | The same |
| `qwen-image-2.1-turbo` | 18506 | A 2048×2048 image, then an edit at that size |
| `flux-3-image-klein` | 19559 | The same |
| `krea-2-turbo` | 21978 | A 2048×2048 image |
| `ernie-image-turbo` | 23048 | The same |
| `ideogram-4` | 26496 | The same |
| `lingbot-video-dense` | 10446 | A clip of 121 frames at 1280×720, 45 minutes |
| `hyperflow-h3-flash-fl2va` | 31762 | A clip of 124 frames at 1280×736 |
| `ltx-2.5-distilled` | 33345 | A clip of 121 frames at 1280×736 |

---

## Limits

- **The limit is the machine's state at the start.** It does not rise when RAM frees later, until the
  model's next start.
- **The guard acts at a start only.** What another program takes once a model runs is `earlyoom`'s part
  ([above](#when-another-program-fills-the-ram)).
- **The configuration names the ai-ctl that wrote it**, by its path. A model starts through the program
  found there: after ai-ctl is moved or removed, `ai-ctl down` then `ai-ctl up` writes the new path.
- **The user's systemd must answer**: the scope is made through it, with no root and no unit file. llama-swap
  takes `up`'s environment, so `up` refuses to start when a model runs natively and that systemd does not
  answer, as from cron.

---

## Decisions

### 2026-12-17 — A check before a start, and a scope for each server

The user's, after the RAM filled on 2026-12-07 and 2026-12-09 under image models whose weights sit in RAM.

- **Set aside: a fixed cap of RAM for each backend** (2026-12-09). What a model may take depends on what
  the machine does at that moment.
- **Set aside: ai-ctl watching the RAM and unloading models** (2026-12-09). The real time is the system's
  job.
- **Set aside: a RAM pool in the `capacity` router.** It is native, but counts declared figures against a
  fixed total, blind to the desktop.
- **Set aside: the servers left in llama-swap's group.** A gateway started from an editor's terminal runs
  in the editor's group, and a kill of that group takes the editor along.
- **Set aside: a small server that would answer the reason** in a refused model's place: llama-swap would
  take the model for a running one.

### 2026-12-17 — `earlyoom` for the whole system

The user's, who installs it: it stops programs that are not ai-ctl's.

- **Set aside: `systemd-oomd`**, which Fedora runs. Its pressure trigger would act in the editor's slice,
  and its swap trigger passes over a group that holds under 5 % of the swap (oomd.conf(5)), as a model's
  scope, which takes none. Aimed at a scope by `ManagedOOMMemoryPressure=kill`, it took 7 to 20 s of
  pressure inside that scope.

Facts behind both, probed with systemd 259 on 2026-12-17 and 2026-12-20: `systemd-run --user --scope`
costs 13 ms and replaces itself with the command; a process past its scope's limit was killed in 1.3 s,
the editor and the desktop untouched; and it replaces a `$NAME` in the command's arguments unless
`--expand-environment=no` is given, which the guard does.

## Sources

- [systemd-run(1)](https://www.freedesktop.org/software/systemd/man/latest/systemd-run.html)
- [systemd.resource-control(5)](https://www.freedesktop.org/software/systemd/man/latest/systemd.resource-control.html),
  `MemoryMax=` and `MemorySwapMax=`
- [earlyoom](https://github.com/rfjakob/earlyoom)
- [The kernel's control groups](https://docs.kernel.org/admin-guide/cgroup-v2.html), `memory.stat`

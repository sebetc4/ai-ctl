# The Machine's RAM: the Guard

The models share the GPU's memory through llama-swap's `capacity` router, and the machine's RAM with
everything else: the desktop, the editor, the virtual machines. llama-swap measures no RAM (v284,
read on 2026-12-19). This document says how ai-ctl keeps a model from taking the RAM the rest of the
machine needs, and why that way.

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
error: model `qwen4-35b-a3b-basalt` needs 11801 MiB of RAM and 9416 MiB are left for it: 17608 MiB are available, less the 8192 MiB kept for the rest of the machine (ram_reserve_mib)
```

The next request tries again. llama-swap makes room before it runs a model's command: when the refused
model needed the GPU memory of another, that one is unloaded already. The RAM it held counts as
available then, its process having ended.

---

## Limits

- **The limit is the machine's state at the start.** It does not rise when RAM frees later, until the
  model's next start.
- **The guard acts at a start only.** Another program that fills the RAM once a model runs is not seen;
  the mark decides what is stopped then.
- **The configuration names the ai-ctl that wrote it**, by its path. A model starts through the program
  found there: after ai-ctl is moved or removed, `ai-ctl down` then `ai-ctl up` writes the new path.
- **The user's systemd must answer**: the scope is made through it, with no root and no unit file.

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

Facts behind it, probed with systemd 259 on 2026-12-17 and 2026-12-20: `systemd-run --user --scope`
costs 13 ms and replaces itself with the command; a process past its scope's limit was killed in 1.3 s,
the editor and the desktop untouched; and it replaces a `$NAME` in the command's arguments unless
`--expand-environment=no` is given, which the guard does.

## Sources

- [systemd-run(1)](https://www.freedesktop.org/software/systemd/man/latest/systemd-run.html)
- [systemd.resource-control(5)](https://www.freedesktop.org/software/systemd/man/latest/systemd.resource-control.html),
  `MemoryMax=` and `MemorySwapMax=`
- [The kernel's control groups](https://docs.kernel.org/admin-guide/cgroup-v2.html), `memory.stat`

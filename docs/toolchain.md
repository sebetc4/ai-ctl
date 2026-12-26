# Build Toolchain

What native builds need on Fedora with an NVIDIA GPU, how to install it on a fresh machine, how to
change the CUDA version or the Fedora release without breaking the driver, and what else ai-ctl
needs on the machine, from the container tooling to the gateway. ai-ctl never installs anything:
`ai-ctl doctor` checks the driver, the CUDA toolkit with its repository and its packages, the host
compiler, CMake, git, `uv` for an inventory that runs a model on Basalt, the container tooling, the
power profile, NVIDIA's power daemon, the card's idle memory and the RAM protection, and prints
these commands as remedies. The versions in the commands are examples: `doctor` names those of the
machine.

---

## 1. Requirements

| Component | Requirement | Package | Why |
|---|---|---|---|
| NVIDIA driver | Any recent driver; its CUDA version caps the toolkit | `akmod-nvidia`, `xorg-x11-drv-nvidia-cuda` (RPM Fusion) | The driver's CUDA version, shown by `doctor` and `nvidia-smi`, is the newest toolkit it can run |
| CUDA toolkit | One that compiles for the card, not 13.2, not newer than the driver's CUDA version | `cuda-toolkit-<major>-<minor>` (NVIDIA) | `nvcc --list-gpu-arch` names the cards a toolkit compiles for, `compute_75` for an RTX 20, `compute_86` for an RTX 30, `compute_89` for an RTX 40, `compute_120` for an RTX 50, which CUDA 12.8 is the first to name; none of CUDA 13 compiles for a card older than the RTX 20, which ai-ctl does not support, even with a CUDA 12 toolkit that compiles for it. 13.2 is reported to produce wrong output in llama.cpp builds (llama.cpp issue #21255) |
| Host compiler | A GCC the toolkit accepts | `gcc-c++`, or `gcc<N>-c++` when the default is too new | `nvcc` refuses a GCC newer than the one its `crt/host_config.h` names; 13.2 stops at GCC 15, 13.4 and 13.5 at GCC 16 |
| CMake | 3.18 or newer, which `doctor` checks; 3.20 for audio.cpp and 3.24 for Basalt, which their configure steps check | `cmake` | ggml's CUDA backend requires 3.18 in each project, audio.cpp v0.9.9 and Basalt v0.11.0 more in their own `CMakeLists.txt` |
| git | 2.19.2 or newer | `git` | Builds use a partial clone (`--filter=blob:none`) whose checkout fetches the files lazily: 2.19.0 made `clone` check the objects it receives, and 2.19.2 fixed the lazy fetch |
| uv | 0.9.30 or newer, to build Basalt, which builds on an RTX 50 only; any, for the `uvx` that reads a model's chat template ([models.md §3](models.md#3-check-its-files)) | `uv` | Installs the Python Basalt's server runs on, with its packages, inside the build; 0.9.30 is the first to offer Python 3.13.12. One too old is updated by `uv self update` when `uv`'s own installer put it in `~/.local/bin`, which comes before the package's on the `PATH` |
| Ninja | Optional | `ninja-build` | Builds use it when it is installed: an exact progress line, and better scheduling of the CUDA compilations than Make |
| ccache | Optional | `ccache` | Every build compiles through it when it is installed (`CMAKE_<LANG>_COMPILER_LAUNCHER`), which speeds up a rebuild; builds never use its `g++` wrapper as a compiler |

ai-ctl itself builds with the Rust toolchain its `rust-toolchain.toml` pins, here and in the CI:
rustup installs it, with `clippy` and `rustfmt`, at the first `cargo` or `rustc` command run in
the repository. `Cargo.toml`'s `rust-version` names the same version, which every build then
checks, and moves with the pin. `doctor` does not check it.

---

## 2. Fresh Install (Fedora 44)

**1. Driver, from RPM Fusion.** Enable the repositories, then, with Secure Boot on, create the
akmods signing key and enroll it before installing the driver:

```bash
sudo dnf install \
  https://mirrors.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm \
  https://mirrors.rpmfusion.org/nonfree/fedora/rpmfusion-nonfree-release-$(rpm -E %fedora).noarch.rpm

# Secure Boot only: reboot after `mokutil` and enroll the key in the MOK manager
sudo dnf install kmodtool akmods mokutil openssl
sudo kmodgenca -a
sudo mokutil --import /etc/pki/akmods/certs/public_key.der
systemctl reboot

sudo dnf install akmod-nvidia xorg-x11-drv-nvidia-cuda
modinfo -F version nvidia   # wait until it prints the version, then reboot
```

**2. NVIDIA's CUDA repository, with its driver packages excluded.** The repository carries a whole
driver stack of its own (`nvidia-driver*`, `nvidia-settings`, `kmod-nvidia-*-dkms`, …), at the same
epoch as RPM Fusion's. Without the exclusion, the first driver NVIDIA publishes before RPM Fusion
replaces part of the driver with packages that no longer match the kernel module.

```bash
sudo dnf config-manager addrepo --from-repofile=https://developer.download.nvidia.com/compute/cuda/repos/fedora44/x86_64/cuda-fedora44.repo
sudo dnf config-manager setopt cuda-fedora44-x86_64.exclude='nvidia-*,kmod-nvidia*,xorg-x11-*nvidia*,libnvidia-*,dnf-plugin-nvidia'
dnf repoquery --repo cuda-fedora44-x86_64 'nvidia-*'   # must print nothing
```

**3. CUDA toolkit, by its versioned package.** Pick the driver's CUDA version, which `nvidia-smi`
shows in its header, here 13.5. Never install the `cuda-toolkit` or `cuda-toolkit-<major>` meta-packages: the first
follows NVIDIA's newest release, the second the newest of its major version, and a `dnf upgrade`
would then install a toolkit the driver cannot run. `cuda-toolkit-<major>-<minor>` stays on its
version. From CUDA 13.4 on, no meta-package requires a driver, `cuda` included:
`dnf repoquery --requires cuda-toolkit-13-5` lists the toolkit's own packages alone.

```bash
sudo dnf install cuda-toolkit-13-5
echo 'export PATH=/usr/local/cuda/bin:$PATH' >> ~/.bashrc   # for interactive use
```

`/usr/local/cuda` is an `alternatives` link whose priority is the version (13.5 → 135), so it
points at the newest toolkit installed without another step. `doctor` finds `nvcc` on the `PATH`,
and at `/usr/local/cuda/bin/nvcc` otherwise.

**4. Build tools.**

```bash
sudo dnf install gcc-c++ cmake git ninja-build
sudo dnf install uv   # to build Basalt, on an RTX 50, and for uvx, which docs/models.md uses
```

A default GCC that `nvcc` does not accept, which `doctor` reports at step 5, takes the newest one
`nvcc` accepts beside it, `gcc15-c++` for instance; `doctor` and the builder pick it by themselves.

**5. Check, once ai-ctl is installed** ([§5](#5-machine-setup), step 3). `ai-ctl doctor` must show
the Toolchain section without a failure. Its toolkit
remedy gives steps 2 and 3 for the running Fedora release, leaving out the repository or the
exclusion when they are already there; for a toolkit newer than the driver, it then removes the
newer one as §3 does, so that `/usr/local/cuda` falls back to the driver's. It warns about an enabled CUDA repository that offers
driver packages, and about an unversioned `cuda-toolkit` or `cuda-toolkit-<major>` package. The
repository check reads dnf's cache only, so it is current after the last `dnf` command that
refreshed the metadata.

---

## 3. Changing the CUDA Version

Toolkits install side by side under `/usr/local/cuda-<major>.<minor>`, so a new one is installed
and checked before the old one goes.

```bash
ai-ctl doctor                      # the driver's CUDA version caps the target
sudo dnf install cuda-toolkit-13-5 # the new toolkit; /usr/local/cuda follows it
ai-ctl doctor                      # Toolchain: CUDA toolkit and host compiler ok
```

To go back to an older toolkit still installed, pin both links, then return to automatic mode:

```bash
sudo alternatives --set cuda /usr/local/cuda-13.4
sudo alternatives --set cuda-13 /usr/local/cuda-13.4
sudo alternatives --auto cuda && sudo alternatives --auto cuda-13
```

To remove the old toolkit, remove its meta-package, then the packages of that version it leaves
behind, which `dnf` keeps when nothing marks them as dependencies:

```bash
sudo dnf remove cuda-toolkit-13-2
rpm -qa --qf '%{name}\n' | grep -E -- '-13-2(-|$)'   # what is left of 13.2
sudo dnf remove $(rpm -qa --qf '%{name}\n' | grep -E -- '-13-2(-|$)')
```

Before confirming a removal, read the transaction: it lists only packages of the old version. A
driver package in it (`akmod-nvidia`, `xorg-x11-drv-nvidia-*`) means something is wrong: answer no.

A build loads the CUDA libraries by their major version (`libcudart.so.13`, `libcublas.so.13`),
from the toolkit it was built with, which its `RUNPATH` names (`/usr/local/cuda-13.4/…`), and
through `/usr/local/cuda` once that toolkit is removed (`/etc/ld.so.conf.d/000_cuda.conf`): it
keeps running after a minor change, and breaks when no toolkit of its major version is left.
ai-ctl builds with `CMAKE_BUILD_WITH_INSTALL_RPATH=ON` and `CMAKE_INSTALL_RPATH_USE_LINK_PATH=ON`,
so that the `RUNPATH` names that directory alone. Without them, CMake pads the `RUNPATH` of a
target that has an install rule, as the servers of llama.cpp, whisper.cpp and
stable-diffusion.cpp have, with a trailing `:`, room for its rewrite at install, which ai-ctl
never runs: glibc reads that empty element as the working directory, searched before the
system's libraries, so such a server loads a `libgomp.so.1` or a `libc.so.6` it finds in the
directory it runs in (CMake 4.3.0). `CMAKE_NO_BUILTIN_CHRPATH=ON`,
CMake's other way, stops the Ninja generator at configure.

Basalt holds the CUDA runtime inside its binary and loads cuBLAS alone, from the toolkit its
`RUNPATH` names, or from `/usr/local/cuda` once that one is removed. The Python of its build depends on no package
of the system: a new Fedora release, or an emptied cache of `uv`, leaves it as it is.

---

## 4. Changing the Fedora Release

NVIDIA's repository names the Fedora release in its URL instead of following `$releasever`, and
NVIDIA publishes the repository of a new release weeks or months after it. After
`dnf system-upgrade`, the previous release's repository stays configured and keeps working. Once
the new one exists, switch to it, carrying the exclusion over:

```bash
curl -fsI https://developer.download.nvidia.com/compute/cuda/repos/fedora45/x86_64/cuda-fedora45.repo   # exists?
sudo dnf config-manager addrepo --from-repofile=https://developer.download.nvidia.com/compute/cuda/repos/fedora45/x86_64/cuda-fedora45.repo
sudo dnf config-manager setopt cuda-fedora45-x86_64.exclude='nvidia-*,kmod-nvidia*,xorg-x11-*nvidia*,libnvidia-*,dnf-plugin-nvidia'
sudo dnf config-manager setopt cuda-fedora44-x86_64.enabled=0
```

A new release may also bring a GCC newer than the toolkit accepts: `ai-ctl doctor` says so in its
host compiler line, and section 2, step 4 applies.

---

## 5. Machine Setup

What ai-ctl needs on the machine beyond the toolchain, from the driver to a first model, in the
order a fresh machine takes it.

1. **Driver and CUDA toolkit**, by §2. **Avoid CUDA 13.2**: it is reported to produce gibberish
   with some quantizations when llama.cpp is compiled from source (llama.cpp issue #21255). The
   evidence is thin, but the cost of avoiding it is nil, and `doctor` and `build` refuse it.
2. **Container tooling**: podman, `sudo dnf install podman`, for the official-image runtime and
   for OpenWebUI ([openwebui.md §1](openwebui.md#1-the-container)), and, for the first alone, the
   NVIDIA Container Toolkit, from NVIDIA's repository for it:

   ```bash
   curl -s -L https://nvidia.github.io/libnvidia-container/stable/rpm/nvidia-container-toolkit.repo | \
     sudo tee /etc/yum.repos.d/nvidia-container-toolkit.repo
   sudo dnf install nvidia-container-toolkit
   sudo systemctl enable --now nvidia-cdi-refresh.path nvidia-cdi-refresh.service
   ```

   Its `nvidia-cdi-refresh` units write the CDI specification to `/var/run/cdi/nvidia.yaml` at boot
   and at each driver change. The path
   unit watches `modules.dep`, `modules.dep.bin` and `/usr/bin/nvidia-ctk` only (toolkit 1.20.3),
   so an upgrade of another library the specification mounts leaves it stale, and podman then
   refuses every container with the GPU, `cannot stat` naming the library's former file, until
   `sudo systemctl start nvidia-cdi-refresh.service` writes it again. A specification generated by
   hand into `/etc/cdi/nvidia.yaml` stays on the driver it was made for; podman 5.8.11 prefers
   `/var/run/cdi`, the later of its two directories, for a device both define, and uses the one in
   `/etc/cdi` whenever `/var/run/cdi` is empty. `ai-ctl doctor` checks that the specification in use mounts the loaded driver's
   libraries and only paths on disk, and that no other names an older one.
3. **ai-ctl and its inventory**: ai-ctl built or installed as the
   [README](../README.md#build) says, a directory for the models, then
   `ai-ctl init --models-dir <dir>`, which installs an inventory that serves no model yet.
   `ai-ctl doctor` then checks the machine and prints a remedy for each problem it finds; what it
   leaves to a build is in §1.
4. **Native build**: `ai-ctl build llama.cpp` compiles the newest release for the machine's card
   and makes it the current build, and so for each engine a model runs on
   ([builds.md](builds.md)).
5. **Gateway**: `ai-ctl gateway install` installs the llama-swap release ai-ctl pins.
6. **A model**, by [models.md](models.md): one of the inventory's examples or another, downloaded
   at a commit into its directory under the models', its files checked, its entry uncommented or
   written.
7. **Start**: `ai-ctl up` starts the gateway on `127.0.0.1:8080`, `ai-ctl status` shows it, its
   models and the card's memory, `ai-ctl logs` prints its log, and `ai-ctl down` stops it and
   returns once its processes have ended ([commands.md](commands.md)). Nothing runs outside `up` and `down`.

### RAM Protection

`earlyoom` stops a program before the machine runs out of RAM, a model's server first. `ai-ctl doctor`
gives the commands that install it and set its options, and [gpu/ram.md](gpu/ram.md#when-another-program-fills-the-ram)
says what each option does.

### Power and Display

- On mains power, profile `performance`: `doctor` warns otherwise. Fedora 44 ships `tuned-ppd`,
  which serves the power profiles interface without `powerprofilesctl`: choose the profile in the
  system menu, or set it with the `busctl` command `ai-ctl doctor` prints.
- On a laptop, `nvidia-powerd` running. The daemon provides NVIDIA's Dynamic Boost, which can
  deliver more power to the card by shifting it from the processor, on a notebook with a Turing or
  newer GPU (driver 620.85.02); while the daemon does not run, Dynamic Boost is off. `doctor`
  warns when the service is enabled and does not run, as when it ended while the machine started,
  with the command that starts it again, `sudo systemctl restart nvidia-powerd`, and skips the
  check where no such service is enabled. RPM Fusion's driver enables the service by its preset on
  every machine it is installed on, a desktop included, where NVIDIA supports no Dynamic Boost:
  there, `sudo systemctl disable nvidia-powerd` takes the check away. As an example, on an RTX 5090 Laptop,
  `nvidia-smi --query-gpu=power.default_limit,power.max_limit --format=csv` gives a default limit
  of 95 W and a maximum of 175 W, and a bench run draws 152 W with the service running
  ([bench.md](bench.md#reading-a-run)).
- The display on the integrated GPU, on a machine that has one (hybrid graphics), so that the
  models get the whole card. On a machine whose NVIDIA card also runs the display, raise the
  inventory's `vram_margin_mib` by what the display holds, which `doctor` shows, and keep the
  `vram_mib` of a model that runs alone under what is left.
- `nvidia-smi` lists the programs on the card, and `ai-ctl status` what the gateway's models hold
  of it.

---

## Sources

- [NVIDIA — CUDA Installation Guide for Linux, Fedora](https://docs.nvidia.com/cuda/cuda-installation-guide-linux/#fedora)
- [RPM Fusion — Configuration](https://rpmfusion.org/Configuration)
- [RPM Fusion — NVIDIA howto](https://rpmfusion.org/Howto/NVIDIA)
- [RPM Fusion — Secure Boot](https://rpmfusion.org/Howto/Secure%20Boot)
- [NVIDIA driver 620.85.02 — its README on Dynamic Boost and `nvidia-powerd`](https://download.nvidia.com/XFree86/Linux-x86_64/620.85.02/README/dynamicboost.html)
- [llama.cpp issue #21255 — CUDA 13.2 and IQ3_S](https://github.com/ggml-org/llama.cpp/issues/21255)
- [llama.cpp v1.2.0 — ggml's CUDA backend, its CMake floor and its architectures](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/ggml/src/ggml-cuda/CMakeLists.txt)
- [audio.cpp v0.9.9 — `CMakeLists.txt`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/CMakeLists.txt), [Basalt v0.11.0 — `CMakeLists.txt`](https://github.com/jesdga95/basalt/blob/v0.11.0/CMakeLists.txt)
- git's release notes — [2.19.0](https://github.com/git/git/blob/v2.19.0/Documentation/RelNotes/2.19.0.txt), [2.19.2](https://github.com/git/git/blob/v2.19.2/Documentation/RelNotes/2.19.2.txt)
- NVIDIA Container Toolkit 1.20.3 — [its installation guide](https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/1.20.3/install-guide.html), [`nvidia-cdi-refresh.path`](https://github.com/NVIDIA/nvidia-container-toolkit/blob/v1.20.3/deployments/systemd/nvidia-cdi-refresh.path)
- podman 5.8.11's CDI directories — [`containers.conf(5)`, `cdi_spec_dirs`](https://github.com/podman-container-tools/container-libs/blob/common/v0.67.2/common/docs/containers.conf.5.md), and their priorities in the CDI library it builds with, [v1.0.1's `pkg/cdi/doc.go`](https://github.com/cncf-tags/container-device-interface/blob/v1.0.1/pkg/cdi/doc.go)
- [uv 0.9.30 — its changelog](https://github.com/astral-sh/uv/blob/0.9.30/CHANGELOG.md)
- CMake 4.3.0 — [`INSTALL_RPATH`](https://github.com/Kitware/CMake/blob/v4.3.0/Help/prop_tgt/INSTALL_RPATH.rst), [`CMAKE_NO_BUILTIN_CHRPATH`](https://github.com/Kitware/CMake/blob/v4.3.0/Help/variable/CMAKE_NO_BUILTIN_CHRPATH.rst)

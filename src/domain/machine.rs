//! Facts about the machine, as the probes report them.

use std::fmt;
use std::path::PathBuf;

/// A dotted version number such as `13.2.86`; missing components are zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub const fn new(major: u32, minor: u32, patch: u32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// Parses `13`, `13.2` or `13.2.86`, ignoring a non-numeric suffix on the
    /// last component (`2.45.0-rc1`). Returns `None` without a numeric major.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().splitn(4, '.');
        let major = leading_number(parts.next()?)?;
        let minor = parts.next().and_then(leading_number).unwrap_or(0);
        let patch = parts.next().and_then(leading_number).unwrap_or(0);
        Some(Self::new(major, minor, patch))
    }

    /// The `major.minor` pair, for comparisons that ignore the patch level.
    pub fn release(self) -> (u32, u32) {
        (self.major, self.minor)
    }
}

fn leading_number(text: &str) -> Option<u32> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    text[..end].parse().ok()
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// What a probe found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probed<T> {
    Found(T),
    /// The program, library or service is not installed.
    Missing,
    /// It is installed but could not be read; the message says why.
    Failed(String),
}

impl<T> Probed<T> {
    pub fn found(&self) -> Option<&T> {
        match self {
            Probed::Found(value) => Some(value),
            _ => None,
        }
    }
}

/// The compute capability of the oldest cards ai-ctl supports, the RTX 20
/// series: CUDA 13 compiles for none older.
const OLDEST_CARD: (u32, u32) = (7, 5);

/// The NVIDIA GPU and its driver. Memory is in bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    /// Compute capability, `(12, 0)` for Blackwell consumer GPUs.
    pub compute_capability: (u32, u32),
    pub memory_total: u64,
    /// Set aside by the driver, out of `memory_total`; no process can
    /// allocate it.
    pub memory_reserved: u64,
    pub memory_used: u64,
    pub driver_version: String,
    /// Newest CUDA version the driver supports.
    pub cuda_version: Version,
    /// Processes holding GPU memory.
    pub processes: Vec<GpuProcess>,
}

impl Gpu {
    /// Why ai-ctl does not support the card, `None` from the RTX 20 series on.
    pub fn unsupported(&self) -> Option<String> {
        let (major, minor) = self.compute_capability;
        let (oldest_major, oldest_minor) = OLDEST_CARD;
        (self.compute_capability < OLDEST_CARD).then(|| {
            format!(
                "{}, compute {major}.{minor}: ai-ctl supports no card older than the RTX 20 series, \
                 compute {oldest_major}.{oldest_minor}, for which CUDA 13 no longer compiles",
                self.name
            )
        })
    }

    /// The memory processes can allocate, in MiB.
    pub fn usable_mib(&self) -> u64 {
        self.memory_total.saturating_sub(self.memory_reserved) >> 20
    }
}

/// A process of the GPU's, or a model's server on the CPU.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuProcess {
    pub pid: u32,
    pub name: String,
    /// Bytes of the GPU's memory, when the driver reports them.
    pub memory: Option<u64>,
}

/// The CUDA toolkit `nvcc` belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CudaToolkit {
    pub version: Version,
    pub nvcc: PathBuf,
    /// The compute capabilities `nvcc` compiles for.
    pub compute_capabilities: Vec<(u32, u32)>,
    /// Newest GCC major version `nvcc` accepts, read from the toolkit's
    /// `crt/host_config.h`.
    pub max_gcc_major: Probed<u32>,
}

/// CUDA 13.2 is reported to produce wrong output in llama.cpp builds
/// (llama.cpp issue #21255); see `docs/toolchain.md` §1.
pub const BROKEN_TOOLKIT: (u32, u32) = (13, 2);

/// Why a CUDA toolkit cannot build the backends on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ToolkitProblem {
    #[error(
        "CUDA {}.{} is reported to produce wrong output in llama.cpp builds (llama.cpp issue #21255)",
        BROKEN_TOOLKIT.0,
        BROKEN_TOOLKIT.1
    )]
    Broken,
    #[error("it does not compile for this card, compute {}.{}", compute_capability.0, compute_capability.1)]
    WithoutCard { compute_capability: (u32, u32) },
    #[error(
        "newer than CUDA {}.{}, the newest the driver supports",
        driver.major,
        driver.minor
    )]
    NewerThanDriver { driver: Version },
}

/// The toolkit rule `doctor` and the build gate share: CUDA 13.2 is
/// refused, and the toolkit cannot be newer than the CUDA version of `gpu`'s
/// driver, and compiles for that card. An unknown card is not compared.
pub fn toolkit_problem(toolkit: &CudaToolkit, gpu: Option<&Gpu>) -> Option<ToolkitProblem> {
    let release = toolkit.version.release();
    if release == BROKEN_TOOLKIT {
        return Some(ToolkitProblem::Broken);
    }
    let gpu = gpu?;
    let driver = gpu.cuda_version;
    if release > driver.release() {
        return Some(ToolkitProblem::NewerThanDriver { driver });
    }
    let compute_capability = gpu.compute_capability;
    let compiles = toolkit.compute_capabilities.contains(&compute_capability);
    (!compiles).then_some(ToolkitProblem::WithoutCard { compute_capability })
}

/// The packages of NVIDIA's CUDA repository that make up a driver, which
/// comes from RPM Fusion only; `docs/toolchain.md` §2 sets this exclusion.
pub const DRIVER_PACKAGES: [&str; 5] = [
    "nvidia-*",
    "kmod-nvidia*",
    "xorg-x11-*nvidia*",
    "libnvidia-*",
    "dnf-plugin-nvidia",
];

/// An enabled NVIDIA CUDA repository, such as `cuda-fedora44-x86_64`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CudaRepository {
    pub id: String,
    /// The driver packages it offers despite its exclusions.
    pub driver_packages: Vec<String>,
}

/// A CDI specification of NVIDIA's GPUs, as the container toolkit writes
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdiSpec {
    pub path: PathBuf,
    /// The driver whose `libcuda.so` it mounts, such as `615.71.09`; `None`
    /// when it names none.
    pub driver: Option<String>,
    /// The host paths it mounts that are not on disk: podman starts no
    /// container with it.
    pub missing: Vec<PathBuf>,
}

/// The id dnf gives NVIDIA's CUDA repository for a Fedora release.
pub fn cuda_repository_id(fedora: u32) -> String {
    format!("cuda-fedora{fedora}-x86_64")
}

/// The repository file of NVIDIA's CUDA repository for a Fedora release.
pub fn cuda_repository_url(fedora: u32) -> String {
    format!(
        "https://developer.download.nvidia.com/compute/cuda/repos/fedora{fedora}/x86_64/cuda-fedora{fedora}.repo"
    )
}

/// True for the toolkit meta-packages that follow NVIDIA's releases:
/// `cuda-toolkit` follows the newest, `cuda-toolkit-13` the newest 13.x.
/// Only `cuda-toolkit-<major>-<minor>` stays on its version.
pub fn is_unversioned_toolkit(package: &str) -> bool {
    package == "cuda-toolkit"
        || package
            .strip_prefix("cuda-toolkit-")
            .is_some_and(|major| !major.is_empty() && major.bytes().all(|b| b.is_ascii_digit()))
}

/// The `(major, minor)` of a versioned toolkit meta-package such as
/// `cuda-toolkit-13-4`, which stays on its version.
pub fn versioned_toolkit(package: &str) -> Option<(u32, u32)> {
    let (major, minor) = package.strip_prefix("cuda-toolkit-")?.split_once('-')?;
    let number = |text: &str| {
        (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
            .then(|| text.parse().ok())
            .flatten()
    };
    Some((number(major)?, number(minor)?))
}

/// The versioned toolkit meta-package of `release`, such as
/// `cuda-toolkit-13-4`; [`versioned_toolkit`] reads it back.
pub fn toolkit_package((major, minor): (u32, u32)) -> String {
    format!("cuda-toolkit-{major}-{minor}")
}

/// The toolkit meta-packages that may be installed for `releases`:
/// `cuda-toolkit`, and for each release `cuda-toolkit-<major>` and
/// [`toolkit_package`]'s name, sorted, each once.
pub fn toolkit_meta_packages(releases: &[(u32, u32)]) -> Vec<String> {
    let mut names = vec!["cuda-toolkit".to_owned()];
    for &(major, minor) in releases {
        names.push(format!("cuda-toolkit-{major}"));
        names.push(toolkit_package((major, minor)));
    }
    names.sort();
    names.dedup();
    names
}

/// A GNU C++ compiler found on the `PATH`, such as `g++` or `g++-15`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostCompiler {
    pub command: String,
    pub path: PathBuf,
    pub version: Version,
}

/// The compiler a CUDA build should use: the newest one whose major version
/// `nvcc` accepts. On equal versions, the earlier one in `compilers` wins, so
/// the default `g++` is kept over an identical `g++-N`.
pub fn pick_host_compiler(compilers: &[HostCompiler], max_major: u32) -> Option<&HostCompiler> {
    compilers
        .iter()
        .filter(|compiler| compiler.version.major <= max_major)
        .fold(None, |best: Option<&HostCompiler>, compiler| match best {
            Some(best) if best.version >= compiler.version => Some(best),
            _ => Some(compiler),
        })
}

/// A command-line tool whose version `doctor` checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Cmake,
    Git,
    Podman,
    NvidiaCtk,
    /// Installs the Python of a build whose server runs on one.
    Uv,
}

impl Tool {
    /// The command that runs the tool.
    pub fn command(self) -> &'static str {
        match self {
            Tool::Cmake => "cmake",
            Tool::Git => "git",
            Tool::Podman => "podman",
            Tool::NvidiaCtk => "nvidia-ctk",
            Tool::Uv => "uv",
        }
    }

    /// The command that installs the tool on Fedora.
    pub fn install(self) -> &'static str {
        match self {
            Tool::Cmake => "sudo dnf install cmake",
            Tool::Git => "sudo dnf install git",
            Tool::Podman => "sudo dnf install podman",
            Tool::NvidiaCtk => {
                "sudo dnf install nvidia-container-toolkit   # from NVIDIA's repository, docs/toolchain.md §5"
            }
            Tool::Uv => "sudo dnf install uv",
        }
    }

    /// The command that replaces the tool when it is too old. `uv` may be
    /// the one its own installer puts in `~/.local/bin`, ahead on the `PATH`
    /// of the package's, which would change nothing.
    pub fn upgrade(self) -> &'static str {
        match self {
            Tool::Uv => "uv self update   # or, installed by dnf: sudo dnf upgrade uv",
            Tool::Cmake | Tool::Git | Tool::Podman | Tool::NvidiaCtk => self.install(),
        }
    }

    /// The oldest version a native build accepts, for the build tools.
    pub fn minimum(self) -> Option<Version> {
        match self {
            // ggml's CUDA backend: `cmake_minimum_required(VERSION 3.18)`.
            Tool::Cmake => Some(Version::new(3, 18, 0)),
            // A partial clone (`--filter=blob:none`) whose checkout and
            // `rev-parse` fetch missing objects lazily: 2.19.0 made clone
            // check what it receives, and 2.19.2 fixed the lazy fetch.
            Tool::Git => Some(Version::new(2, 19, 2)),
            // The first to offer Python 3.13.12 (its changelog), which
            // Basalt's recipe installs.
            Tool::Uv => Some(Version::new(0, 9, 30)),
            Tool::Podman | Tool::NvidiaCtk => None,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn each_tool_names_its_install_command() {
        assert_eq!(Tool::Cmake.install(), "sudo dnf install cmake");
        assert_eq!(Tool::Git.install(), "sudo dnf install git");
        assert_eq!(Tool::Podman.install(), "sudo dnf install podman");
        assert_eq!(Tool::Uv.install(), "sudo dnf install uv");
        assert_eq!(
            Tool::NvidiaCtk.install(),
            "sudo dnf install nvidia-container-toolkit   # from NVIDIA's repository, docs/toolchain.md §5"
        );
    }

    #[test]
    fn version_parses_one_to_three_components() {
        assert_eq!(Version::parse("13"), Some(Version::new(13, 0, 0)));
        assert_eq!(Version::parse("13.2"), Some(Version::new(13, 2, 0)));
        assert_eq!(Version::parse("13.2.86"), Some(Version::new(13, 2, 86)));
        assert_eq!(Version::parse(" 4.3.0\n"), Some(Version::new(4, 3, 0)));
    }

    #[test]
    fn version_ignores_suffixes_and_extra_components() {
        assert_eq!(Version::parse("2.45.0-rc1"), Some(Version::new(2, 45, 0)));
        assert_eq!(Version::parse("1.2.3.4"), Some(Version::new(1, 2, 3)));
    }

    #[test]
    fn version_needs_a_numeric_major() {
        assert_eq!(Version::parse(""), None);
        assert_eq!(Version::parse("V13.2"), None);
        assert_eq!(Version::parse("unknown"), None);
    }

    #[test]
    fn versions_order_numerically() {
        assert!(Version::new(13, 10, 0) > Version::new(13, 9, 99));
        assert_eq!(Version::new(13, 2, 86).release(), (13, 2));
        assert_eq!(Version::new(13, 2, 86).to_string(), "13.2.86");
    }

    fn gxx(command: &str, version: Version) -> HostCompiler {
        HostCompiler {
            command: command.to_owned(),
            path: PathBuf::from("/usr/bin").join(command),
            version,
        }
    }

    #[test]
    fn host_compiler_skips_versions_nvcc_rejects() {
        let compilers = [
            gxx("g++", Version::new(16, 2, 1)),
            gxx("g++-15", Version::new(15, 3, 1)),
            gxx("g++-14", Version::new(14, 3, 0)),
        ];
        let picked = pick_host_compiler(&compilers, 15).map(|c| c.command.as_str());
        assert_eq!(picked, Some("g++-15"));
    }

    #[test]
    fn host_compiler_keeps_the_default_when_accepted() {
        let compilers = [
            gxx("g++", Version::new(15, 3, 1)),
            gxx("g++-15", Version::new(15, 3, 1)),
            gxx("g++-14", Version::new(14, 3, 0)),
        ];
        let picked = pick_host_compiler(&compilers, 15).map(|c| c.command.as_str());
        assert_eq!(picked, Some("g++"));
    }

    #[test]
    fn host_compiler_prefers_a_newer_gxx_n_to_an_older_default() {
        // In the order the host probe gives: `g++` first.
        let compilers = [
            gxx("g++", Version::new(14, 3, 0)),
            gxx("g++-15", Version::new(15, 3, 1)),
        ];
        let picked = pick_host_compiler(&compilers, 15).map(|c| c.command.as_str());
        assert_eq!(picked, Some("g++-15"));
    }

    #[test]
    fn host_compiler_is_none_when_every_version_is_too_new() {
        let compilers = [gxx("g++", Version::new(16, 2, 1))];
        assert_eq!(pick_host_compiler(&compilers, 15), None);
        assert_eq!(pick_host_compiler(&[], 15), None);
    }

    /// A card of `compute_capability` under a driver of CUDA 13.4.
    pub(in crate::domain) fn card(compute_capability: (u32, u32)) -> Gpu {
        Gpu {
            name: "NVIDIA GeForce".into(),
            compute_capability,
            memory_total: 0,
            memory_reserved: 0,
            memory_used: 0,
            driver_version: "615.71.09".into(),
            cuda_version: Version::new(13, 4, 0),
            processes: vec![],
        }
    }

    /// A toolkit that compiles for the RTX 20 to 50.
    fn toolkit(version: Version) -> CudaToolkit {
        CudaToolkit {
            version,
            nvcc: "/usr/local/cuda/bin/nvcc".into(),
            compute_capabilities: vec![(7, 5), (8, 6), (8, 9), (12, 0)],
            max_gcc_major: Probed::Missing,
        }
    }

    #[test]
    fn cuda_13_2_is_refused_whatever_the_driver() {
        for gpu in [Some(&card((12, 0))), None] {
            assert_eq!(
                toolkit_problem(&toolkit(Version::new(13, 2, 86)), gpu),
                Some(ToolkitProblem::Broken)
            );
        }
    }

    #[test]
    fn a_toolkit_that_does_not_compile_for_the_card_is_refused() {
        // CUDA 12.6 compiles for an RTX 20, and came before the RTX 50.
        let cuda_12_6 = CudaToolkit {
            compute_capabilities: vec![(6, 1), (7, 5), (8, 6), (8, 9)],
            ..toolkit(Version::new(12, 6, 85))
        };
        let compute_capability = (12, 0);
        let problem = toolkit_problem(&cuda_12_6, Some(&card(compute_capability)));
        assert_eq!(
            problem,
            Some(ToolkitProblem::WithoutCard { compute_capability })
        );
        assert_eq!(
            problem.unwrap().to_string(),
            "it does not compile for this card, compute 12.0"
        );
        assert_eq!(toolkit_problem(&cuda_12_6, Some(&card((7, 5)))), None);
        assert_eq!(toolkit_problem(&cuda_12_6, None), None);
    }

    #[test]
    fn a_toolkit_that_dropped_the_card_is_refused() {
        let newer_cards = CudaToolkit {
            compute_capabilities: vec![(8, 6), (8, 9), (12, 0)],
            ..toolkit(Version::new(13, 4, 92))
        };
        let compute_capability = (7, 5);
        assert_eq!(
            toolkit_problem(&newer_cards, Some(&card(compute_capability))),
            Some(ToolkitProblem::WithoutCard { compute_capability })
        );
    }

    #[test]
    fn a_toolkit_newer_than_the_driver_is_refused() {
        let driver = Version::new(13, 4, 0);
        // Its removal comes before the card it no longer compiles for.
        let newer = CudaToolkit {
            compute_capabilities: vec![],
            ..toolkit(Version::new(13, 5, 10))
        };
        assert_eq!(
            toolkit_problem(&newer, Some(&card((12, 0)))),
            Some(ToolkitProblem::NewerThanDriver { driver })
        );
        assert_eq!(
            ToolkitProblem::NewerThanDriver { driver }.to_string(),
            "newer than CUDA 13.4, the newest the driver supports"
        );
    }

    #[test]
    fn a_toolkit_up_to_the_driver_is_accepted() {
        let gpu = card((12, 0));
        for version in [Version::new(13, 4, 92), Version::new(13, 3, 0)] {
            assert_eq!(toolkit_problem(&toolkit(version), Some(&gpu)), None);
        }
        // An unknown driver is not compared.
        assert_eq!(
            toolkit_problem(&toolkit(Version::new(13, 9, 0)), None),
            None
        );
    }

    #[test]
    fn only_meta_packages_without_a_minor_version_are_unversioned() {
        assert!(is_unversioned_toolkit("cuda-toolkit"));
        assert!(is_unversioned_toolkit("cuda-toolkit-13"));
        for package in [
            "cuda-toolkit-13-4",
            "cuda-toolkit-13-4-config-common",
            "cuda-toolkit-13-config-common",
            "cuda-toolkit-config-common",
            "cuda-toolkit-",
        ] {
            assert!(!is_unversioned_toolkit(package), "{package}");
        }
    }

    #[test]
    fn versioned_meta_packages_name_their_release() {
        assert_eq!(versioned_toolkit("cuda-toolkit-13-4"), Some((13, 4)));
        for package in [
            "cuda-toolkit",
            "cuda-toolkit-13",
            "cuda-toolkit-13-4-config-common",
            "cuda-toolkit-13-config-common",
            "cuda-toolkit-config-common",
        ] {
            assert_eq!(versioned_toolkit(package), None, "{package}");
        }
    }

    #[test]
    fn a_release_names_its_versioned_meta_package() {
        assert_eq!(toolkit_package((13, 4)), "cuda-toolkit-13-4");
        assert_eq!(versioned_toolkit(&toolkit_package((13, 4))), Some((13, 4)));
    }

    #[test]
    fn the_meta_packages_of_releases_are_named_once_each() {
        assert_eq!(
            toolkit_meta_packages(&[(13, 4), (13, 2), (13, 4)]),
            [
                "cuda-toolkit",
                "cuda-toolkit-13",
                "cuda-toolkit-13-2",
                "cuda-toolkit-13-4"
            ]
        );
        assert_eq!(toolkit_meta_packages(&[]), ["cuda-toolkit"]);
    }

    #[test]
    fn the_cuda_repository_follows_the_fedora_release() {
        assert_eq!(cuda_repository_id(44), "cuda-fedora44-x86_64");
        assert_eq!(
            cuda_repository_url(45),
            "https://developer.download.nvidia.com/compute/cuda/repos/fedora45/x86_64/cuda-fedora45.repo"
        );
    }

    #[test]
    fn only_build_tools_have_a_minimum() {
        assert_eq!(Tool::Cmake.minimum(), Some(Version::new(3, 18, 0)));
        assert_eq!(Tool::Git.minimum(), Some(Version::new(2, 19, 2)));
        assert_eq!(Tool::Uv.minimum(), Some(Version::new(0, 9, 30)));
        assert_eq!(Tool::Podman.minimum(), None);
        assert_eq!(Tool::NvidiaCtk.minimum(), None);
    }

    #[test]
    fn probed_exposes_only_found_values() {
        assert_eq!(Probed::Found(3).found(), Some(&3));
        assert_eq!(Probed::<u32>::Missing.found(), None);
        assert_eq!(Probed::<u32>::Failed("boom".into()).found(), None);
    }
}

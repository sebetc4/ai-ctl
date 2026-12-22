//! Build recipes: where a project's sources live, how its releases are
//! tagged, which CMake target makes its server, and what the server runs on.
//!
//! The builder is the same for every project; everything specific to one
//! project is in its recipe, its patches in `patches/<project>/`.

use std::path::Path;

use super::machine::{Gpu, OLDEST_CARD, Version};

/// How to fetch and compile one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recipe {
    /// The project's name, as the inventory's `source = { build = "…" }`
    /// gives it.
    pub project: &'static str,
    /// The git repository the sources are cloned from.
    pub repository: &'static str,
    pub tags: TagPattern,
    /// The submodules the build needs, by path: the builder initialises
    /// these and no other, those a release holds.
    pub submodules: &'static [&'static str],
    /// The changes ai-ctl makes to the sources before it compiles them, in
    /// the order they apply.
    pub patches: &'static [Patch],
    /// The only cards the project runs on; `None` when it runs on every card
    /// ai-ctl builds for.
    pub cards: Option<Cards>,
    /// The project's own CMake options; the builder adds the CUDA and
    /// toolchain ones.
    pub cmake_flags: &'static [(&'static str, &'static str)],
    /// CMake options set only for a build of a release tag, as the project
    /// asks of whoever builds one. They change what the binary says of
    /// itself, not what it does: a build is never compared with them.
    pub release_flags: &'static [(&'static str, &'static str)],
    /// The CMake target to build, and nothing else.
    pub target: &'static str,
    /// Where the target's binary lands.
    pub artifact: Artifact,
    /// What the server runs on beside its binary; `None` for a binary that
    /// runs alone.
    pub runtime: Option<Runtime>,
    /// How the new binary shows that it runs and is the project's server.
    pub smoke_test: SmokeTest,
    /// How the binary lists the devices it sees, when it can.
    pub device_listing: Option<DeviceListing>,
}

/// The only cards a project runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cards {
    pub series: &'static str,
    pub compute_capability: (u32, u32),
}

impl Recipe {
    /// Why no build of the project runs on `gpu`'s card, `None` when one does.
    pub fn card_problem(&self, gpu: &Gpu) -> Option<String> {
        let problem = if gpu.is_too_old() {
            let (major, minor) = OLDEST_CARD;
            format!(
                "a card older than the RTX 20 series, compute {major}.{minor}, runs llama-server's \
                 container images alone, CUDA 13 no longer compiling for it"
            )
        } else {
            let Cards {
                series,
                compute_capability: (major, minor),
            } = self
                .cards
                .filter(|cards| cards.compute_capability != gpu.compute_capability)?;
            format!(
                "{} runs on the {series} series alone, compute {major}.{minor}",
                self.project
            )
        };
        let (major, minor) = gpu.compute_capability;
        Some(format!(
            "{problem}, and this machine's card is {}, compute {major}.{minor}",
            gpu.name
        ))
    }

    /// The binary's file name, such as `llama-server`.
    pub fn binary(&self) -> &'static str {
        let path = self.artifact.path();
        Path::new(path)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(path)
    }

    /// The binary's path in its installed build's directory: its file name,
    /// or the artifact's own path when it has a runtime, whose files the
    /// server finds from the directory above its binary's.
    pub fn installed_path(&self) -> &'static str {
        match self.runtime {
            Some(_) => self.artifact.path(),
            None => self.binary(),
        }
    }
}

/// Where a target's binary lands, relative to one of the two trees of its
/// compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Artifact {
    /// CMake's build tree.
    BuildTree(&'static str),
    /// The sources, for a project whose CMake puts its programs there.
    SourceTree(&'static str),
}

impl Artifact {
    /// The path in its tree.
    pub fn path(self) -> &'static str {
        match self {
            Artifact::BuildTree(path) | Artifact::SourceTree(path) => path,
        }
    }
}

/// What a server written in Python runs on, installed beside its binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Runtime {
    /// The files and directories of the sources the server reads, each
    /// installed at its own path. `pyproject.toml` and `uv.lock`, which name
    /// and pin its packages, are among them.
    pub files: &'static [&'static str],
    /// The Python installed with it, which no other build and no package of
    /// the system shares.
    pub python: Version,
}

/// The directory of a build's own Python, in the build's.
pub const PYTHON_HOME: &str = "python";
/// The interpreter of a build's own Python, in the build's directory.
pub const PYTHON: &str = "python/bin/python3";
/// The environment a build's own Python runs in, wherever ai-ctl or the
/// gateway starts it: none of the packages the user installed for a Python
/// of their own, which it would import ahead of those the build pins. An
/// empty value takes the variable out: Python ignores an empty one, and the
/// gateway's configuration can only overwrite what llama-swap passes on.
pub const PYTHON_ISOLATION: &[(&str, &str)] = &[
    ("PYTHONNOUSERSITE", "1"),
    ("PYTHONPATH", ""),
    ("PYTHONHOME", ""),
];

/// A change ai-ctl makes to a project's sources, such as the check of the
/// key a server lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Patch {
    /// The file name the build records it under, such as `api-key.patch`.
    pub name: &'static str,
    /// A unified diff, as `git diff` prints it.
    pub diff: &'static str,
}

/// A patch the checked-out tree refused, with what the tool said: the one
/// failure another release may not meet.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PatchRefused(pub String);

/// How a project names its release tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TagPattern {
    /// A prefix, a release number and the short hash of its commit, such as
    /// stable-diffusion.cpp's `master-975-95b3090`.
    NumberedWithCommit { prefix: &'static str },
    /// A prefix and a version `X.Y.Z`, such as whisper.cpp's `v1.9.5`;
    /// nothing may follow it, so neither `v1.7.4-pre-1` nor llama.cpp's
    /// `v1.0.0-b12359-b1b770d` is a release.
    Version { prefix: &'static str },
}

impl TagPattern {
    /// The numbers the tag's release is ordered by, or `None` when the tag
    /// is not a release.
    pub fn release(&self, tag: &str) -> Option<Vec<u64>> {
        match self {
            TagPattern::NumberedWithCommit { prefix } => {
                let (release, hash) = tag.strip_prefix(prefix)?.split_once('-')?;
                let release = number(release)?;
                let hash = !hash.is_empty()
                    && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
                hash.then(|| vec![release])
            }
            TagPattern::Version { prefix } => {
                let numbers = tag.strip_prefix(prefix)?.split('.').map(number);
                let numbers: Vec<u64> = numbers.collect::<Option<_>>()?;
                (numbers.len() == 3).then_some(numbers)
            }
        }
    }

    /// The newest release among `tags`; other tags are ignored.
    pub fn newest<'a>(&self, tags: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
        tags.into_iter()
            .filter_map(|tag| self.release(tag).map(|numbers| (numbers, tag)))
            .max_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, tag)| tag)
    }

    /// The glob `git tag --list` narrows the tags with. It lets through
    /// tags that are not releases, such as `v1.0.0-b12359-b1b770d`:
    /// [`TagPattern::release`] has the last word.
    pub fn glob(&self) -> String {
        match self {
            TagPattern::NumberedWithCommit { prefix } | TagPattern::Version { prefix } => {
                format!("{prefix}[0-9]*")
            }
        }
    }
}

/// A release number: decimal digits only, so that `+1` is not one.
fn number(text: &str) -> Option<u64> {
    let digits = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if digits { text.parse().ok() } else { None }
}

/// Arguments the new binary runs with, and a text its output must hold:
/// its exit status alone proves little, since `whisper-server` exits 0 on
/// an argument it does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmokeTest {
    pub args: &'static [&'static str],
    pub prints: &'static str,
}

/// Arguments that make a binary print the devices it sees, one per line,
/// such as `  CUDA0: NVIDIA GeForce RTX 5090 Laptop GPU (24463 MiB, …)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceListing {
    pub args: &'static [&'static str],
}

/// The CUDA devices in a device listing: the lines naming `CUDA<n>`, then
/// `:` as llama-server prints them or a tab as sd-server does, or naming
/// `CUDA:<n>` then a space, as audiocpp_server does.
pub fn cuda_devices(listing: &str) -> Vec<&str> {
    listing
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.strip_prefix("CUDA").is_some_and(|device| {
                let (index, separators) = match device.strip_prefix(':') {
                    Some(index) => (index, &[' '][..]),
                    None => (device, &[':', '\t'][..]),
                };
                let digits = index.bytes().take_while(u8::is_ascii_digit).count();
                digits > 0 && index[digits..].starts_with(separators)
            })
        })
        .collect()
}

/// llama.cpp: releases are tagged `vX.Y.Z` each week, beside the nightly
/// `b<number>` tags, which are not releases; the server is the
/// `llama-server` target, in `tools/server`, built without its web UI.
pub const LLAMA_CPP: Recipe = Recipe {
    project: "llama.cpp",
    repository: "https://github.com/ggml-org/llama.cpp.git",
    tags: TagPattern::Version { prefix: "v" },
    submodules: &[],
    patches: &[],
    cards: None,
    cmake_flags: &[
        // `tools/` holds the server; only the target below is compiled.
        ("LLAMA_BUILD_TOOLS", "ON"),
        ("LLAMA_BUILD_SERVER", "ON"),
        ("LLAMA_BUILD_TESTS", "OFF"),
        ("LLAMA_BUILD_EXAMPLES", "OFF"),
        // The unified `llama` binary, which is not needed.
        ("LLAMA_BUILD_APP", "OFF"),
        // No web UI: the build would download it from a Hugging Face
        // bucket, falling back to its mutable `latest`, outside the commit,
        // and compile its file names into the server's code.
        ("LLAMA_USE_PREBUILT_UI", "OFF"),
    ],
    // `--version` prints the release's version, `1.0.0`, where a development
    // build prints `1.0.0-dev`: llama.cpp asks the option off "when making a
    // release from a release tag" (CMakeLists.txt). Its own binaries and
    // images of a release are its nightly's, which print `1.0.0-dev`.
    release_flags: &[("LLAMA_BUILD_IS_DEV", "OFF")],
    target: "llama-server",
    artifact: Artifact::BuildTree("bin/llama-server"),
    runtime: None,
    smoke_test: SmokeTest {
        args: &["--version"],
        prints: "version: ",
    },
    device_listing: Some(DeviceListing {
        args: &["--list-devices"],
    }),
};

/// whisper.cpp: releases are tagged `vX.Y.Z`; the server is the
/// `whisper-server` target, in `examples/server`, which ggml's own examples
/// option adds. It has neither `--version` nor a device listing: its help
/// shows it runs. Its patches make it require the gateway's key and bind as
/// llama-server does, refusing a port another server listens on.
pub const WHISPER_CPP: Recipe = Recipe {
    project: "whisper.cpp",
    repository: "https://github.com/ggml-org/whisper.cpp.git",
    tags: TagPattern::Version { prefix: "v" },
    submodules: &[],
    patches: &[
        Patch {
            name: "api-key.patch",
            diff: include_str!("patches/whisper.cpp/api-key.patch"),
        },
        Patch {
            name: "reuse-address.patch",
            diff: include_str!("patches/whisper.cpp/reuse-address.patch"),
        },
    ],
    cards: None,
    cmake_flags: &[
        ("WHISPER_BUILD_TESTS", "OFF"),
        ("WHISPER_BUILD_EXAMPLES", "ON"),
    ],
    release_flags: &[],
    target: "whisper-server",
    artifact: Artifact::BuildTree("bin/whisper-server"),
    runtime: None,
    smoke_test: SmokeTest {
        args: &["--help"],
        prints: "--inference-path",
    },
    device_listing: None,
};

/// stable-diffusion.cpp: releases are tagged `master-<N>-<hash>` several
/// times a day; the server is the `sd-server` target, in `examples/server`.
/// Of its submodules, only its fork of ggml is needed, with the CUTLASS its
/// CUDA kernels are built with, in `thirdparty/`. WebP and
/// WebM are off, and the web frontend, which `pnpm install` would fetch at
/// build time, is not built. OpenSSL is off, so that the server refuses to
/// download the files a DGL script names (#2632). Its patches bind as llama-server does, refusing
/// a port another server listens on; let a request wait for its job's result,
/// which the gateway would otherwise stop for another model's; and load
/// Z-Image's weights as their publisher splits them. The server takes the
/// gateway's key by an option of its own.
pub const STABLE_DIFFUSION_CPP: Recipe = Recipe {
    project: "stable-diffusion.cpp",
    repository: "https://github.com/leejet/stable-diffusion.cpp.git",
    tags: TagPattern::NumberedWithCommit { prefix: "master-" },
    submodules: &["ggml", "thirdparty/cutlass"],
    patches: &[
        Patch {
            name: "reuse-address.patch",
            diff: include_str!("patches/stable-diffusion.cpp/reuse-address.patch"),
        },
        Patch {
            name: "wait-for-job.patch",
            diff: include_str!("patches/stable-diffusion.cpp/wait-for-job.patch"),
        },
        Patch {
            name: "z-image-parts.patch",
            diff: include_str!("patches/stable-diffusion.cpp/z-image-parts.patch"),
        },
    ],
    cards: None,
    cmake_flags: &[
        ("SD_CUDA", "ON"),
        ("SD_BUILD_EXAMPLES", "ON"),
        ("SD_SERVER_BUILD_FRONTEND", "OFF"),
        ("SD_WEBP", "OFF"),
        ("SD_WEBM", "OFF"),
        ("SD_OPENSSL", "OFF"),
    ],
    release_flags: &[],
    target: "sd-server",
    artifact: Artifact::BuildTree("bin/sd-server"),
    runtime: None,
    smoke_test: SmokeTest {
        args: &["--version"],
        prints: "stable-diffusion.cpp version",
    },
    device_listing: Some(DeviceListing {
        args: &["--list-devices"],
    }),
};

/// audio.cpp: releases are tagged `vX.Y.Z`; the server is the
/// `audiocpp_server` target. ggml is vendored, and its one submodule, of
/// optional modules, has an SSH URL that needs a key to fetch: it is left
/// out. A deployment build compiles the model specs of its commit into the
/// binary, without which a model from a publisher's safetensors cannot
/// start. Its patch makes it require the gateway's key.
pub const AUDIO_CPP: Recipe = Recipe {
    project: "audio.cpp",
    repository: "https://github.com/0xShug0/audio.cpp.git",
    tags: TagPattern::Version { prefix: "v" },
    submodules: &[],
    patches: &[Patch {
        name: "api-key.patch",
        diff: include_str!("patches/audio.cpp/api-key.patch"),
    }],
    cards: None,
    cmake_flags: &[
        ("ENGINE_ENABLE_CUDA", "ON"),
        ("ENGINE_ENABLE_NATIVE_CPU", "ON"),
        ("AUDIOCPP_DEPLOYMENT_BUILD", "ON"),
    ],
    release_flags: &[],
    target: "audiocpp_server",
    artifact: Artifact::BuildTree("bin/audiocpp_server"),
    runtime: None,
    smoke_test: SmokeTest {
        args: &["--version"],
        prints: "audio.cpp ",
    },
    device_listing: Some(DeviceListing {
        args: &["--list-devices"],
    }),
};

/// Basalt: releases are tagged `vX.Y.Z`, beside test builds such as
/// `v0.8.0-test.vmm3`; the engine is the `basalt` target, which its CMake
/// puts in `bin/` of the sources, and `basalt serve` runs the HTTP server,
/// written in Python, from the directory above. It is built for the
/// architectures of the two models it serves. It shares nothing with ggml:
/// the ggml options the builder sets for every project change nothing here.
pub const BASALT: Recipe = Recipe {
    project: "basalt",
    repository: "https://github.com/jesdga95/basalt.git",
    tags: TagPattern::Version { prefix: "v" },
    submodules: &[],
    patches: &[],
    cards: Some(Cards {
        series: "RTX 50",
        compute_capability: (12, 0),
    }),
    cmake_flags: &[
        ("BASALT_MODELS", "qwen4exp;qwen35"),
        // The environment Basalt's build would make runs an interpreter
        // kept in uv's cache: emptying it would break an installed build.
        ("BASALT_PYTHON_ENV", "OFF"),
    ],
    release_flags: &[],
    target: "basalt",
    artifact: Artifact::SourceTree("bin/basalt"),
    runtime: Some(Runtime {
        files: &[
            "serve",
            "data",
            "tools",
            // Searched and read by its web console's chat.
            "docs",
            "pyproject.toml",
            "uv.lock",
            "LICENSE",
            "THIRD_PARTY_LICENSES",
        ],
        python: Version::new(3, 13, 12),
    }),
    // The GPU, cuBLAS, the interpreter and its packages against `uv.lock`,
    // in text: a failure is a line that says what is missing. `doctor` fails
    // on a port another program holds, by default the gateway's.
    smoke_test: SmokeTest {
        args: &["doctor", "--python", PYTHON, "--port", "0"],
        prints: "with the packages uv.lock pins",
    },
    // `doctor` fails without a GPU it can use.
    device_listing: None,
};

/// Every recipe ai-ctl ships.
pub const RECIPES: &[Recipe] = &[
    LLAMA_CPP,
    WHISPER_CPP,
    STABLE_DIFFUSION_CPP,
    AUDIO_CPP,
    BASALT,
];

/// The recipe of `project`.
pub fn recipe(project: &str) -> Option<&'static Recipe> {
    RECIPES.iter().find(|recipe| recipe.project == project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::machine::tests::card;

    const SD_CPP_TAGS: TagPattern = TagPattern::NumberedWithCommit { prefix: "master-" };
    const VERSION_TAGS: TagPattern = TagPattern::Version { prefix: "v" };

    #[test]
    fn llama_cpp_is_the_shipped_recipe() {
        let recipe = recipe("llama.cpp").unwrap();
        assert_eq!(recipe.target, "llama-server");
        assert_eq!(recipe.binary(), "llama-server");
        assert!(recipe.repository.starts_with("https://"));
        assert_eq!(super::recipe("nope.cpp"), None);
        // Its web UI would be downloaded at build time from a mutable
        // bucket, outside the commit, and compiled into the server.
        assert!(
            recipe
                .cmake_flags
                .contains(&("LLAMA_USE_PREBUILT_UI", "OFF"))
        );
    }

    #[test]
    fn llama_cpp_releases_are_its_versions_not_its_nightly_tags() {
        let tags = recipe("llama.cpp").unwrap().tags;
        assert_eq!(tags.release("v1.0.0"), Some(vec![1, 0, 0]));
        // A nightly tag, and the one that names a release's nightly.
        for tag in ["b12359", "v1.0.0-b12359-b1b770d"] {
            assert_eq!(tags.release(tag), None, "{tag}");
        }
        assert_eq!(
            tags.newest(["b12359", "v0.9.0", "v1.0.0-b12359-b1b770d", "v1.0.0"]),
            Some("v1.0.0")
        );
        assert_eq!(tags.glob(), "v[0-9]*");
    }

    #[test]
    fn whisper_cpp_is_built_as_phase_0_built_it_by_hand() {
        let recipe = recipe("whisper.cpp").expect("whisper.cpp is shipped");
        assert_eq!(recipe.binary(), "whisper-server");
        let tags = include_str!("../../tests/fixtures/whisper.cpp-git-tag-list.txt");
        assert_eq!(recipe.tags.newest(tags.lines()), Some("v1.9.5"));
        // No `--version` and no device listing: its help shows it runs.
        let help = include_str!("../../tests/fixtures/whisper-server-v1.9.5-help.txt");
        assert!(help.contains(recipe.smoke_test.prints));
        assert_eq!(recipe.device_listing, None);
        let patches: Vec<&str> = recipe.patches.iter().map(|patch| patch.name).collect();
        assert_eq!(patches, ["api-key.patch", "reuse-address.patch"]);
    }

    #[test]
    fn stable_diffusion_cpp_is_built_as_phase_0_built_it_by_hand() {
        let recipe = recipe("stable-diffusion.cpp").expect("stable-diffusion.cpp is shipped");
        assert_eq!(recipe.binary(), "sd-server");
        let tags = include_str!("../../tests/fixtures/stable-diffusion.cpp-git-tag-list.txt");
        assert_eq!(recipe.tags.newest(tags.lines()), Some("master-975-95b3090"));
        // Its fork of ggml alone, with the CUTLASS ggml builds with, which
        // sd.cpp holds itself since `master-1071`: the other submodules
        // would add WebP, WebM and a frontend that `pnpm install` fetches at
        // build time.
        assert_eq!(recipe.submodules, ["ggml", "thirdparty/cutlass"]);
        let version = include_str!("../../tests/fixtures/sd-server-master-975-version.txt");
        assert!(version.contains(recipe.smoke_test.prints));
        let listing = include_str!("../../tests/fixtures/sd-server-master-975-list-devices.txt");
        assert_eq!(
            recipe.device_listing.map(|listing| listing.args),
            Some(&["--list-devices"][..])
        );
        assert_eq!(cuda_devices(listing).len(), 1);
        // No patch for a failed `listen`: since `master-1213` (#2540) the
        // server binds before it listens and ends with 1 when it cannot.
        let patches: Vec<&str> = recipe.patches.iter().map(|patch| patch.name).collect();
        assert_eq!(
            patches,
            [
                "reuse-address.patch",
                "wait-for-job.patch",
                "z-image-parts.patch"
            ]
        );
    }

    #[test]
    fn audio_cpp_is_built_as_phase_0_built_it_by_hand() {
        let recipe = recipe("audio.cpp").expect("audio.cpp is shipped");
        assert_eq!(recipe.binary(), "audiocpp_server");
        let tags = include_str!("../../tests/fixtures/audio.cpp-git-tag-list.txt");
        assert_eq!(recipe.tags.newest(tags.lines()), Some("v0.9.2"));
        // Its one submodule has an SSH URL, which needs a key to fetch.
        assert!(recipe.submodules.is_empty());
        let version = include_str!("../../tests/fixtures/audiocpp_server-v0.9.2-version.txt");
        assert!(version.contains(recipe.smoke_test.prints));
        let listing = include_str!("../../tests/fixtures/audiocpp_server-v0.9.2-list-devices.txt");
        assert_eq!(
            recipe.device_listing.map(|listing| listing.args),
            Some(&["--list-devices"][..])
        );
        assert_eq!(cuda_devices(listing).len(), 1);
        let patches: Vec<&str> = recipe.patches.iter().map(|patch| patch.name).collect();
        assert_eq!(patches, ["api-key.patch"]);
    }

    #[test]
    fn basalt_is_built_as_phase_0_installed_it_by_hand() {
        let recipe = recipe("basalt").expect("basalt is shipped");
        assert_eq!(recipe.repository, "https://github.com/jesdga95/basalt.git");
        // `v0.8.0-test.vmm3` is a test build, not a release.
        let tags = include_str!("../../tests/fixtures/basalt-git-tag-list.txt");
        assert_eq!(recipe.tags.newest(tags.lines()), Some("v0.8.0"));
        // Its CMake puts the binary in the sources, and the server finds its
        // files from the directory above the binary's.
        assert_eq!(recipe.artifact, Artifact::SourceTree("bin/basalt"));
        assert_eq!(recipe.binary(), "basalt");
        assert_eq!(recipe.installed_path(), "bin/basalt");
        // The two models' architectures, and no environment of its own, whose
        // interpreter lives in uv's cache, outside the build.
        assert_eq!(
            recipe.cmake_flags,
            [
                ("BASALT_MODELS", "qwen4exp;qwen35"),
                ("BASALT_PYTHON_ENV", "OFF"),
            ]
        );
        let runtime = recipe.runtime.expect("its server runs on Python");
        assert_eq!(runtime.python, Version::new(3, 13, 12));
        assert_eq!(
            runtime.files,
            [
                "serve",
                "data",
                "tools",
                "docs",
                "pyproject.toml",
                "uv.lock",
                "LICENSE",
                "THIRD_PARTY_LICENSES",
            ]
        );
    }

    #[test]
    fn basalt_alone_does_not_run_on_every_card() {
        let rtx_2060 = Gpu {
            name: "NVIDIA GeForce RTX 2060".into(),
            ..card((7, 5))
        };
        for recipe in RECIPES {
            let problem = recipe.card_problem(&rtx_2060);
            assert_eq!(problem.is_some(), recipe.project == "basalt");
        }
        assert_eq!(
            BASALT.card_problem(&rtx_2060).as_deref(),
            Some(
                "basalt runs on the RTX 50 series alone, compute 12.0, and this machine's card is NVIDIA GeForce RTX 2060, compute 7.5"
            )
        );
        assert_eq!(BASALT.card_problem(&card((12, 0))), None);
    }

    #[test]
    fn no_project_runs_on_a_card_older_than_the_rtx_20_series() {
        for recipe in RECIPES {
            assert_eq!(
                recipe.card_problem(&card((7, 0))).as_deref(),
                Some(
                    "a card older than the RTX 20 series, compute 7.5, runs llama-server's container images alone, CUDA 13 no longer compiling for it, and this machine's card is NVIDIA GeForce, compute 7.0"
                )
            );
        }
    }

    #[test]
    fn basalts_smoke_test_passes_beside_a_running_gateway() {
        let recipe = recipe("basalt").expect("basalt is shipped");
        let doctor = include_str!("../../tests/fixtures/basalt-0.10.0-doctor.txt");
        assert!(doctor.contains(recipe.smoke_test.prints));
        // On the build's own Python; `doctor` refuses a port another program
        // holds, 8080 by default, which is the gateway's.
        assert_eq!(
            recipe.smoke_test.args,
            ["doctor", "--python", PYTHON, "--port", "0"]
        );
        assert_eq!(recipe.device_listing, None);
    }

    #[test]
    fn a_recipe_with_a_runtime_installs_the_lock_its_python_is_made_from() {
        assert!(PYTHON.starts_with(&format!("{PYTHON_HOME}/")));
        for recipe in RECIPES {
            let Some(runtime) = recipe.runtime else {
                // A binary that runs alone sits at the top of its build.
                assert_eq!(recipe.installed_path(), recipe.binary());
                continue;
            };
            for file in ["pyproject.toml", "uv.lock"] {
                assert!(runtime.files.contains(&file), "{}: {file}", recipe.project);
            }
            assert!(!runtime.files.contains(&PYTHON_HOME), "{}", recipe.project);
        }
    }

    #[test]
    fn each_new_recipe_keeps_the_repository_and_options_it_is_built_with() {
        let whisper = recipe("whisper.cpp").unwrap();
        assert_eq!(
            whisper.repository,
            "https://github.com/ggml-org/whisper.cpp.git"
        );
        assert_eq!(
            whisper.cmake_flags,
            [
                ("WHISPER_BUILD_TESTS", "OFF"),
                ("WHISPER_BUILD_EXAMPLES", "ON")
            ]
        );
        let sd = recipe("stable-diffusion.cpp").unwrap();
        assert_eq!(
            sd.repository,
            "https://github.com/leejet/stable-diffusion.cpp.git"
        );
        // Without the frontend off, the build runs `pnpm install`; without
        // OpenSSL off, the server downloads what a DGL script names (#2632).
        assert_eq!(
            sd.cmake_flags,
            [
                ("SD_CUDA", "ON"),
                ("SD_BUILD_EXAMPLES", "ON"),
                ("SD_SERVER_BUILD_FRONTEND", "OFF"),
                ("SD_WEBP", "OFF"),
                ("SD_WEBM", "OFF"),
                ("SD_OPENSSL", "OFF"),
            ]
        );
        let audio = recipe("audio.cpp").unwrap();
        assert_eq!(audio.repository, "https://github.com/0xShug0/audio.cpp.git");
        // Without a deployment build, a model from safetensors cannot start.
        assert_eq!(
            audio.cmake_flags,
            [
                ("ENGINE_ENABLE_CUDA", "ON"),
                ("ENGINE_ENABLE_NATIVE_CPU", "ON"),
                ("AUDIOCPP_DEPLOYMENT_BUILD", "ON"),
            ]
        );
    }

    #[test]
    fn shipped_patches_are_diffs_under_plain_names() {
        for recipe in RECIPES {
            for (i, patch) in recipe.patches.iter().enumerate() {
                let stem = patch.name.strip_suffix(".patch").unwrap_or("");
                assert!(
                    !stem.is_empty()
                        && stem
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                    "{}: {}",
                    recipe.project,
                    patch.name
                );
                assert!(
                    recipe.patches[i + 1..]
                        .iter()
                        .all(|other| other.name != patch.name),
                    "{}: {} twice",
                    recipe.project,
                    patch.name
                );
                assert!(patch.diff.starts_with("diff --git a/"), "{}", patch.name);
                assert!(patch.diff.ends_with('\n'), "{}", patch.name);
            }
        }
    }

    #[test]
    fn recipe_projects_are_unique() {
        for (i, recipe) in RECIPES.iter().enumerate() {
            assert!(
                RECIPES[i + 1..]
                    .iter()
                    .all(|other| other.project != recipe.project),
                "{} is shipped twice",
                recipe.project
            );
        }
    }

    #[test]
    fn recipes_leave_toolchain_and_cuda_options_to_the_builder() {
        for recipe in RECIPES {
            for (name, _) in recipe.cmake_flags.iter().chain(recipe.release_flags) {
                assert!(
                    !name.starts_with("CMAKE_") && !name.starts_with("GGML_CUDA"),
                    "{}: {name}",
                    recipe.project
                );
            }
        }
    }

    #[test]
    fn the_newest_release_is_compared_numerically() {
        let tags = [
            "master-999-77b72a2",
            "master-1043-0a1b2c3",
            "master-1000-0a1b2c3",
            "gguf-v0.17.1",
        ];
        assert_eq!(SD_CPP_TAGS.newest(tags), Some("master-1043-0a1b2c3"));
        assert_eq!(
            SD_CPP_TAGS.newest(["master-9-a", "master-10-b"]),
            Some("master-10-b")
        );
        assert_eq!(SD_CPP_TAGS.newest(["master"]), None);
        assert_eq!(SD_CPP_TAGS.newest([]), None);
    }

    #[test]
    fn stable_diffusion_cpp_releases_carry_their_commit() {
        assert_eq!(SD_CPP_TAGS.release("master-975-95b3090"), Some(vec![975]));
        assert_eq!(SD_CPP_TAGS.release("master-1-a"), Some(vec![1]));
        for tag in [
            // The older form, whose hash can be all digits.
            "master-0739361",
            "master-004dfbe",
            "workflow-302-fad6178",
            "master-975",
            "master-975-",
            "master--95b3090",
            "master-+975-95b3090",
            "master-975-95B3090",
            "master-975-95b3090-x",
            "master-975-95g3090",
        ] {
            assert_eq!(SD_CPP_TAGS.release(tag), None, "{tag}");
        }
    }

    #[test]
    fn version_releases_are_three_numbers_and_nothing_after() {
        assert_eq!(VERSION_TAGS.release("v1.9.5"), Some(vec![1, 9, 5]));
        assert_eq!(VERSION_TAGS.release("v0.10.20"), Some(vec![0, 10, 20]));
        for tag in [
            "v1.7.4-pre-1",
            "v1.7.2-pre",
            "v0.9.2-drama3-base-small",
            "v0.1.0-windows-prebuilt",
            "release-0.4.2",
            "1.0.3",
            "b2250",
            "V1.9.5",
            "v1.9",
            "v1.9.5.1",
            "v1..5",
            "v1.9.",
            "v.1.9",
            "v1.+9.5",
        ] {
            assert_eq!(VERSION_TAGS.release(tag), None, "{tag}");
        }
    }

    #[test]
    fn versions_are_compared_number_by_number() {
        assert_eq!(
            VERSION_TAGS.newest(["v1.9.5", "v1.10.0", "v1.9.10"]),
            Some("v1.10.0")
        );
        assert_eq!(VERSION_TAGS.newest(["v1.9.10", "v1.9.5"]), Some("v1.9.10"));
        assert_eq!(VERSION_TAGS.newest(["v0.9.2", "v1.0.0"]), Some("v1.0.0"));
    }

    #[test]
    fn the_newest_release_of_each_captured_tag_list() {
        // `git tag --list` of each clone, captured on 2026-10-20, and on
        // 2026-12-17 for Basalt.
        let lists = [
            (
                VERSION_TAGS,
                include_str!("../../tests/fixtures/whisper.cpp-git-tag-list.txt"),
                40,
                "v1.9.5",
            ),
            (
                VERSION_TAGS,
                include_str!("../../tests/fixtures/audio.cpp-git-tag-list.txt"),
                11,
                "v0.9.2",
            ),
            (
                SD_CPP_TAGS,
                include_str!("../../tests/fixtures/stable-diffusion.cpp-git-tag-list.txt"),
                539,
                "master-975-95b3090",
            ),
            (
                VERSION_TAGS,
                include_str!("../../tests/fixtures/basalt-git-tag-list.txt"),
                21,
                "v0.8.0",
            ),
        ];
        for (pattern, list, releases, newest) in lists {
            let found = list.lines().filter(|tag| pattern.release(tag).is_some());
            assert_eq!(found.count(), releases, "{newest}");
            assert_eq!(pattern.newest(list.lines()), Some(newest));
        }
    }

    #[test]
    fn ls_remote_narrows_to_tags_starting_like_releases() {
        assert_eq!(SD_CPP_TAGS.glob(), "master-[0-9]*");
        assert_eq!(VERSION_TAGS.glob(), "v[0-9]*");
    }

    #[test]
    fn cuda_devices_are_read_from_the_listing() {
        // `llama-server --list-devices` of b11538 on this machine.
        let listing = include_str!("../../tests/fixtures/llama-server-list-devices.txt");
        assert_eq!(
            cuda_devices(listing),
            ["CUDA0: NVIDIA GeForce RTX 5090 Laptop GPU (24075 MiB, 23798 MiB free)"]
        );
        assert!(cuda_devices("Available devices:\n").is_empty());
        assert!(cuda_devices("CUDA: no device\nCUDAx: y\n  Vulkan0: other\n").is_empty());
    }

    #[test]
    fn cuda_devices_are_read_from_each_servers_listing() {
        // `--list-devices` of phase 0's builds, both streams.
        let sd_server = include_str!("../../tests/fixtures/sd-server-master-975-list-devices.txt");
        assert_eq!(
            cuda_devices(sd_server),
            ["CUDA0\tNVIDIA GeForce RTX 5090 Laptop GPU"]
        );
        let audiocpp_server =
            include_str!("../../tests/fixtures/audiocpp_server-v0.9.2-list-devices.txt");
        assert_eq!(
            cuda_devices(audiocpp_server),
            ["CUDA:0 \"NVIDIA GeForce RTX 5090 Laptop GPU\" [GPU]"]
        );
        assert_eq!(
            cuda_devices("CUDA12\tx\nCUDA:12 x\n"),
            ["CUDA12\tx", "CUDA:12 x"]
        );
        for line in [
            "CUDA0",
            "CUDA0 x",
            "CUDA:0",
            "CUDA:0\tx",
            "CUDA:0:x",
            "CUDA: 0 x",
            "CUDA:x y",
            "CUDA\tx",
            "ggml_cuda_init: found 1 CUDA devices (Total VRAM: 24075 MiB):",
            "select with: --backend <cuda|hip|vulkan|metal|cpu> --device <index>",
        ] {
            assert!(cuda_devices(line).is_empty(), "{line}");
        }
    }
}

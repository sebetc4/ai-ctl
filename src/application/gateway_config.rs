//! `gateway config`: the gateway's configuration, generated from the
//! installed inventory, the current builds and the GPU's memory.

use std::cmp::Ordering;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};

use crate::domain::build::Build;
use crate::domain::gateway::Sha256;
use crate::domain::gateway_config::{
    self, GatewayConfig, InvalidConfig, Runtime, ServerFiles, past_the_card, vectors_identity,
};
use crate::domain::inventory::{Backend, BackendSource, Inventory, UnsupportedVersion};
use crate::domain::machine::{Gpu, Probed};
use crate::domain::recipe::{LLAMA_CPP, RECIPES, Recipe};

use super::build::{
    current, known_recipe, rebuild_reference, rebuild_remedy, unlike_card, unlike_recipe, use_first,
};
use super::ports::{BuildStore, FileDigests, GpuProbe, InventoryStore, found_gpu};

/// A configuration, with what starting a gateway on it takes besides, and
/// what it was made of.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub config: GatewayConfig,
    /// The inventory's address for the gateway.
    pub listen: SocketAddr,
    /// The images the models run, which must be in local storage: the
    /// configuration never pulls one.
    pub images: Vec<String>,
    /// The inventory the configuration was made of.
    pub inventory: Inventory,
    /// The current build of each project a model runs, by project.
    pub builds: BTreeMap<String, Build>,
    /// The GPU the models were sized to.
    pub gpu: Gpu,
    /// Why a model that embeds gives its vectors no identity, one message a
    /// model.
    pub unidentified: Vec<String>,
}

/// What the models run on.
struct Resolved {
    /// The runtime of every backend a model uses, by backend.
    runtimes: BTreeMap<String, Runtime>,
    /// The current build of each project a model runs, by project.
    builds: BTreeMap<String, Build>,
}

/// The generation use case, with the ports it reads.
#[derive(Clone, Copy)]
pub struct Configurator<'a> {
    pub inventory: &'a dyn InventoryStore,
    pub builds: &'a dyn BuildStore,
    pub gpu: &'a dyn GpuProbe,
    pub digests: &'a dyn FileDigests,
    /// Where the files the models' servers read are.
    pub server_files: ServerFiles<'a>,
}

pub(super) const INIT_REMEDY: &str = "ai-ctl init --models-dir <dir>";

/// The installed inventory, or the error that says how to install one or to
/// replace one of another version.
pub(super) fn required_inventory(inventory: &dyn InventoryStore) -> Result<Inventory> {
    let location = inventory.location();
    match inventory.load() {
        Ok(Some(inventory)) => Ok(inventory),
        Ok(None) => bail!(
            "no inventory at {}; install it with `{INIT_REMEDY}`",
            location.display()
        ),
        Err(err) => Err(match version_remedy(&err, location) {
            Some(remedy) => anyhow!("{err:#}; {remedy}"),
            None => err,
        }),
    }
}

/// What to do about the inventory at `location` when `err` refuses its
/// version; none for the version 0, which no ai-ctl writes.
pub(super) fn version_remedy(err: &anyhow::Error, location: &Path) -> Option<String> {
    let &UnsupportedVersion { found, reads } = err.downcast_ref()?;
    let location = location.display();
    match (found, found.cmp(&reads)) {
        (0, _) => None,
        (_, Ordering::Greater) => Some(format!(
            "{location} is written for a newer ai-ctl: install that one, or move the file away \
             and run `{INIT_REMEDY}`"
        )),
        _ => Some(format!(
            "{location} is written for an older ai-ctl: bring it to version {reads} by the \
             commands the notes of the release that moved to it give, or move the file away and \
             run `{INIT_REMEDY}`"
        )),
    }
}

impl Configurator<'_> {
    /// The configuration of the installed inventory, each backend a model
    /// uses running from where it is installed now, the models sharing the
    /// GPU's usable memory.
    pub fn generate(&self) -> Result<GatewayConfig> {
        Ok(self.prepare()?.config)
    }

    /// The configuration, with the address and the images it needs. The GPU
    /// is read once the inventory is: a command that fails on it never loads
    /// NVML.
    pub fn prepare(&self) -> Result<Prepared> {
        let inventory = required_inventory(self.inventory)?;
        self.size(inventory, &self.gpu.gpu())
    }

    /// [`Self::prepare`], on a reading of the GPU the caller has taken.
    pub fn prepare_on(&self, gpu: &Probed<Gpu>) -> Result<Prepared> {
        self.size(required_inventory(self.inventory)?, gpu)
    }

    /// The runtime of every backend a model of `inventory` uses, each on
    /// `gpu`'s card: a project that does not run there is refused before any
    /// build is asked for.
    fn resolve(&self, inventory: &Inventory, gpu: &Gpu) -> Result<Resolved> {
        for recipe in RECIPES {
            let models = inventory.models_on(recipe.project);
            if let Some(problem) = recipe.card_problem(gpu).filter(|_| !models.is_empty()) {
                bail!(
                    "{problem}: {} cannot run; {}",
                    models.join(", "),
                    other_backend_remedy(self.inventory.location())
                );
            }
        }
        let mut runtimes = BTreeMap::new();
        let mut builds = BTreeMap::new();
        for model in inventory.models() {
            if runtimes.contains_key(&model.backend) {
                continue;
            }
            let backend = inventory
                .backend(&model.backend)
                .ok_or_else(|| anyhow!("backend `{}` is not declared", model.backend))?;
            let runtime = self
                .runtime(backend, gpu, &mut builds)
                .with_context(|| format!("backend `{}`, which `{}` uses", backend.id, model.id))?;
            runtimes.insert(backend.id.clone(), runtime);
        }
        Ok(Resolved { runtimes, builds })
    }

    /// Where `backend` runs from; a build's project resolved once into
    /// `builds`, its build made for `gpu`'s card.
    fn runtime(
        &self,
        backend: &Backend,
        gpu: &Gpu,
        builds: &mut BTreeMap<String, Build>,
    ) -> Result<Runtime> {
        match &backend.source {
            BackendSource::Build(project) => {
                let recipe = known_recipe(project)?;
                let build = match builds.entry(project.clone()) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let serves = |build: &Build| unlike_card(build, gpu).is_none();
                        let build = current(self.builds, project)?.installed(
                            self.builds,
                            project,
                            &serves,
                        )?;
                        if let Some(unlike) =
                            unlike_recipe(recipe, &build).or_else(|| unlike_card(&build, gpu))
                        {
                            return Err(self.unfit(recipe, &build, &unlike, &serves));
                        }
                        entry.insert(build)
                    }
                };
                Ok(Runtime::Native {
                    binary: self
                        .builds
                        .binary(project, &build.id, recipe.installed_path()),
                    build: build.id.clone(),
                })
            }
            BackendSource::Image(reference) => Ok(Runtime::Image(reference.clone())),
        }
    }

    /// The error of `build`, the current one of `recipe`'s project, which
    /// `fault` keeps from serving: a build installed that `serves` first,
    /// then how to build it again.
    fn unfit(
        &self,
        recipe: &Recipe,
        build: &Build,
        fault: &str,
        serves: &dyn Fn(&Build) -> bool,
    ) -> anyhow::Error {
        let project = recipe.project;
        let rebuild = rebuild_remedy(project, &build.id, rebuild_reference(build));
        anyhow!(
            "{project} {fault}; run {}",
            use_first(self.builds, recipe, Some(&build.id), serves, rebuild)
        )
    }

    /// The identity of the vectors of each model that embeds, by model, and
    /// why each other one has none: a model not downloaded yet must not keep
    /// the gateway from starting.
    fn identities(
        &self,
        inventory: &Inventory,
        builds: &BTreeMap<String, Build>,
    ) -> (BTreeMap<String, String>, Vec<String>) {
        let mut identities = BTreeMap::new();
        let mut unidentified = Vec::new();
        let Some(build) = builds.get(LLAMA_CPP.project) else {
            return (identities, unidentified);
        };
        let models = inventory.models().iter();
        for model in models.filter(|model| model.embedding.is_some()) {
            let id = &model.id;
            let dir = inventory.model_dir(model);
            let files: Result<Vec<Sha256>> = model
                .files
                .values()
                .map(|file| self.digests.sha256(&dir.join(file)))
                .collect();
            match files {
                Ok(files) => {
                    identities.insert(id.clone(), vectors_identity(build, &files));
                }
                Err(err) => unidentified.push(format!(
                    "model `{id}` gives its vectors no identity, without which a client builds no \
                     index on them: {err:#}"
                )),
            }
        }
        (identities, unidentified)
    }

    /// The configuration of `inventory`, sized to `gpu`, whose card runs each
    /// of its builds.
    fn size(&self, inventory: Inventory, gpu: &Probed<Gpu>) -> Result<Prepared> {
        let gpu = found_gpu(gpu).context("cannot size the models to the GPU's memory")?;
        if let Some(problem) = gpu.unsupported() {
            bail!(problem);
        }
        let Resolved { runtimes, builds } = self.resolve(&inventory, gpu).map_err(|err| {
            // Told before the builds they would be made for.
            let past = past_the_card(&inventory, gpu.usable_mib());
            if past.is_empty() {
                err
            } else {
                anyhow!(InvalidConfig(past)).context("cannot configure the gateway")
            }
        })?;
        let (identities, unidentified) = self.identities(&inventory, &builds);
        let config = gateway_config::generate(
            &inventory,
            &runtimes,
            gpu.usable_mib(),
            self.server_files,
            &identities,
        )
        .context("cannot configure the gateway")?;
        let images: BTreeSet<&String> = runtimes
            .values()
            .filter_map(|runtime| match runtime {
                Runtime::Image(image) => Some(image),
                Runtime::Native { .. } => None,
            })
            .collect();
        Ok(Prepared {
            listen: inventory.gateway().listen,
            images: images.into_iter().cloned().collect(),
            config,
            inventory,
            builds,
            gpu: gpu.clone(),
            unidentified,
        })
    }
}

/// What to do with the models of the inventory at `location` whose project
/// does not run on the card.
pub(super) fn other_backend_remedy(location: &Path) -> String {
    format!(
        "give them another backend in {}, or remove them",
        location.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::fakes::{
        FakeBuilds, FakeDigests, FakeGpu, FakeInventory, LoadFailure, ScriptedGpu, UnreadableFiles,
        b11538, card, embedding_model, gpu, inventory, inventory_parts, made_for, v1_0_0,
    };
    use crate::domain::build::BuildId;
    use crate::domain::inventory::BackendKind;

    fn generate(inventory: FakeInventory, builds: &FakeBuilds) -> Result<GatewayConfig> {
        on_gpu(inventory, builds, Probed::Found(gpu()))
    }

    fn on_gpu(
        inventory: FakeInventory,
        builds: &FakeBuilds,
        gpu: Probed<crate::domain::machine::Gpu>,
    ) -> Result<GatewayConfig> {
        Configurator {
            inventory: &inventory,
            builds,
            gpu: &FakeGpu(gpu),
            digests: &FakeDigests,
            server_files: crate::application::fakes::server_files(),
        }
        .generate()
    }

    fn message(result: Result<GatewayConfig>) -> String {
        format!("{:#}", result.unwrap_err())
    }

    #[test]
    fn a_model_runs_the_current_build() {
        let config = generate(
            FakeInventory(Ok(Some(inventory("/models")))),
            &FakeBuilds::current_b11538(),
        )
        .unwrap();
        assert_eq!(
            config.models[0].cmd.lines()[0][0],
            "/data/builds/llama.cpp/b11538/llama-server"
        );
    }

    #[test]
    fn the_models_share_the_memory_the_driver_does_not_reserve() {
        let config = generate(
            FakeInventory(Ok(Some(inventory("/models")))),
            &FakeBuilds::current_b11538(),
        )
        .unwrap();
        // 24463 MiB less the 388 the driver reserves, less the default
        // margin of 1024.
        let yaml = config.to_yaml();
        assert!(
            yaml.contains("      capacity:\n        pools:\n          vram: 23051\n"),
            "{yaml}"
        );
    }

    #[test]
    fn without_a_readable_gpu_there_is_no_pool_to_size() {
        let missing = message(on_gpu(
            FakeInventory(Ok(Some(inventory("/models")))),
            &FakeBuilds::current_b11538(),
            Probed::Missing,
        ));
        assert_eq!(
            missing,
            "cannot size the models to the GPU's memory: no NVIDIA GPU found; run `ai-ctl doctor`"
        );
        let failed = message(on_gpu(
            FakeInventory(Ok(Some(inventory("/models")))),
            &FakeBuilds::current_b11538(),
            Probed::Failed("NVML: driver/library version mismatch".into()),
        ));
        assert_eq!(
            failed,
            "cannot size the models to the GPU's memory: cannot read the GPU: \
             NVML: driver/library version mismatch"
        );
    }

    #[test]
    fn without_an_inventory_init_is_the_remedy() {
        let message = message(generate(
            FakeInventory(Ok(None)),
            &FakeBuilds::current_b11538(),
        ));
        assert_eq!(
            message,
            "no inventory at /home/user/.config/ai-ctl/inventory.toml; install it with `ai-ctl init --models-dir <dir>`"
        );
    }

    /// The line of the configuration that identifies the vectors of the one
    /// model that embeds beside a chat model, its files hashed by `digests`.
    fn identity_line(digests: &dyn FileDigests) -> Option<String> {
        let mut parts = inventory_parts("/models");
        let mut model = embedding_model();
        model
            .files
            .insert("mmproj".into(), "mmproj-Q8_0.gguf".into());
        parts.models.push(model);
        let config = Configurator {
            inventory: &FakeInventory(Ok(Some(Inventory::new(parts).unwrap()))),
            builds: &FakeBuilds::current_b11538(),
            gpu: &FakeGpu(Probed::Found(gpu())),
            digests,
            server_files: crate::application::fakes::server_files(),
        }
        .generate()
        .unwrap();
        assert_eq!(config.models.len(), 2);
        let yaml = config.to_yaml();
        let line = yaml.lines().find(|line| line.contains("identity"));
        line.map(|line| line.trim().to_owned())
    }

    #[test]
    fn vectors_are_identified_by_the_current_build_and_each_file_of_the_model() {
        let [projector, weights] = ["mmproj-Q8_0.gguf", "embeddinggemma-2-Q8_0.gguf"]
            .map(|file| format!("/models/embedding/embeddinggemma-2/{file}").len());
        assert_eq!(
            identity_line(&FakeDigests),
            Some(format!(
                "identity: \"llama.cpp b11538 2026-10-09T20:48:47Z cpu sha256:{projector:064x} \
                 sha256:{weights:064x}\""
            ))
        );
    }

    #[test]
    fn a_model_whose_file_cannot_be_read_leaves_its_vectors_unidentified_and_the_gateway_starts() {
        assert_eq!(identity_line(&UnreadableFiles), None);
    }

    #[test]
    fn a_chat_models_files_are_never_hashed() {
        struct Unasked;
        impl FileDigests for Unasked {
            fn sha256(&self, file: &Path) -> Result<Sha256> {
                panic!("{} is hashed", file.display())
            }
        }
        let prepared = Configurator {
            inventory: &FakeInventory(Ok(Some(inventory("/models")))),
            builds: &FakeBuilds::current_b11538(),
            gpu: &FakeGpu(Probed::Found(gpu())),
            digests: &Unasked,
            server_files: crate::application::fakes::server_files(),
        }
        .prepare();
        assert!(prepared.is_ok());
    }

    #[test]
    fn the_gpu_is_read_once_the_inventory_is() {
        let reads = |inventory: FakeInventory, builds: &FakeBuilds| {
            let gpu = ScriptedGpu::new(vec![Probed::Found(gpu())]);
            let configurator = Configurator {
                inventory: &inventory,
                builds,
                gpu: &gpu,
                digests: &FakeDigests,
                server_files: crate::application::fakes::server_files(),
            };
            let _ = configurator.prepare();
            gpu.reads.get()
        };
        let installed = || FakeInventory(Ok(Some(inventory("/models"))));
        assert_eq!(
            reads(FakeInventory(Ok(None)), &FakeBuilds::current_b11538()),
            0
        );
        assert_eq!(reads(installed(), &FakeBuilds::default()), 1);
        assert_eq!(reads(installed(), &FakeBuilds::current_b11538()), 1);
    }

    #[test]
    fn an_unreadable_inventory_is_an_error() {
        let message = message(generate(
            FakeInventory(Err("invalid TOML".into())),
            &FakeBuilds::current_b11538(),
        ));
        assert_eq!(message, "invalid TOML");
    }

    #[test]
    fn an_inventory_of_another_version_names_how_to_replace_it() {
        let message = |found| {
            let version = UnsupportedVersion { found, reads: 2 };
            message(generate(
                FakeInventory(Err(LoadFailure::Version(version))),
                &FakeBuilds::current_b11538(),
            ))
        };
        assert_eq!(
            message(1),
            "invalid inventory /home/user/.config/ai-ctl/inventory.toml: unsupported inventory \
             version 1 (this ai-ctl reads version 2); /home/user/.config/ai-ctl/inventory.toml \
             is written for an older ai-ctl: bring it to version 2 by the commands the notes of \
             the release that moved to it give, or move the file away and run `ai-ctl init \
             --models-dir <dir>`"
        );
        assert_eq!(
            message(3),
            "invalid inventory /home/user/.config/ai-ctl/inventory.toml: unsupported inventory \
             version 3 (this ai-ctl reads version 2); /home/user/.config/ai-ctl/inventory.toml \
             is written for a newer ai-ctl: install that one, or move the file away and run \
             `ai-ctl init --models-dir <dir>`"
        );
        // No ai-ctl writes version 0: no release's notes bring it on.
        assert_eq!(
            message(0),
            "invalid inventory /home/user/.config/ai-ctl/inventory.toml: unsupported inventory \
             version 0 (this ai-ctl reads version 2)"
        );
    }

    #[test]
    fn without_a_current_build_the_remedy_is_to_build() {
        let builds = FakeBuilds::default();
        let message = message(generate(
            FakeInventory(Ok(Some(inventory("/models")))),
            &builds,
        ));
        assert_eq!(
            message,
            "backend `llama-native`, which `qwen3.8-27b` uses: llama.cpp has no current build; run `ai-ctl build llama.cpp`"
        );
    }

    #[test]
    fn a_current_link_to_a_missing_build_is_an_error() {
        let builds = FakeBuilds {
            current: Some(BuildId::parse("b9").unwrap()),
            ..FakeBuilds::default()
        };
        let message = message(generate(
            FakeInventory(Ok(Some(inventory("/models")))),
            &builds,
        ));
        assert!(
            message.ends_with(
                "the current build of llama.cpp, b9, is not installed; run `ai-ctl build llama.cpp`"
            ),
            "{message}"
        );
    }

    #[test]
    fn a_model_on_an_image_needs_no_build() {
        let mut parts = inventory_parts("/models");
        parts.backends.push(Backend {
            id: "llama-cuda13".into(),
            kind: BackendKind::LlamaServer,
            source: BackendSource::Image("ghcr.io/ggml-org/llama.cpp:server-cuda13".into()),
        });
        parts.models[0].backend = "llama-cuda13".into();
        let installed = Inventory::new(parts).unwrap();
        let builds = FakeBuilds::default();
        let config = generate(FakeInventory(Ok(Some(installed))), &builds).unwrap();
        let words: Vec<&str> = config.models[0]
            .cmd
            .lines()
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        assert_eq!(words[..2], ["podman", "run"]);
        assert!(words.contains(&"ghcr.io/ggml-org/llama.cpp:server-cuda13"));
    }

    #[test]
    fn the_images_to_pull_are_those_the_models_run() {
        let mut parts = inventory_parts("/models");
        for (id, image) in [
            ("llama-cuda12", "ghcr.io/ggml-org/llama.cpp:server-cuda"),
            ("llama-cuda13", "ghcr.io/ggml-org/llama.cpp:server-cuda13"),
            (
                "llama-cuda13-bis",
                "ghcr.io/ggml-org/llama.cpp:server-cuda13",
            ),
        ] {
            parts.backends.push(Backend {
                id: id.into(),
                kind: BackendKind::LlamaServer,
                source: BackendSource::Image(image.into()),
            });
        }
        let mut second = crate::application::fakes::model();
        second.id = "second".into();
        second.backend = "llama-cuda13-bis".into();
        parts.models[0].backend = "llama-cuda13".into();
        parts.models.push(second);
        parts.gateway.listen = "127.0.0.1:9090".parse().unwrap();
        let prepared = Configurator {
            inventory: &FakeInventory(Ok(Some(Inventory::new(parts).unwrap()))),
            builds: &FakeBuilds::current_b11538(),
            gpu: &FakeGpu(Probed::Found(gpu())),
            digests: &FakeDigests,
            server_files: crate::application::fakes::server_files(),
        }
        .prepare()
        .unwrap();
        assert_eq!(
            prepared.images,
            ["ghcr.io/ggml-org/llama.cpp:server-cuda13"]
        );
        assert_eq!(prepared.listen, "127.0.0.1:9090".parse().unwrap());
    }

    #[test]
    fn a_preparation_keeps_the_inventory_builds_and_gpu_it_was_made_of() {
        let prepared = Configurator {
            inventory: &FakeInventory(Ok(Some(inventory("/models")))),
            builds: &FakeBuilds::current_b11538(),
            gpu: &FakeGpu(Probed::Found(gpu())),
            digests: &FakeDigests,
            server_files: crate::application::fakes::server_files(),
        }
        .prepare()
        .unwrap();
        assert_eq!(prepared.inventory, inventory("/models"));
        assert_eq!(
            prepared.builds,
            BTreeMap::from([("llama.cpp".to_owned(), b11538())])
        );
        assert_eq!(prepared.gpu, gpu());
    }

    #[test]
    fn a_current_build_without_one_of_its_recipes_patches_is_refused() {
        let mut parts = inventory_parts("/models");
        parts.backends = vec![Backend {
            id: "whisper".into(),
            kind: BackendKind::WhisperServer,
            source: BackendSource::Build("whisper.cpp".into()),
        }];
        parts.models[0].backend = "whisper".into();
        parts.models[0].ctx_size = None;
        let installed = Inventory::new(parts).unwrap();
        let v1_9_5 = BuildId::parse("v1.9.5").unwrap();
        let built = |patches: &[&str]| FakeBuilds {
            builds: vec![Build {
                project: "whisper.cpp".into(),
                cmake_flags: crate::application::fakes::recipe_flags(
                    &crate::domain::recipe::WHISPER_CPP,
                ),
                id: v1_9_5.clone(),
                patches: patches.iter().map(|&name| name.to_owned()).collect(),
                ..b11538()
            }],
            other_currents: BTreeMap::from([("whisper.cpp".to_owned(), v1_9_5.clone())]),
            ..FakeBuilds::default()
        };
        let message = message(generate(
            FakeInventory(Ok(Some(installed.clone()))),
            &built(&["api-key.patch"]),
        ));
        assert_eq!(
            message,
            "backend `whisper`, which `qwen3.8-27b` uses: whisper.cpp v1.9.5 was built without \
             reuse-address.patch, which its recipe applies; run \
             `ai-ctl build whisper.cpp --ref v1.9.5 --force`, or `ai-ctl build \
             whisper.cpp` at the newest release if the project withdrew v1.9.5 or its \
             recipe's patches no longer apply to it"
        );
        assert!(
            generate(
                FakeInventory(Ok(Some(installed))),
                &built(&["api-key.patch", "reuse-address.patch"]),
            )
            .is_ok()
        );
    }

    #[test]
    fn a_build_of_a_release_the_recipes_patches_left_is_sent_to_the_newest_release() {
        // The build ai-ctl 0.3.1 left current: its release, master-1098, no
        // longer takes the recipe's patches, rebased since onto master-1213,
        // so that building it again stops on the first one refused.
        let mut parts = inventory_parts("/models");
        parts.backends = vec![Backend {
            id: "sd".into(),
            kind: BackendKind::SdServer,
            source: BackendSource::Build("stable-diffusion.cpp".into()),
        }];
        parts.models[0].backend = "sd".into();
        parts.models[0].ctx_size = None;
        let installed = Inventory::new(parts).unwrap();
        let master_1098 = BuildId::parse("master-1098-b521db4").unwrap();
        let builds = FakeBuilds {
            builds: vec![Build {
                project: "stable-diffusion.cpp".into(),
                cmake_flags: crate::application::fakes::recipe_flags(
                    &crate::domain::recipe::STABLE_DIFFUSION_CPP,
                ),
                id: master_1098.clone(),
                patches: [
                    "api-key.patch",
                    "listen-failure.patch",
                    "reuse-address.patch",
                ]
                .map(str::to_owned)
                .to_vec(),
                ..b11538()
            }],
            other_currents: BTreeMap::from([("stable-diffusion.cpp".to_owned(), master_1098)]),
            ..FakeBuilds::default()
        };
        assert_eq!(
            message(generate(FakeInventory(Ok(Some(installed))), &builds)),
            "backend `sd`, which `qwen3.8-27b` uses: stable-diffusion.cpp master-1098-b521db4 \
             was built without wait-for-job.patch, z-image-parts.patch, which its recipe \
             applies; run `ai-ctl build stable-diffusion.cpp --ref \
             master-1098-b521db4 --force`, or `ai-ctl build stable-diffusion.cpp` at the newest \
             release if the project withdrew master-1098-b521db4 or its recipe's patches no \
             longer apply to it"
        );
    }

    #[test]
    fn a_build_the_recipes_patches_left_is_sent_first_to_a_build_installed_on_them() {
        // 0.4.0 installed on a machine where 0.3.1's master-1098 is current
        // and the release its recipe's patches were rebased onto is built;
        // and a build of the current release itself under another tag, on
        // its recipe, which serves as well.
        let mut parts = inventory_parts("/models");
        parts.backends = vec![Backend {
            id: "sd".into(),
            kind: BackendKind::SdServer,
            source: BackendSource::Build("stable-diffusion.cpp".into()),
        }];
        parts.models[0].backend = "sd".into();
        parts.models[0].ctx_size = None;
        let installed = Inventory::new(parts).unwrap();
        let recipe = &crate::domain::recipe::STABLE_DIFFUSION_CPP;
        let build = |id: &str, patches: Vec<String>| Build {
            project: "stable-diffusion.cpp".into(),
            cmake_flags: crate::application::fakes::recipe_flags(recipe),
            id: BuildId::parse(id).unwrap(),
            patches,
            ..b11538()
        };
        let master_1098 = build(
            "master-1098-b521db4",
            [
                "api-key.patch",
                "listen-failure.patch",
                "reuse-address.patch",
            ]
            .map(str::to_owned)
            .to_vec(),
        );
        for other in ["master-1203-da1c031", "master-1098-0000000"] {
            let on_recipe = build(
                other,
                recipe
                    .patches
                    .iter()
                    .map(|patch| patch.name.to_owned())
                    .collect(),
            );
            let builds = FakeBuilds {
                other_currents: BTreeMap::from([(
                    "stable-diffusion.cpp".to_owned(),
                    master_1098.id.clone(),
                )]),
                builds: vec![master_1098.clone(), on_recipe],
                ..FakeBuilds::default()
            };
            assert_eq!(
                message(generate(
                    FakeInventory(Ok(Some(installed.clone()))),
                    &builds
                )),
                format!(
                    "backend `sd`, which `qwen3.8-27b` uses: stable-diffusion.cpp \
                     master-1098-b521db4 was built without wait-for-job.patch, \
                     z-image-parts.patch, which its recipe applies; run `ai-ctl build use \
                     stable-diffusion.cpp {other}`, installed and built on its recipe, or \
                     `ai-ctl build stable-diffusion.cpp --ref master-1098-b521db4 --force`, or `ai-ctl build stable-diffusion.cpp` at the newest release if \
                     the project withdrew master-1098-b521db4 or its recipe's patches no longer \
                     apply to it"
                )
            );
        }
    }

    #[test]
    fn a_current_build_that_cannot_be_read_is_sent_first_to_a_build_installed_on_its_recipe() {
        let installed = Inventory::new(inventory_parts("/models")).unwrap();
        let builds = FakeBuilds {
            current: Some(BuildId::parse("v1.0.0").unwrap()),
            builds: vec![Build {
                id: BuildId::parse("v1.1.0").unwrap(),
                ..b11538()
            }],
            unreadable: vec![crate::application::ports::Unreadable {
                dir: "/data/builds/llama.cpp/v1.0.0".into(),
                reason: "no build.json".into(),
            }],
            ..FakeBuilds::default()
        };
        assert_eq!(
            message(generate(FakeInventory(Ok(Some(installed))), &builds)),
            "backend `llama-native`, which `qwen3.8-27b` uses: the current build of llama.cpp, \
             v1.0.0, \
             cannot be read: no build.json; run `ai-ctl build use llama.cpp v1.1.0`, installed \
             and built on its recipe, or `ai-ctl build llama.cpp --ref v1.0.0 --force`, or \
             `ai-ctl build llama.cpp` at the newest release if the project withdrew v1.0.0 or \
             its recipe's patches no longer apply to it"
        );
    }

    #[test]
    fn a_current_build_without_one_of_its_recipes_cmake_options_is_refused() {
        // v1.0.0 built without LLAMA_USE_PREBUILT_UI=OFF, as before its recipe set it.
        let mut flags = crate::application::fakes::recipe_flags(&crate::domain::recipe::LLAMA_CPP);
        flags.remove("LLAMA_USE_PREBUILT_UI");
        let builds = FakeBuilds {
            builds: vec![Build {
                cmake_flags: flags,
                ..v1_0_0()
            }],
            ..FakeBuilds::current_v1_0_0()
        };
        assert_eq!(
            message(generate(
                FakeInventory(Ok(Some(inventory("/models")))),
                &builds
            )),
            "backend `llama-native`, which `qwen3.8-27b` uses: llama.cpp v1.0.0 was built \
             without LLAMA_USE_PREBUILT_UI=OFF, which its recipe sets; run \
             `ai-ctl build llama.cpp --ref v1.0.0 --force`, or `ai-ctl build llama.cpp` at the \
             newest release if the project withdrew v1.0.0 or its \
             recipe's patches no longer apply to it"
        );
    }

    #[test]
    fn a_current_build_made_from_a_commit_is_built_again_from_its_full_hash() {
        // A fresh partial clone resolves a commit no branch holds by its full
        // hash alone, not by the short one its id keeps.
        let mut flags = crate::application::fakes::recipe_flags(&crate::domain::recipe::LLAMA_CPP);
        flags.remove("LLAMA_USE_PREBUILT_UI");
        let made = Build {
            id: BuildId::parse("d628a98f09").unwrap(),
            commit: crate::domain::build::CommitId::parse(
                "d628a98f0912345678901234567890abcdef0123",
            )
            .unwrap(),
            cmake_flags: flags,
            ..v1_0_0()
        };
        let builds = FakeBuilds {
            current: Some(made.id.clone()),
            builds: vec![made],
            ..FakeBuilds::default()
        };
        assert_eq!(
            message(generate(
                FakeInventory(Ok(Some(inventory("/models")))),
                &builds
            )),
            "backend `llama-native`, which `qwen3.8-27b` uses: llama.cpp d628a98f09 was built \
             without LLAMA_USE_PREBUILT_UI=OFF, which its recipe sets; run \
             `ai-ctl build llama.cpp --ref d628a98f0912345678901234567890abcdef0123 --force`, \
             or `ai-ctl build llama.cpp` at the newest release if the project withdrew \
             d628a98f09 or its recipe's patches no longer apply to it"
        );
    }

    #[test]
    fn a_current_build_made_for_another_card_is_refused() {
        let v1_1_0 = Build {
            id: BuildId::parse("v1.1.0").unwrap(),
            ..v1_0_0()
        };
        let v1_2_0 = Build {
            id: BuildId::parse("v1.2.0").unwrap(),
            ..v1_0_0()
        };
        // The newest installed was made for another card too.
        let builds = |others: Vec<Build>| FakeBuilds {
            builds: [vec![made_for("75-real", v1_0_0())], others].concat(),
            ..FakeBuilds::current_v1_0_0()
        };
        let store = || FakeInventory(Ok(Some(inventory("/models"))));
        let rebuild = "`ai-ctl build llama.cpp --ref v1.0.0 --force`, or `ai-ctl build llama.cpp` at the \
                       newest release if the project withdrew v1.0.0 or its recipe's patches no \
                       longer apply to it";
        let fault = "backend `llama-native`, which `qwen3.8-27b` uses: llama.cpp v1.0.0 was built \
                     for the architecture 75-real, and this machine's card is 120a-real";
        assert_eq!(
            message(generate(store(), &builds(vec![]))),
            format!("{fault}; run {rebuild}")
        );
        let others = vec![made_for("120a-real", v1_1_0), made_for("75-real", v1_2_0)];
        assert_eq!(
            message(generate(store(), &builds(others))),
            format!(
                "{fault}; run `ai-ctl build use llama.cpp v1.1.0`, installed and built on its \
                 recipe, or {rebuild}"
            )
        );
    }

    #[test]
    fn a_card_too_old_is_refused_whatever_its_models_run_on() {
        let mut on_an_image = inventory_parts("/models");
        on_an_image.backends[0].source = BackendSource::Image("server-cuda".into());
        for parts in [inventory_parts("/models"), on_an_image] {
            let store = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
            let refused = on_gpu(store, &FakeBuilds::default(), card((6, 1)));
            assert_eq!(
                refused.map_err(|err| format!("{err:#}")),
                Err(
                    "NVIDIA GeForce RTX 5090 Laptop GPU, compute 6.1: ai-ctl supports no card older \
                     than the RTX 20 series, compute 7.5, for which CUDA 13 no longer compiles"
                        .to_owned()
                )
            );
        }
    }

    #[test]
    fn a_build_made_for_a_card_other_than_an_rtx_50_serves_it() {
        let builds = FakeBuilds {
            builds: vec![made_for("75-real", v1_0_0())],
            ..FakeBuilds::current_v1_0_0()
        };
        let store = FakeInventory(Ok(Some(inventory("/models"))));
        assert!(on_gpu(store, &builds, card((7, 5))).is_ok());
    }

    #[test]
    fn a_model_on_an_engine_the_card_cannot_run_is_refused() {
        let mut builds = FakeBuilds::current_b11538();
        let mut parts = inventory_parts("/models");
        crate::application::fakes::on_basalt(&mut builds, &mut parts);
        let store = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        let rtx_2060 = Gpu {
            name: "NVIDIA GeForce RTX 2060".into(),
            compute_capability: (7, 5),
            ..gpu()
        };
        assert_eq!(
            message(on_gpu(store, &builds, Probed::Found(rtx_2060))),
            "basalt runs on the RTX 50 series alone, compute 12.0, and this machine's card is NVIDIA \
             GeForce RTX 2060, compute 7.5: qwen3.8-27b cannot run; give them another backend in \
             /home/user/.config/ai-ctl/inventory.toml, or remove them"
        );
    }

    #[test]
    fn an_engine_the_card_cannot_run_is_refused_before_its_missing_build() {
        let mut parts = inventory_parts("/models");
        crate::application::fakes::on_basalt(&mut FakeBuilds::default(), &mut parts);
        let store = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        let refused = message(on_gpu(store, &FakeBuilds::default(), card((7, 5))));
        assert!(
            refused.starts_with("basalt runs on the RTX 50 series alone"),
            "{refused}"
        );
        assert!(refused.contains("qwen3.8-27b cannot run"), "{refused}");
    }

    #[test]
    fn no_build_made_for_another_card_is_proposed_for_a_current_one_at_fault() {
        let v1_1_0 = Build {
            id: BuildId::parse("v1.1.0").unwrap(),
            ..v1_0_0()
        };
        let mut off_recipe = v1_0_0();
        off_recipe.cmake_flags.remove("LLAMA_USE_PREBUILT_UI");
        let refusals = |architecture: &str| {
            let newer = made_for(architecture, v1_1_0.clone());
            let none = FakeBuilds {
                builds: vec![newer.clone()],
                ..FakeBuilds::default()
            };
            let missing = FakeBuilds {
                builds: vec![newer.clone()],
                ..FakeBuilds::current_v1_0_0()
            };
            let off_recipe = FakeBuilds {
                builds: vec![off_recipe.clone(), newer],
                ..FakeBuilds::current_v1_0_0()
            };
            [none, missing, off_recipe].map(|builds| {
                message(generate(
                    FakeInventory(Ok(Some(inventory("/models")))),
                    &builds,
                ))
            })
        };
        let using = "`ai-ctl build use llama.cpp v1.1.0`";
        for refused in refusals("120a-real") {
            assert!(refused.contains(using), "{refused}");
        }
        for refused in refusals("75-real") {
            assert!(!refused.contains(using), "{refused}");
        }
    }

    #[test]
    fn each_model_on_an_engine_the_card_cannot_run_is_named() {
        let mut builds = FakeBuilds::current_b11538();
        let mut parts = inventory_parts("/models");
        crate::application::fakes::on_basalt(&mut builds, &mut parts);
        let mut between = crate::application::fakes::model();
        between.id = "between".into();
        let mut second = parts.models[0].clone();
        second.id = "second".into();
        parts.models.extend([between, second]);
        let store = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        let refused = message(on_gpu(store, &builds, card((7, 5))));
        assert!(
            refused.contains(": qwen3.8-27b, second cannot run;"),
            "{refused}"
        );
    }

    #[test]
    fn a_model_on_basalt_runs_the_binary_its_build_keeps_in_bin() {
        let mut builds = FakeBuilds::current_b11538();
        let mut parts = inventory_parts("/models");
        crate::application::fakes::on_basalt(&mut builds, &mut parts);
        let installed = Inventory::new(parts).unwrap();
        let config = generate(FakeInventory(Ok(Some(installed))), &builds).unwrap();
        assert_eq!(
            config.models[0].cmd.lines()[0][0],
            "/data/builds/basalt/v0.8.0/bin/basalt"
        );
    }

    #[test]
    fn only_the_backends_a_model_uses_are_resolved() {
        let mut parts = inventory_parts("/models");
        parts.backends.push(Backend {
            id: "llama-cuda13".into(),
            kind: BackendKind::LlamaServer,
            source: BackendSource::Image("ghcr.io/ggml-org/llama.cpp:server-cuda13".into()),
        });
        let installed = Inventory::new(parts.clone()).unwrap();
        assert!(
            generate(
                FakeInventory(Ok(Some(installed))),
                &FakeBuilds::current_b11538()
            )
            .is_ok()
        );

        parts.backends.push(Backend {
            id: "whisper".into(),
            kind: BackendKind::LlamaServer,
            source: BackendSource::Build("nope.cpp".into()),
        });
        parts.models[0].backend = "whisper".into();
        let installed = Inventory::new(parts).unwrap();
        let message = message(generate(
            FakeInventory(Ok(Some(installed))),
            &FakeBuilds::current_b11538(),
        ));
        assert_eq!(
            message,
            "backend `whisper`, which `qwen3.8-27b` uses: no recipe for `nope.cpp`; ai-ctl builds llama.cpp, whisper.cpp, stable-diffusion.cpp, audio.cpp, basalt"
        );
    }
}

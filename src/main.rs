//! Entry point and composition root.
//!
//! `main` is the only place that knows every layer: it builds the
//! infrastructure adapters into `Services`, which the presentation layer
//! asks for only when a command needs an adapter, and passes it the parsed
//! command line. Each command's handler assembles its use case from
//! `Services` and picks the exit code; `main` prints the error a command
//! returns.

use std::process::ExitCode;

use ai_ctl::infrastructure::api_key::KeyFile;
use ai_ctl::infrastructure::build_store::{self, FsBuildStore};
use ai_ctl::infrastructure::chat_api::OpenAiChat;
use ai_ctl::infrastructure::cmake::Cmake;
use ai_ctl::infrastructure::command::SystemPrograms;
use ai_ctl::infrastructure::download::Curl;
use ai_ctl::infrastructure::gateway_api::LlamaSwapApi;
use ai_ctl::infrastructure::gateway_process::{LocalGateway, Procfs, TcpPorts};
use ai_ctl::infrastructure::gateway_store::FsGatewayStore;
use ai_ctl::infrastructure::git::GitSources;
use ai_ctl::infrastructure::host::SystemHost;
use ai_ctl::infrastructure::inventory_file::InventoryFile;
use ai_ctl::infrastructure::launcher::SystemdScope;
use ai_ctl::infrastructure::memory::SystemMemory;
use ai_ctl::infrastructure::nvml::{NvmlMonitor, NvmlProbe};
use ai_ctl::infrastructure::paths::Paths;
use ai_ctl::infrastructure::podman::Podman;
use ai_ctl::infrastructure::run_store::FsRunStore;
use ai_ctl::infrastructure::server_api::UpstreamApi;
use ai_ctl::infrastructure::sha256sum::{KeptDigests, Sha256sum};
use ai_ctl::infrastructure::starts::StartsFile;
use ai_ctl::infrastructure::uv::Uv;
use ai_ctl::presentation::{self, Services, cli::Cli};
use anyhow::{Context, Result};
use clap::Parser;

fn main() -> ExitCode {
    let cli = Cli::parse();

    match presentation::run(cli, || services(&Paths::from_env()?)) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::FAILURE
        }
    }
}

fn services(paths: &Paths) -> Result<Services> {
    Ok(Services {
        gpu: Box::new(NvmlProbe),
        toolchain: Box::new(SystemHost::new()),
        cdi: Box::new(SystemHost::new()),
        power: Box::new(SystemHost::new()),
        inventory: Box::new(InventoryFile::new(paths.inventory_file())),
        sources: Box::new(GitSources::new(paths.sources_dir())),
        compiler: Box::new(Cmake::new(paths.work_dir(), paths.logs_dir())),
        builds: Box::new(FsBuildStore::new(paths.builds_dir())),
        python: Box::new(Uv::new()),
        programs: Box::new(SystemPrograms),
        downloads: Box::new(Curl::new()),
        digests: Box::new(Sha256sum),
        model_digests: Box::new(KeptDigests::new(paths.digests_file())),
        releases: Box::new(FsGatewayStore::new(paths.gateway_dir())),
        gateway: Box::new(LocalGateway::new(
            paths.gateway_state_dir(),
            paths.logs_dir(),
            KeyFile::new(paths.api_key_file()),
            std::env::current_exe().context("cannot tell where ai-ctl's program is")?,
        )),
        memory: Box::new(SystemMemory::new()),
        protection: Box::new(SystemHost::new()),
        starts: Box::new(StartsFile::new(paths.gateway_state_dir())),
        launcher: Box::new(SystemdScope),
        processes: Box::new(Procfs),
        ports: Box::new(TcpPorts),
        api: Box::new(LlamaSwapApi::new(KeyFile::new(paths.api_key_file()))),
        containers: Box::new(Podman::new("podman".into())),
        server: Box::new(UpstreamApi::new(KeyFile::new(paths.api_key_file()))),
        chat: Box::new(OpenAiChat::new(KeyFile::new(paths.api_key_file()))),
        monitor: Box::new(NvmlMonitor),
        runs: Box::new(FsRunStore::new(paths.bench_dir())),
        clock: build_store::now,
        pause: std::thread::sleep,
        now: std::time::Instant::now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_models_commands_start_with_this_very_program() {
        let services = services(&Paths::from_env().unwrap()).unwrap();
        assert_eq!(
            services.gateway.server_files().guard,
            std::env::current_exe().unwrap()
        );
    }

    #[test]
    fn the_configuration_names_the_files_of_the_gateway_it_starts() {
        let services = services(&Paths::from_env().unwrap()).unwrap();
        assert_eq!(
            services.configurator().server_files,
            services.gateway.server_files()
        );
    }

    #[test]
    fn the_models_digests_are_kept_in_the_state_directory() {
        let home = tempfile::tempdir().unwrap();
        let paths = Paths::resolve(|name| (name == "HOME").then(|| home.path().into())).unwrap();
        let file = home.path().join("model.gguf");
        std::fs::write(&file, "abc").unwrap();
        let services = services(&paths).unwrap();
        services.configurator().digests.sha256(&file).unwrap();
        assert!(paths.digests_file().exists());
    }
}

//! `guard`, which the gateway's configuration runs: the model's server takes
//! this process's place, or the reason it does not start goes to stderr,
//! which llama-swap writes to its log.

use std::process::ExitCode;

use anyhow::Result;

use crate::application::guard::Place;
use crate::domain::memory::{Budget, Refused};

use super::Services;
use super::cli::GuardCommand;

/// The exit status of a start the machine's RAM does not hold:
/// `EX_CONFIG` of sysexits(3), as a server gives for settings it cannot
/// start on.
const REFUSED: u8 = 78;

/// Returns only when the server does not start.
pub fn run(command: &GuardCommand, services: &Services) -> Result<ExitCode> {
    let budget = command
        .ram_mib
        .zip(command.reserve_mib)
        .map(|(ram_mib, reserve_mib)| Budget {
            ram_mib,
            reserve_mib,
        });
    let place = if command.container {
        Place::Container
    } else {
        Place::Scope(std::process::id())
    };
    let launcher = services.launcher.as_ref();
    let err = services.guard().start(
        launcher,
        &command.model,
        budget,
        place,
        command.llama_cpp,
        &command.command,
    );
    match err.downcast_ref::<Refused>() {
        Some(refused) => {
            eprintln!("error: {refused}");
            Ok(ExitCode::from(REFUSED))
        }
        None => Err(err),
    }
}

//! The guard's last step: this process gives its place to a model's server,
//! in a transient systemd scope of its own.
//!
//! `systemd-run --scope` makes the scope around its own process, then
//! replaces itself with the command: no process is added between llama-swap
//! and the server, whose PID, signals and exit status stay its own.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Error, anyhow};

use crate::application::ports::Launcher;
use crate::domain::memory::{FIRST_VICTIM, Scope};

use super::gateway_process::llama_cpp_config_files;

/// Where a process says how soon it is stopped when the RAM runs out.
const OOM_SCORE: &str = "/proc/self/oom_score_adj";

/// Launches through the user's systemd.
pub struct SystemdScope;

impl Launcher for SystemdScope {
    fn llama_cpp_config_files(&self) -> Vec<PathBuf> {
        // The server takes this process's directory with its place: a
        // relative path is left for the system to count from there.
        llama_cpp_config_files(Path::new(""))
    }

    fn launch(&self, scope: Option<&Scope>, command: &[OsString]) -> Error {
        if scope.is_some()
            && let Err(err) = fs::write(OOM_SCORE, FIRST_VICTIM)
        {
            return Error::new(err).context(format!("cannot write {OOM_SCORE}"));
        }
        let words = words(scope, command);
        let Some((program, arguments)) = words.split_first() else {
            return anyhow!("no command to run");
        };
        let err = Command::new(program).args(arguments).exec();
        let program = program.to_string_lossy();
        match err.kind() {
            io::ErrorKind::NotFound => anyhow!("{program} not found"),
            _ => Error::new(err).context(format!("cannot run {program}")),
        }
    }
}

/// The command that runs `command` in `scope`, or `command` without one.
/// The group takes no swap where its RAM is bounded: a server pushed into
/// the swap would stall the machine before it met its bound.
fn words(scope: Option<&Scope>, command: &[OsString]) -> Vec<OsString> {
    let mut words: Vec<OsString> = Vec::new();
    if let Some(scope) = scope {
        words.extend(
            [
                "systemd-run",
                "--user",
                "--scope",
                "--quiet",
                "--collect",
                // Left on, it replaces a `$NAME` in the server's arguments.
                "--expand-environment=no",
            ]
            .map(OsString::from),
        );
        words.push(format!("--unit={}", scope.name).into());
        if let Some(limit_mib) = scope.limit_mib {
            words.push(format!("--property=MemoryMax={limit_mib}M").into());
            words.push("--property=MemorySwapMax=0".into());
        }
        words.push("--".into());
    }
    words.extend_from_slice(command);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(scope: Option<&Scope>) -> String {
        let command = ["/b/basalt".into(), "serve".into(), "a b".into()];
        let words: Vec<String> = words(scope, &command)
            .into_iter()
            .map(|word| word.into_string().unwrap())
            .collect();
        words.join("|")
    }

    #[test]
    fn a_server_runs_in_its_scope_bounded_when_it_has_a_limit() {
        let mut scope = Scope {
            name: "ai-ctl-qwen-42.scope".into(),
            limit_mib: Some(36808),
        };
        assert_eq!(
            text(Some(&scope)),
            "systemd-run|--user|--scope|--quiet|--collect|--expand-environment=no|\
             --unit=ai-ctl-qwen-42.scope|--property=MemoryMax=36808M|--property=MemorySwapMax=0|\
             --|/b/basalt|serve|a b"
        );
        scope.limit_mib = None;
        assert_eq!(
            text(Some(&scope)),
            "systemd-run|--user|--scope|--quiet|--collect|--expand-environment=no|\
             --unit=ai-ctl-qwen-42.scope|--|/b/basalt|serve|a b"
        );
    }

    #[test]
    fn a_containers_client_runs_as_it_is() {
        assert_eq!(text(None), "/b/basalt|serve|a b");
    }

    #[test]
    fn a_program_that_cannot_be_run_is_named_with_why() {
        // A directory is there, and cannot be run.
        let root = tempfile::tempdir().unwrap();
        let error = SystemdScope.launch(None, &[root.path().into()]);
        assert_eq!(
            format!("{error:#}"),
            format!(
                "cannot run {}: Permission denied (os error 13)",
                root.path().display()
            )
        );
    }

    #[test]
    fn a_program_that_is_not_there_is_named() {
        let error = SystemdScope.launch(None, &["/nonexistent/podman".into()]);
        assert_eq!(format!("{error:#}"), "/nonexistent/podman not found");
        assert_eq!(
            format!("{:#}", SystemdScope.launch(None, &[])),
            "no command to run"
        );
    }
}

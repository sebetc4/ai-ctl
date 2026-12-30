use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{self, Output};
use std::sync::{PoisonError, RwLock};

use ai_ctl::domain::bench::Scenario;
use ai_ctl::domain::gateway::PINNED;
use ai_ctl::presentation::{
    cli::{BenchAction, BuildAction, Cli, Command, GatewayAction, ScenarioArg},
    completions,
};
use clap::{CommandFactory, Parser, ValueEnum};
use clap_complete::Shell;
use serde_json::Value;

#[test]
fn cli_definition_is_valid() {
    Cli::command().debug_assert();
}

#[test]
fn a_command_is_required() {
    assert!(Cli::try_parse_from(["ai-ctl"]).is_err());
}

#[test]
fn completions_takes_a_shell() {
    let cli = Cli::try_parse_from(["ai-ctl", "completions", "bash"]).unwrap();
    assert!(matches!(
        cli.command,
        Command::Completions { shell: Shell::Bash }
    ));
}

#[test]
fn completions_rejects_an_unknown_shell() {
    assert!(Cli::try_parse_from(["ai-ctl", "completions", "tcsh"]).is_err());
}

#[test]
fn bash_completions_name_the_binary() {
    let mut out = Vec::new();
    completions::write(Shell::Bash, &mut out);
    let script = String::from_utf8(out).unwrap();
    assert!(script.contains("ai-ctl"));
}

#[test]
fn doctor_takes_an_optional_json_flag() {
    let cli = Cli::try_parse_from(["ai-ctl", "doctor"]).unwrap();
    assert!(matches!(cli.command, Command::Doctor { json: false }));
    let cli = Cli::try_parse_from(["ai-ctl", "doctor", "--json"]).unwrap();
    assert!(matches!(cli.command, Command::Doctor { json: true }));
}

#[test]
fn init_requires_a_models_directory() {
    assert!(Cli::try_parse_from(["ai-ctl", "init"]).is_err());
    let cli = Cli::try_parse_from(["ai-ctl", "init", "--models-dir", "/data/models"]).unwrap();
    assert!(matches!(
        cli.command,
        Command::Init { models_dir } if models_dir == Path::new("/data/models")
    ));
}

fn build_command(args: &[&str]) -> ai_ctl::presentation::cli::BuildCommand {
    let argv = ["ai-ctl", "build"].iter().chain(args).copied();
    match Cli::try_parse_from(argv).unwrap().command {
        Command::Build(command) => command,
        other => panic!("{other:?}"),
    }
}

#[test]
fn build_takes_a_project_and_builds_the_latest_release_by_default() {
    let command = build_command(&["llama.cpp"]);
    assert_eq!(command.project.as_deref(), Some("llama.cpp"));
    assert_eq!(command.reference, "latest");
    assert!(!command.force);
    assert_eq!(command.jobs, None);
    assert!(command.action.is_none());

    let command = build_command(&["llama.cpp", "--ref", "79e2e74", "--force", "--jobs", "8"]);
    assert_eq!(command.reference, "79e2e74");
    assert!(command.force);
    assert_eq!(command.jobs.map(|jobs| jobs.get()), Some(8));
}

#[test]
fn build_needs_a_project_and_a_positive_job_count() {
    assert!(Cli::try_parse_from(["ai-ctl", "build"]).is_err());
    assert!(Cli::try_parse_from(["ai-ctl", "build", "--ref", "b1"]).is_err());
    assert!(Cli::try_parse_from(["ai-ctl", "build", "llama.cpp", "--jobs", "0"]).is_err());
}

#[test]
fn build_subcommands_manage_the_builds() {
    assert!(matches!(
        build_command(&["list"]).action,
        Some(BuildAction::List { project: None })
    ));
    assert!(matches!(
        build_command(&["list", "llama.cpp"]).action,
        Some(BuildAction::List { project: Some(p) }) if p == "llama.cpp"
    ));
    assert!(matches!(
        build_command(&["use", "llama.cpp", "b11538"]).action,
        Some(BuildAction::Use { project, id }) if project == "llama.cpp" && id == "b11538"
    ));
    assert!(matches!(
        build_command(&["prune", "--keep", "2"]).action,
        Some(BuildAction::Prune {
            keep: 2,
            project: None
        })
    ));
    assert!(matches!(
        build_command(&["outdated"]).action,
        Some(BuildAction::Outdated { project: None })
    ));
    assert!(matches!(
        build_command(&["outdated", "audio.cpp"]).action,
        Some(BuildAction::Outdated { project: Some(p) }) if p == "audio.cpp"
    ));
    assert!(matches!(
        build_command(&["update"]).action,
        Some(BuildAction::Update {
            jobs: None,
            project: None
        })
    ));
    assert!(matches!(
        build_command(&["update", "--jobs", "4", "audio.cpp"]).action,
        Some(BuildAction::Update { jobs: Some(n), project: Some(p) })
            if n.get() == 4 && p == "audio.cpp"
    ));
    assert!(Cli::try_parse_from(["ai-ctl", "build", "update", "--jobs", "0"]).is_err());
    assert!(Cli::try_parse_from(["ai-ctl", "build", "prune"]).is_err());
    assert!(Cli::try_parse_from(["ai-ctl", "build", "use", "llama.cpp"]).is_err());
    assert!(Cli::try_parse_from(["ai-ctl", "build", "list", "--force"]).is_err());
}

/// Held for writing while a test writes an executable, for reading while one
/// starts a process. The tests run as threads, and a child one forks holds
/// every file another has open until it runs its program: a script being
/// written is then busy (`ETXTBSY`) for whoever runs it next.
static SPAWNS: RwLock<()> = RwLock::new(());

/// What `command` printed and how it ended.
fn output(command: &mut process::Command) -> Output {
    let _spawning = SPAWNS.read().unwrap_or_else(PoisonError::into_inner);
    command.output().unwrap()
}

/// A `git` that is the shell script `body`, in the directory returned, under
/// `root`.
fn fake_git(root: &Path, body: &str) -> PathBuf {
    let bin = root.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let git = bin.join("git");
    let _writing = SPAWNS.write().unwrap_or_else(PoisonError::into_inner);
    fs::write(&git, format!("#!/bin/sh\n{body}")).unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// Runs the binary with its configuration under `config_home`, and its
/// other directories under the parent of `config_home`.
fn ai_ctl(config_home: &Path, args: &[&str]) -> Output {
    output(
        process::Command::new(env!("CARGO_BIN_EXE_ai-ctl"))
            .args(args)
            .env_clear()
            .env("HOME", config_home.parent().unwrap())
            .env("XDG_CONFIG_HOME", config_home),
    )
}

#[test]
fn init_installs_the_inventory_once() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let models = root.path().join("models");
    fs::create_dir(&models).unwrap();
    let models_arg = models.to_str().unwrap();
    let inventory = config.join("ai-ctl/inventory.toml");

    let first = ai_ctl(&config, &["init", "--models-dir", models_arg]);
    assert!(first.status.success(), "{first:?}");
    assert_eq!(
        String::from_utf8_lossy(&first.stdout),
        format!(
            "Installed {}\nModels directory: {models_arg}\nNext: uncomment an example in it, or write \
             your own model, then run `ai-ctl doctor`.\n",
            inventory.display()
        )
    );
    let installed = fs::read_to_string(&inventory).unwrap();
    assert!(installed.contains(&format!("models_dir = \"{models_arg}\"")));
    assert!(!installed.contains("${"), "a placeholder is left");

    fs::write(&inventory, "# edited by hand\n").unwrap();
    let second = ai_ctl(&config, &["init", "--models-dir", models_arg]);
    assert!(!second.status.success());
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert!(stderr.contains("already exists"), "{stderr}");
    assert_eq!(
        fs::read_to_string(&inventory).unwrap(),
        "# edited by hand\n"
    );
}

#[test]
fn init_refuses_a_missing_models_directory() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let missing = root.path().join("missing");
    let output = ai_ctl(
        &config,
        &["init", "--models-dir", missing.to_str().unwrap()],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("does not exist"), "{stderr}");
    assert!(!config.exists(), "nothing is written on failure");
}

#[test]
fn build_list_on_a_fresh_machine_names_each_project() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let output = ai_ctl(&config, &["build", "list"]);
    assert!(output.status.success(), "{output:?}");
    // What follows depends on the card of the machine the test runs on.
    let listed = String::from_utf8_lossy(&output.stdout);
    let projects: Vec<&str> = listed
        .lines()
        .map(|line| line.split_once(": no build").unwrap().0)
        .collect();
    assert_eq!(
        projects,
        [
            "llama.cpp",
            "whisper.cpp",
            "stable-diffusion.cpp",
            "audio.cpp",
            "basalt"
        ]
    );
}

/// Runs `build outdated` with `git` a script that prints `listing`.
fn outdated_with_git(root: &Path, args: &[&str], listing: &str) -> Output {
    let bin = fake_git(root, &format!("printf '{listing}'\n"));
    output(
        process::Command::new(env!("CARGO_BIN_EXE_ai-ctl"))
            .args(["build", "outdated"])
            .args(args)
            .env_clear()
            .env("HOME", root)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display())),
    )
}

#[test]
fn build_outdated_exits_4_for_a_project_that_was_never_built() {
    let root = tempfile::tempdir().unwrap();
    let output = outdated_with_git(
        root.path(),
        &["llama.cpp"],
        "aaa\\trefs/tags/v1.0.0\\nbbb\\trefs/tags/v0.9.0\\n",
    );
    assert_eq!(
        output.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "llama.cpp   -  newest v1.0.0  not built\n\
             llama-swap  -  pinned {}    not installed; ai-ctl gateway install\n",
            PINNED.release
        )
    );
}

#[test]
fn build_outdated_reads_the_tags_outside_the_repository_it_stands_in() {
    let root = tempfile::tempdir().unwrap();
    // As git does, the script runs in the directory -C names, and reads the
    // configuration of a repository found there.
    let bin = fake_git(
        root.path(),
        "[ \"$1\" = -C ] && cd \"$2\"\n\
         [ -e .git ] && { echo 'fatal: bad config line 6' >&2; exit 128; }\n\
         printf 'aaa\\trefs/tags/v1.0.0\\n'\n",
    );
    let repository = root.path().join("repository");
    fs::create_dir_all(repository.join(".git")).unwrap();
    let output = output(
        process::Command::new(env!("CARGO_BIN_EXE_ai-ctl"))
            .args(["build", "outdated", "llama.cpp"])
            .current_dir(&repository)
            .env_clear()
            .env("HOME", root.path())
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display())),
    );
    assert_eq!(
        output.status.code(),
        Some(4),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn build_outdated_exits_1_when_a_project_cannot_be_read() {
    let root = tempfile::tempdir().unwrap();
    let output = outdated_with_git(root.path(), &["llama.cpp"], "aaa\\trefs/tags/backup\\n");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.starts_with(
            "llama.cpp   -  newest unknown  cannot read its releases: no release tag of"
        ),
        "{stdout}"
    );
}

#[test]
fn build_update_needs_an_inventory_or_a_known_project() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let output = ai_ctl(&config, &["build", "update"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("ai-ctl init --models-dir <dir>"),
        "{stderr}"
    );
    let output = ai_ctl(&config, &["build", "update", "llama-swap"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no recipe for `llama-swap`"), "{stderr}");
}

#[test]
fn build_outdated_needs_an_inventory_or_a_known_project() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let output = ai_ctl(&config, &["build", "outdated"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("ai-ctl init --models-dir <dir>"),
        "{stderr}"
    );
    let output = ai_ctl(&config, &["build", "outdated", "nope.cpp"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no recipe for `nope.cpp`"), "{stderr}");
}

#[test]
fn build_use_refuses_a_build_that_does_not_exist() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let output = ai_ctl(&config, &["build", "use", "llama.cpp", "b1"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("llama.cpp has no build b1"), "{stderr}");
    let unknown = ai_ctl(&config, &["build", "use", "nope.cpp", "b1"]);
    let stderr = String::from_utf8_lossy(&unknown.stderr);
    assert!(stderr.contains("no recipe for `nope.cpp`"), "{stderr}");
}

fn gateway_action(args: &[&str]) -> Result<GatewayAction, clap::Error> {
    let argv = ["ai-ctl", "gateway"].iter().chain(args).copied();
    Cli::try_parse_from(argv).map(|cli| match cli.command {
        Command::Gateway { action } => action,
        other => panic!("{other:?}"),
    })
}

#[test]
fn gateway_install_installs_the_pinned_release_alone() {
    assert!(matches!(
        gateway_action(&["install"]).unwrap(),
        GatewayAction::Install
    ));
    let digest = "9f561442a43ed71043105891a10a41019efdc8c023f5a3c807bcf12fbd2a048d";
    for args in [
        &["install", "--version", "266"][..],
        &["install", "--version", "264", "--sha256", digest],
        &["install", "--sha256", digest],
    ] {
        assert!(gateway_action(args).is_err(), "{args:?} accepted");
    }
    assert!(gateway_action(&[]).is_err());
}

#[test]
fn gateway_config_needs_an_inventory() {
    assert!(matches!(
        gateway_action(&["config"]).unwrap(),
        GatewayAction::Config
    ));
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let output = ai_ctl(&config, &["gateway", "config"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("ai-ctl init --models-dir <dir>"),
        "{stderr}"
    );
}

#[test]
fn logs_takes_a_follow_flag_and_a_model() {
    let parse = |args: &[&str]| {
        let argv = ["ai-ctl", "logs"].iter().chain(args).copied();
        match Cli::try_parse_from(argv).unwrap().command {
            Command::Logs { follow, model } => (follow, model),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(parse(&[]), (false, None));
    assert_eq!(parse(&["-f"]), (true, None));
    assert_eq!(
        parse(&["--follow", "qwen3.8-27b"]),
        (true, Some("qwen3.8-27b".to_owned()))
    );
}

#[test]
fn doctor_exits_1_when_a_check_fails() {
    // No inventory and no llama-swap: whatever the machine, checks fail.
    let root = tempfile::tempdir().unwrap();
    let output = ai_ctl(&root.path().join("config"), &["doctor", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["healthy"], false);
}

#[test]
fn status_without_a_gateway_exits_3() {
    let root = tempfile::tempdir().unwrap();
    let output = ai_ctl(&root.path().join("config"), &["status"]);
    assert_eq!(output.status.code(), Some(3));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with("Gateway     stopped\n"), "{stdout}");
}

#[test]
fn status_json_without_a_gateway_exits_3_with_its_document() {
    let root = tempfile::tempdir().unwrap();
    let output = ai_ctl(&root.path().join("config"), &["status", "--json"]);
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(document["running"], false);
    assert_eq!(document["gateway"], Value::Null);
}

#[test]
fn status_json_prints_nothing_on_an_error() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join(".local/state/ai-ctl/gateway");
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("gateway.json"), "not json").unwrap();
    let output = ai_ctl(&root.path().join("config"), &["status", "--json"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
}

#[test]
fn up_and_down_take_a_hold() {
    let command = |args: &[&str]| {
        let argv = ["ai-ctl"].iter().chain(args).copied();
        Cli::try_parse_from(argv).map(|cli| cli.command)
    };
    assert!(matches!(
        command(&["down"]).unwrap(),
        Command::Down { hold: None }
    ));
    assert!(matches!(
        command(&["down", "--hold", "trial of an engine"]).unwrap(),
        Command::Down { hold: Some(reason) } if reason == "trial of an engine"
    ));
    assert!(command(&["down", "--hold"]).is_err());
    assert!(command(&["down", "--hold", ""]).is_err());
    assert!(matches!(
        command(&["up"]).unwrap(),
        Command::Up { lift_hold: false }
    ));
    assert!(matches!(
        command(&["up", "--lift-hold"]).unwrap(),
        Command::Up { lift_hold: true }
    ));
}

#[test]
fn a_down_that_fails_once_it_set_its_hold_says_that_the_hold_stands() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join(".local/state/ai-ctl/gateway");
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("gateway.json"), "not json").unwrap();
    let config = root.path().join("config");
    let down = ai_ctl(&config, &["down", "--hold", "trial of an engine"]);
    assert_eq!(down.status.code(), Some(1), "{down:?}");
    assert!(state.join("hold.json").exists());
    let stderr = String::from_utf8_lossy(&down.stderr);
    assert!(
        stderr.starts_with("Held stopped until `ai-ctl up --lift-hold`\nerror: "),
        "{stderr}"
    );
}

#[test]
fn a_gateway_stopped_with_a_hold_is_refused_by_up_until_it_is_lifted() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let down = ai_ctl(&config, &["down", "--hold", "trial of an engine"]);
    assert_eq!(down.status.code(), Some(0), "{down:?}");
    assert_eq!(
        String::from_utf8_lossy(&down.stdout),
        "No gateway running\n"
    );
    let steps = String::from_utf8_lossy(&down.stderr);
    assert!(
        steps.contains("Held stopped until `ai-ctl up --lift-hold`\n"),
        "{steps}"
    );

    let up = ai_ctl(&config, &["up"]);
    assert_eq!(up.status.code(), Some(1), "{up:?}");
    let refusal = String::from_utf8_lossy(&up.stderr);
    assert!(refusal.contains("UTC: trial of an engine;"), "{refusal}");

    // No inventory: this start fails, and leaves the hold.
    let lifting = ai_ctl(&config, &["up", "--lift-hold"]);
    assert_eq!(lifting.status.code(), Some(1), "{lifting:?}");
    let cause = String::from_utf8_lossy(&lifting.stderr);
    assert!(!cause.contains("trial of an engine"), "{cause}");

    let status = ai_ctl(&config, &["status", "--json"]);
    assert_eq!(status.status.code(), Some(3), "{status:?}");
    let document: Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(document["hold"]["reason"], "trial of an engine");
}

/// A process the test started, killed and waited for when the test ends,
/// by a panic too.
struct Running(process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A gateway `status` finds running under `root`, the home of the commands
/// run: its process, its PID and its address.
fn recorded_gateway(root: &Path) -> (Running, u32, SocketAddr) {
    // The recorded llama-swap: a link to `sleep`, which this test runs; a
    // copy could not be run while still open for writing.
    let binary = root.join("llama-swap");
    std::os::unix::fs::symlink("/usr/bin/sleep", &binary).unwrap();
    let spawning = SPAWNS.read().unwrap_or_else(PoisonError::into_inner);
    let gateway = Running(process::Command::new(&binary).arg("60").spawn().unwrap());
    drop(spawning);
    let pid = gateway.0.id();
    let state = root.join(".local/state/ai-ctl/gateway");
    fs::create_dir_all(&state).unwrap();
    // Nothing listens on port 0: `status` only warns that it cannot list
    // the models.
    let listen: SocketAddr = "127.0.0.1:0".parse().unwrap();
    fs::write(
        state.join("gateway.json"),
        format!(
            "{{\"pid\": {pid}, \"binary\": \"{}\", \"listen\": \"{listen}\"}}",
            binary.display()
        ),
    )
    .unwrap();
    (gateway, pid, listen)
}

#[test]
fn status_with_a_running_gateway_exits_0() {
    let root = tempfile::tempdir().unwrap();
    let (gateway, pid, listen) = recorded_gateway(root.path());
    let output = ai_ctl(&root.path().join("config"), &["status"]);
    drop(gateway);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.starts_with(&format!(
            "Gateway     running on http://{listen} (PID {pid})\n"
        )),
        "{stdout}"
    );
}

#[test]
fn status_json_gives_a_running_gateways_pid_and_address_its_warnings_on_stderr() {
    let root = tempfile::tempdir().unwrap();
    let (gateway, pid, listen) = recorded_gateway(root.path());
    let output = ai_ctl(&root.path().join("config"), &["status", "--json"]);
    drop(gateway);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(document["running"], true);
    assert_eq!(document["gateway"]["pid"], pid);
    assert_eq!(document["gateway"]["listen"], listen.to_string());
    assert_eq!(document["gateway"]["url"], format!("http://{listen}"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot list the gateway's models"),
        "{stderr}"
    );
}

#[test]
fn logs_before_any_up_is_an_error_naming_up() {
    let root = tempfile::tempdir().unwrap();
    let output = ai_ctl(&root.path().join("config"), &["logs"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("the gateway has not run yet; start it with `ai-ctl up`"),
        "{stderr}"
    );
}

#[test]
fn bench_run_takes_a_model_repetitions_and_scenarios() {
    let parse = |args: &[&str]| {
        let argv = ["ai-ctl", "bench", "run"].iter().chain(args).copied();
        Cli::try_parse_from(argv).map(|cli| match cli.command {
            Command::Bench {
                action:
                    BenchAction::Run {
                        model,
                        repeat,
                        scenarios,
                    },
            } => (model, repeat, scenarios),
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(
        parse(&["qwen3.8-27b"]).unwrap(),
        ("qwen3.8-27b".to_owned(), 5, vec![])
    );
    assert_eq!(
        parse(&[
            "m",
            "--repeat",
            "10",
            "--scenario",
            "session",
            "--scenario",
            "depth"
        ])
        .unwrap(),
        (
            "m".to_owned(),
            10,
            vec![ScenarioArg::Session, ScenarioArg::Depth]
        )
    );
    assert!(parse(&[]).is_err());
    assert!(parse(&["m", "--repeat", "0"]).is_err());
    assert!(parse(&["m", "--scenario", "load"]).is_err());
}

#[test]
fn each_scenario_option_runs_the_scenario_of_its_name() {
    for arg in ScenarioArg::value_variants() {
        let name = arg.to_possible_value().unwrap().get_name().to_owned();
        assert_eq!(Scenario::from(*arg).name(), name);
    }
}

#[test]
fn bench_run_without_a_gateway_names_up() {
    let root = tempfile::tempdir().unwrap();
    let output = ai_ctl(
        &root.path().join("config"),
        &["bench", "run", "qwen3.8-27b"],
    );
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        stderr,
        "error: no gateway runs; start it with `ai-ctl up`\n"
    );
}

#[test]
fn bench_compare_takes_two_runs_or_more() {
    let parse = |args: &[&str]| {
        let argv = ["ai-ctl", "bench", "compare"].iter().chain(args).copied();
        Cli::try_parse_from(argv).map(|cli| match cli.command {
            Command::Bench {
                action: BenchAction::Compare { runs },
            } => runs,
            other => panic!("{other:?}"),
        })
    };
    assert_eq!(parse(&["a", "b", "c"]).unwrap(), ["a", "b", "c"]);
    assert!(parse(&["a"]).is_err());
    assert!(parse(&[]).is_err());
    assert!(matches!(
        Cli::try_parse_from(["ai-ctl", "bench", "list"])
            .unwrap()
            .command,
        Command::Bench {
            action: BenchAction::List
        }
    ));
}

#[test]
fn bench_list_and_compare_without_saved_runs() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    let list = ai_ctl(&config, &["bench", "list"]);
    assert!(list.status.success());
    assert_eq!(
        String::from_utf8_lossy(&list.stdout),
        "No saved run; `ai-ctl bench run <model>` makes one.\n"
    );
    let compare = ai_ctl(&config, &["bench", "compare", "a", "b"]);
    assert_eq!(compare.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&compare.stderr),
        "error: no run is saved as a; `ai-ctl bench list` lists them\n"
    );
}

#[test]
fn status_tells_the_ram_and_warns_of_what_it_cannot_read() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("config");
    fs::create_dir_all(config.join("ai-ctl")).unwrap();
    let inventory = include_str!("fixtures/inventory.toml");
    fs::write(config.join("ai-ctl/inventory.toml"), inventory).unwrap();
    let state = root.path().join(".local/state/ai-ctl/gateway");
    fs::create_dir_all(&state).unwrap();
    fs::write(state.join("starts.json"), "not json").unwrap();

    let output = ai_ctl(&config, &["status", "--json"]);
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    let ram = &document["ram"];
    assert!(
        ram["available_mib"].as_u64().is_some_and(|mib| mib > 0),
        "{document}"
    );
    assert_eq!(ram["reserve_mib"], 8192);
    assert_eq!(ram["models"], Value::Null);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("warning: cannot read what RAM the models hold"),
        "{stderr}"
    );

    let output = ai_ctl(&config, &["status"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.lines().find(|line| line.starts_with("RAM "));
    assert!(
        line.is_some_and(|line| line.contains("8192 MiB kept")),
        "{stdout}"
    );
}

/// The detail of `doctor`'s check of llama.cpp's configuration files, run
/// with `vars` alone on the fixtures' inventory, installed where `vars` put
/// it.
fn llama_cpp_config_detail(inventory_dir: &Path, vars: &[(&str, &Path)]) -> String {
    fs::create_dir_all(inventory_dir).unwrap();
    let inventory = include_str!("fixtures/inventory.toml");
    fs::write(inventory_dir.join("inventory.toml"), inventory).unwrap();
    let output = output(
        process::Command::new(env!("CARGO_BIN_EXE_ai-ctl"))
            .args(["doctor", "--json"])
            .env_clear()
            .envs(vars.iter().copied()),
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    let checks = report["sections"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|section| section["checks"].as_array().unwrap());
    let check = checks
        .into_iter()
        .find(|check| check["name"] == "llama.cpp's config.ini")
        .unwrap_or_else(|| panic!("{report}"));
    format!(
        "{}: {}",
        check["status"].as_str().unwrap(),
        check["detail"].as_str().unwrap()
    )
}

#[test]
fn doctor_fails_on_a_configuration_file_llama_server_would_find() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let inventory_dir = home.join(".config/ai-ctl");
    let vars = [("HOME", home)];
    let file = home.join(".config/llama.cpp/config.ini");
    let named = file.to_str().unwrap();
    let detail = || llama_cpp_config_detail(&inventory_dir, &vars);

    assert!(!detail().contains(named), "{}", detail());

    fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(home.join("nowhere"), &file).unwrap();
    assert!(!detail().contains(named), "{}", detail());

    fs::remove_file(&file).unwrap();
    fs::write(&file, "api-key = second\n").unwrap();
    assert!(detail().starts_with("fail: "), "{}", detail());
    assert!(detail().contains(named), "{}", detail());
    let empty = [("HOME", home), ("XDG_CONFIG_HOME", Path::new(""))];
    let with_an_empty_variable = llama_cpp_config_detail(&inventory_dir, &empty);
    assert_eq!(with_an_empty_variable, detail());

    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(detail().starts_with("fail: "), "{}", detail());
    assert!(detail().contains(named), "{}", detail());
}

#[test]
fn doctor_looks_for_llama_servers_configuration_file_under_xdg_config_home_as_it_does() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path();
    let elsewhere = home.join("elsewhere");
    let file = elsewhere.join("llama.cpp/config.ini");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "").unwrap();
    let vars = [("HOME", home), ("XDG_CONFIG_HOME", elsewhere.as_path())];
    let detail = llama_cpp_config_detail(&elsewhere.join("ai-ctl"), &vars);
    assert!(detail.starts_with("fail: "), "{detail}");
    assert!(detail.contains(file.to_str().unwrap()), "{detail}");

    // A relative path: ai-ctl's own files go under `HOME`, and llama-server
    // counts it from the gateway's directory, where it runs.
    let relative = [("HOME", home), ("XDG_CONFIG_HOME", Path::new("cfg"))];
    let read = home.join(".local/state/ai-ctl/gateway/cfg/llama.cpp/config.ini");
    let detail = llama_cpp_config_detail(&home.join(".config/ai-ctl"), &relative);
    assert!(!detail.contains(read.to_str().unwrap()), "{detail}");
    fs::create_dir_all(read.parent().unwrap()).unwrap();
    fs::write(&read, "").unwrap();
    let detail = llama_cpp_config_detail(&home.join(".config/ai-ctl"), &relative);
    assert!(detail.starts_with("fail: "), "{detail}");
    assert!(detail.contains(read.to_str().unwrap()), "{detail}");
}

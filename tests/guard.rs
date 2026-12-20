//! `ai-ctl guard`, as llama-swap runs it: the binary replaces itself with a
//! model's server, or exits with why it does not. `systemd-run` is a script
//! that keeps its arguments and runs the command, but in the last test,
//! which makes a real scope and is skipped where the user's systemd does not
//! answer.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::LazyLock;

use ai_ctl::application::ports::MachineMemory;
use ai_ctl::infrastructure::memory::SystemMemory;
use ai_ctl::presentation::cli::Cli;
use clap::{CommandFactory, Parser};
use serde_json::Value;
use tempfile::TempDir;

/// The directory of the fake `systemd-run`, written before any test starts a
/// process: a child forked meanwhile would keep the script busy.
static BIN: LazyLock<TempDir> = LazyLock::new(|| {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("systemd-run");
    let text = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$HOME/systemd-run.args\"\n\
                while [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n";
    fs::write(&script, text).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    dir
});

/// `ai-ctl guard` with `args`, its files under `home`.
fn guard(home: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ai-ctl"));
    command
        .arg("guard")
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("PATH", format!("{}:/usr/bin:/bin", BIN.path().display()));
    command
}

fn run(home: &Path, args: &[&str]) -> Output {
    guard(home, args).output().unwrap()
}

/// The arguments the fake `systemd-run` was given.
fn scope_args(home: &Path) -> Vec<String> {
    let text = fs::read_to_string(home.join("systemd-run.args")).unwrap();
    text.lines().map(str::to_owned).collect()
}

fn starts_file(home: &Path) -> PathBuf {
    home.join(".local/state/ai-ctl/gateway/starts.json")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_figure_comes_with_the_reserve_and_the_command_is_hidden() {
    let parse = |args: &[&str]| {
        let argv = ["ai-ctl", "guard", "--model", "qwen"];
        Cli::try_parse_from(argv.iter().chain(args))
    };
    assert!(parse(&["--", "server"]).is_ok());
    assert!(parse(&["--ram-mib", "1", "--reserve-mib", "0", "--", "server"]).is_ok());
    assert!(parse(&["--ram-mib", "1", "--", "server"]).is_err());
    assert!(parse(&["--reserve-mib", "1", "--", "server"]).is_err());
    assert!(parse(&[]).is_err());
    let help = Cli::command().render_long_help().to_string();
    assert!(!help.contains("guard"), "{help}");
}

#[test]
fn the_server_takes_the_guards_place() {
    let home = tempfile::tempdir().unwrap();
    let server = "echo $$ $PPID; cat /proc/self/oom_score_adj; echo \"$1\"; exit 7";
    let child = guard(
        home.path(),
        &[
            "--model", "qwen", "--", "/bin/sh", "-c", server, "sh", "$HOME",
        ],
    )
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
    let pid = child.id();
    let output = child.wait_with_output().unwrap();
    // The PID, the parent and the exit status llama-swap follows.
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("{pid} {}\n1000\n$HOME\n", std::process::id())
    );
    assert_eq!(output.status.code(), Some(7));
    let args = scope_args(home.path());
    assert!(args.contains(&format!("--unit=ai-ctl-qwen-{pid}.scope")));
    assert!(!args.iter().any(|arg| arg.contains("Memory")), "{args:?}");
    assert!(!starts_file(home.path()).exists());
}

#[test]
fn a_start_the_ram_holds_is_bounded_and_recorded() {
    let home = tempfile::tempdir().unwrap();
    let output = run(
        home.path(),
        &[
            "--model",
            "qwen",
            "--ram-mib",
            "1",
            "--reserve-mib",
            "0",
            "--",
            "/bin/sh",
            "-c",
            "echo $$",
        ],
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let args = scope_args(home.path());
    let limit = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--property=MemoryMax=")?.strip_suffix('M'))
        .and_then(|mib| mib.parse::<u64>().ok());
    assert!(limit.is_some_and(|mib| mib > 1), "{args:?}");
    let starts: Value =
        serde_json::from_str(&fs::read_to_string(starts_file(home.path())).unwrap()).unwrap();
    let pid = String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u64>()
        .unwrap();
    assert_eq!(starts[0]["model"], "qwen");
    assert_eq!(starts[0]["pid"], pid);
    assert_eq!(starts[0]["ram_mib"], 1);
}

#[test]
fn a_start_the_ram_does_not_hold_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let started = home.path().join("started");
    let ram = u32::MAX.to_string();
    let output = run(
        home.path(),
        &[
            "--model",
            "qwen",
            "--ram-mib",
            &ram,
            "--reserve-mib",
            "0",
            "--",
            "touch",
            started.to_str().unwrap(),
        ],
    );
    assert_eq!(output.status.code(), Some(78));
    let error = stderr(&output);
    assert!(
        error.starts_with(&format!("error: model `qwen` needs {ram} MiB of RAM and ")),
        "{error}"
    );
    assert_eq!(error.lines().count(), 1, "{error}");
    assert!(!started.exists());
    assert!(!starts_file(home.path()).exists());
}

#[test]
fn a_containers_client_runs_out_of_any_scope() {
    let home = tempfile::tempdir().unwrap();
    let score = "/proc/self/oom_score_adj";
    let output = run(
        home.path(),
        &["--model", "qwen", "--container", "--", "cat", score],
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        fs::read_to_string(score).unwrap()
    );
    assert!(!home.path().join("systemd-run.args").exists());
}

#[test]
fn a_machine_without_systemd_run_starts_nothing() {
    let home = tempfile::tempdir().unwrap();
    let output = guard(home.path(), &["--model", "qwen", "--", "/bin/true"])
        .env("PATH", home.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "error: model `qwen` cannot start: systemd-run not found\n"
    );
}

/// The first line the server of `child` prints, empty when none started.
fn first_line(child: &mut Child) -> String {
    let mut line = String::new();
    let stdout = child.stdout.as_mut().unwrap();
    BufReader::new(stdout).read_line(&mut line).unwrap();
    line
}

#[test]
fn two_starts_at_once_do_not_both_pass_on_the_same_ram() {
    let home = tempfile::tempdir().unwrap();
    let available = SystemMemory::new().available_mib().unwrap();
    // Each holds alone, the two do not; the server takes none of it.
    let ram = (available * 6 / 10).to_string();
    let mut children: Vec<Child> = ["a", "b"]
        .map(|model| {
            guard(
                home.path(),
                &[
                    "--model",
                    model,
                    "--ram-mib",
                    &ram,
                    "--reserve-mib",
                    "0",
                    "--",
                    "/bin/sh",
                    "-c",
                    "echo started; read stop",
                ],
            )
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
        })
        .into();
    let lines: Vec<String> = children.iter_mut().map(first_line).collect();
    let mut refusals = Vec::new();
    for (child, line) in children.iter_mut().zip(&lines) {
        if line.is_empty() {
            let mut error = String::new();
            child
                .stderr
                .as_mut()
                .unwrap()
                .read_to_string(&mut error)
                .unwrap();
            refusals.push((child.wait().unwrap().code(), error));
        }
    }
    for child in &mut children {
        drop(child.stdin.take());
        child.wait().unwrap();
    }
    assert_eq!(refusals.len(), 1, "{lines:?} {refusals:?}");
    let (code, error) = &refusals[0];
    assert_eq!(*code, Some(78), "{error}");
    assert!(error.contains(&format!("the {ram} MiB `")), "{error}");
    assert!(error.contains("has still to take"), "{error}");
}

#[test]
fn a_real_scope_holds_the_server_and_its_limit() {
    let mut probe = Command::new("systemd-run");
    probe.args(["--user", "--scope", "--quiet", "--collect", "--", "true"]);
    if !probe.output().is_ok_and(|output| output.status.success()) {
        println!("skipped: the user's systemd does not answer");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let server = "echo $$; group=$(sed s/^0::// /proc/self/cgroup); echo $group; \
                  cat /sys/fs/cgroup$group/memory.max /sys/fs/cgroup$group/memory.swap.max";
    // The caller's environment, where the user's systemd is found.
    let output = Command::new(env!("CARGO_BIN_EXE_ai-ctl"))
        .args([
            "guard",
            "--model",
            "ai-ctl-test",
            "--ram-mib",
            "1",
            "--reserve-mib",
            "0",
        ])
        .args(["--", "/bin/sh", "-c", server])
        .env("XDG_STATE_HOME", home.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let [pid, group, limit, swap] = text.lines().collect::<Vec<_>>()[..] else {
        panic!("{text}");
    };
    assert!(
        group.ends_with(&format!("/ai-ctl-ai-ctl-test-{pid}.scope")),
        "{group}"
    );
    assert!(limit.parse::<u64>().is_ok_and(|bytes| bytes > 0), "{limit}");
    assert_eq!(swap, "0");
}

#[test]
fn status_tells_what_a_model_the_guard_started_holds() {
    let mut probe = Command::new("systemd-run");
    probe.args(["--user", "--scope", "--quiet", "--collect", "--", "true"]);
    if !probe.output().is_ok_and(|output| output.status.success()) {
        println!("skipped: the user's systemd does not answer");
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let ai_ctl = |args: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ai-ctl"));
        command
            .args(args)
            .env("XDG_STATE_HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path());
        command
    };
    // The shell keeps 16 MiB in a variable until its stdin closes.
    let server = "x=$(head -c 16777216 /dev/zero | tr '\\0' a); echo ready; read stop";
    let mut child = ai_ctl(&[
        "guard",
        "--model",
        "ai-ctl-held",
        "--ram-mib",
        "64",
        "--reserve-mib",
        "0",
        "--",
        "/bin/sh",
        "-c",
        server,
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .spawn()
    .unwrap();
    let ready = first_line(&mut child);
    let output = ai_ctl(&["status", "--json"]).output().unwrap();
    drop(child.stdin.take());
    child.wait().unwrap();
    assert_eq!(ready, "ready\n");
    let document: Value = serde_json::from_slice(&output.stdout).unwrap();
    let model = &document["ram"]["models"][0];
    assert_eq!(
        (&model["id"], &model["ram_mib"]),
        (&"ai-ctl-held".into(), &64.into())
    );
    assert!(
        model["held_mib"].as_u64().is_some_and(|mib| mib >= 16),
        "{document}"
    );
}

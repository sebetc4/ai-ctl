//! `ai-ctl up`, `down`, `status` and `logs`: start, stop and read the
//! gateway, with their steps on stderr.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::process::ExitCode;

use anyhow::Result;
use serde_json::{Value, json};

use crate::application::lifecycle::{
    Configuration, Down, Event, Leftover, Lifecycle, LogEnd, Serving, Status, Up, abandoned,
    kill_command, mib, models_list, named, run_by_another_gateway, up_command,
};
use crate::application::ports::Hold;
use crate::application::ram::{self, Ram, Reserve};
use crate::domain::earlyoom::Earlyoom;

use super::Services;

/// The exit status of `status` when no gateway runs, as `systemctl status`
/// gives for a unit that does not run.
const NOT_RUNNING: u8 = 3;

fn lifecycle(services: &Services) -> Lifecycle<'_> {
    Lifecycle {
        configurator: services.configurator(),
        releases: services.releases.as_ref(),
        gateway: services.gateway.as_ref(),
        processes: services.processes.as_ref(),
        ports: services.ports.as_ref(),
        api: services.api.as_ref(),
        containers: services.containers.as_ref(),
        protection: services.protection.as_ref(),
        pause: services.pause,
        now: services.now,
    }
}

/// Runs `ai-ctl up`.
pub fn up(services: &Services, lift_hold: bool) -> Result<ExitCode> {
    let mut stderr = io::stderr();
    let up = lifecycle(services).up(lift_hold, &mut |event| {
        // A write error is ignored: starting goes on.
        let _ = writeln!(stderr, "{}", render_event(&event));
    })?;
    super::print(&render_up(&up))?;
    Ok(ExitCode::SUCCESS)
}

/// Runs `ai-ctl down`.
pub fn down(services: &Services, reason: Option<String>) -> Result<ExitCode> {
    let hold = reason.map(|reason| Hold {
        reason,
        since: (services.clock)(),
    });
    let mut stderr = io::stderr();
    let down = lifecycle(services).down(hold.as_ref(), &mut |event| {
        // A write error is ignored: stopping goes on.
        let _ = writeln!(stderr, "{}", render_event(&event));
    })?;
    super::print(&render_down(&down))?;
    Ok(ExitCode::SUCCESS)
}

/// Runs `ai-ctl status`, as text or as JSON: exits 0 when the gateway runs,
/// 3 when it does not.
pub fn status(services: &Services, json: bool) -> Result<ExitCode> {
    let mut stderr = io::stderr();
    let status = lifecycle(services).status(&mut |event| {
        // A write error is ignored: reading goes on.
        let _ = writeln!(stderr, "{}", render_event(&event));
    })?;
    let inventory = services.inventory.load().ok().flatten();
    let ram = ram::read(
        services.guard(),
        services.protection.as_ref(),
        inventory.as_ref(),
        &mut |warning| {
            let _ = writeln!(stderr, "warning: {warning}");
        },
    );
    let output = if json {
        let mut document = render_status_json(&status);
        document["ram"] = ram_json(ram.as_ref());
        super::json_text(&document)?
    } else {
        render_status(&status) + &ram.as_ref().map(render_ram).unwrap_or_default()
    };
    super::print(&output)?;
    Ok(if status.gateway.is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(NOT_RUNNING)
    })
}

/// Runs `ai-ctl logs`: the gateway's log, or one model's stream. A reader
/// that goes (`ai-ctl logs | head`) ends it without an error.
pub fn logs(services: &Services, follow: bool, model: Option<&str>) -> Result<ExitCode> {
    let lifecycle = lifecycle(services);
    let mut stdout = io::stdout().lock();
    let ended = match model {
        Some(model) => lifecycle
            .model_log(model, &mut stdout)
            .map(|()| Some("The gateway ended the stream")),
        None => lifecycle.log(follow, &mut stdout).map(render_log_end),
    };
    match ended {
        Ok(Some(line)) => {
            let _ = writeln!(io::stderr(), "{line}");
        }
        Ok(None) => {}
        Err(err) if super::closed_pipe(&err) => {}
        Err(err) => return Err(err),
    }
    Ok(ExitCode::SUCCESS)
}

pub fn render_event(event: &Event) -> String {
    match event {
        Event::Forgotten { pid, liveness } => format!(
            "The gateway recorded with PID {pid} {}; record removed",
            liveness.describe(*pid)
        ),
        Event::Pulling { image } => format!("Pulling {image}; an image takes several minutes"),
        Event::Starting { release, listen } => format!("Starting llama-swap {release} on {listen}"),
        Event::Held => "Held stopped until `ai-ctl up --lift-hold`".to_owned(),
        Event::Unloading => "Unloading the models".to_owned(),
        Event::Stopping { pid } => format!("Stopping llama-swap (PID {pid})"),
        Event::Killing { pid } => {
            format!("llama-swap (PID {pid}) outlived SIGTERM; sending SIGKILL")
        }
        Event::Releasing { processes } => {
            let pids: Vec<String> = processes.iter().map(|p| p.pid.to_string()).collect();
            let pids = pids.join(", ");
            match mib(processes) {
                0 => format!("Waiting for PID {pids} to end"),
                mib => format!("Waiting for PID {pids} to release {mib} MiB of GPU memory"),
            }
        }
        Event::Warning(message) => format!("warning: {message}"),
    }
}

pub fn render_up(up: &Up) -> String {
    match up {
        Up::Started {
            pid,
            release,
            listen,
            log,
            preload,
        } => {
            let mut out =
                format!("Gateway up on http://{listen} (llama-swap {release}, PID {pid})\n");
            if !preload.is_empty() {
                let _ = writeln!(out, "Loading in the background: {}", preload.join(", "));
            }
            let _ = writeln!(out, "Log: {}", log.display());
            out
        }
        Up::Running { pid, listen } => {
            format!("Gateway up already on http://{listen} (PID {pid})\n")
        }
    }
}

/// The line `logs` ends with on stderr, if any.
pub fn render_log_end(end: LogEnd) -> Option<&'static str> {
    match end {
        LogEnd::Printed => None,
        LogEnd::NoGateway => Some("No gateway running; nothing more to follow"),
        LogEnd::Stopped => Some("The gateway stopped"),
        LogEnd::Replaced => {
            Some("A new gateway log replaced this one; run `ai-ctl logs -f` again to follow it")
        }
    }
}

/// One line of `status`: its label in a column, then its value.
fn line(out: &mut String, label: &str, value: &str) {
    let _ = writeln!(out, "{label:<12}{value}");
}

pub fn render_status(status: &Status) -> String {
    let mut out = String::new();
    let Some(gateway) = &status.gateway else {
        line(&mut out, "Gateway", "stopped");
        render_hold(&mut out, status.hold.as_ref());
        if let Some(gpu) = status.gpu {
            line(
                &mut out,
                "GPU memory",
                &format!("{} of {} MiB in use", gpu.used_mib, gpu.usable_mib),
            );
        }
        render_leftovers(&mut out, &status.leftovers);
        return out;
    };
    line(&mut out, "Gateway", &gateway.running_on());
    render_hold(&mut out, status.hold.as_ref());
    match gateway.models.as_deref() {
        Some([]) => line(&mut out, "Models", "none loaded"),
        Some(models) => line(&mut out, "Models", &models_list(models)),
        // The warning on stderr says why.
        None => {}
    }
    if let Some(gpu) = status.gpu {
        let mut memory = format!("{} of {} MiB in use", gpu.used_mib, gpu.usable_mib);
        if !gateway.held.is_empty() {
            let _ = write!(
                memory,
                ", {} MiB by the gateway's models",
                mib(&gateway.held)
            );
        }
        line(&mut out, "GPU memory", &memory);
    }
    match &gateway.configuration {
        Configuration::Current => {}
        Configuration::Outdated => {
            let _ = writeln!(
                out,
                "The inventory, a file of a model that embeds, a build or llama-swap changed \
                 since the gateway started, or another ai-ctl started it; run `ai-ctl down`, then \
                 `{}`, to apply it",
                up_command(status.hold.as_ref())
            );
        }
        Configuration::Unknown(reason) => {
            let _ = writeln!(
                out,
                "Cannot tell whether the gateway runs on what this ai-ctl gives from the \
                 inventory, the builds and llama-swap: {reason}"
            );
        }
    }
    render_leftovers(&mut out, &status.leftovers);
    out
}

/// What keeps the gateway stopped, which a `down --hold` interrupted before
/// its stop leaves beside a gateway that runs.
fn render_hold(out: &mut String, hold: Option<&Hold>) {
    if let Some(hold) = hold {
        line(
            out,
            "Hold",
            &format!(
                "{}; `ai-ctl up` refuses to start until `ai-ctl up --lift-hold` lifts it",
                hold.describe()
            ),
        );
    }
}

/// The document `status --json` prints, for scripts and clients: a field is
/// added, never renamed or removed without a version that says so.
pub fn render_status_json(status: &Status) -> Value {
    let gateway = status
        .gateway
        .as_ref()
        .map(|gateway| gateway_json(gateway, status.gpu.is_some()));
    let gpu = status
        .gpu
        .map(|gpu| json!({ "used_mib": gpu.used_mib, "usable_mib": gpu.usable_mib }));
    let leftovers: Vec<Value> = status
        .leftovers
        .iter()
        .map(
            |Leftover {
                 process,
                 other_gateway,
             }| {
                json!({
                    "pid": process.pid,
                    "name": process.name,
                    "mib": process.memory.map(|bytes| bytes >> 20),
                    "gateway_pid": other_gateway,
                })
            },
        )
        .collect();
    json!({
        "running": status.gateway.is_some(),
        "gateway": gateway,
        "gpu": gpu,
        "leftovers": leftovers,
        "hold": status.hold.as_ref().map(|hold| {
            json!({ "reason": hold.reason, "since": hold.since.to_string() })
        }),
    })
}

/// The running gateway in `status --json`. `pid` is llama-swap's, the
/// process that listens on `listen` once it has bound it; `status` does not
/// look at the socket, which a client checks from them before it sends the
/// key.
fn gateway_json(gateway: &Serving, gpu_read: bool) -> Value {
    let models: Option<Vec<Value>> = gateway.models.as_ref().map(|models| {
        models
            .iter()
            .map(|model| json!({ "id": model.id, "state": model.state, "loaded": model.loaded }))
            .collect()
    });
    let (state, reason) = match &gateway.configuration {
        Configuration::Current => ("current", None),
        Configuration::Outdated => ("outdated", None),
        Configuration::Unknown(reason) => ("unknown", Some(reason)),
    };
    // The sum of the sizes the driver told would read as the whole.
    let told = gpu_read && gateway.held.iter().all(|process| process.memory.is_some());
    json!({
        "pid": gateway.pid,
        "listen": gateway.listen.to_string(),
        "url": format!("http://{}", gateway.listen),
        "models": models,
        "configuration": { "state": state, "reason": reason },
        "gpu_mib": told.then(|| mib(&gateway.held)),
    })
}

/// The machine's RAM, after the gateway's part of `status`: what is
/// available, what the guard keeps and the models hold, then what is missing.
pub fn render_ram(ram: &Ram) -> String {
    let mut text = format!("{} MiB available", ram.available_mib);
    match ram.reserve {
        Reserve::Kept(reserve_mib) => {
            let _ = write!(text, ", {reserve_mib} MiB kept for the rest of the machine");
        }
        Reserve::Unset => text
            .push_str("; no model's start is checked, the inventory setting no `ram_reserve_mib`"),
        Reserve::Unknown => {}
    }
    for share in ram.models.iter().flatten() {
        let _ = write!(
            text,
            "; {} holds {} of the {} MiB it declares",
            share.model, share.held_mib, share.ram_mib
        );
    }
    let mut out = String::new();
    line(&mut out, "RAM", &text);
    if let Some(flaw) = ram.earlyoom.as_ref().and_then(Earlyoom::flaw) {
        let _ = writeln!(
            out,
            "earlyoom {flaw}: another program that fills the RAM would stall the machine; \
             `ai-ctl doctor` gives the commands"
        );
    }
    out
}

/// The `ram` object of `status --json`; `null` when it cannot be read.
pub fn ram_json(ram: Option<&Ram>) -> Value {
    let Some(ram) = ram else {
        return Value::Null;
    };
    let models = ram.models.as_ref().map(|models| {
        models
            .iter()
            .map(|share| {
                json!({
                    "id": share.model,
                    "ram_mib": share.ram_mib,
                    "held_mib": share.held_mib,
                })
            })
            .collect::<Vec<Value>>()
    });
    json!({
        "available_mib": ram.available_mib,
        "reserve_mib": match ram.reserve {
            Reserve::Kept(reserve_mib) => Some(reserve_mib),
            Reserve::Unset | Reserve::Unknown => None,
        },
        "models": models,
        "earlyoom": ram.earlyoom.as_ref().map(|earlyoom| match earlyoom {
            Earlyoom::Missing => "missing",
            Earlyoom::Stopped => "stopped",
            Earlyoom::WaitsForSwap => "waits_for_swap",
            Earlyoom::Acts(_) => "acts",
        }),
    })
}

/// The servers an earlier gateway left, with how to end them, then those
/// another gateway runs.
fn render_leftovers(out: &mut String, leftovers: &[Leftover]) {
    let left = abandoned(leftovers);
    if !left.is_empty() {
        let _ = writeln!(
            out,
            "Left by an earlier gateway: {}; `ai-ctl up` refuses to start until they \
             are gone, and ai-ctl never stops a backend itself: end them with `{}`",
            named(&left),
            kill_command(&left)
        );
    }
    if let Some(run) = run_by_another_gateway(leftovers) {
        let _ = writeln!(
            out,
            "Run by another gateway: {run}; `ai-ctl up` refuses to start until they are gone"
        );
    }
}

pub fn render_down(down: &Down) -> String {
    match down {
        Down::Stopped { pid, released } if mib(released) == 0 => {
            format!("Gateway stopped (PID {pid})\n")
        }
        Down::Stopped { pid, released } => format!(
            "Gateway stopped (PID {pid}); {} MiB of GPU memory released\n",
            mib(released)
        ),
        Down::NotRunning => "No gateway running\n".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::lifecycle::GpuMemory;
    use crate::application::ports::{Liveness, RunningModel};
    use crate::domain::earlyoom::Threshold;
    use crate::domain::gateway::Release;
    use crate::domain::machine::GpuProcess;

    fn listen() -> std::net::SocketAddr {
        "127.0.0.1:8080".parse().unwrap()
    }

    fn process(pid: u32, mib: Option<u64>) -> GpuProcess {
        GpuProcess {
            pid,
            name: "llama-server".into(),
            memory: mib.map(|mib| mib << 20),
        }
    }

    #[test]
    fn a_stopped_gateway_says_what_it_released() {
        assert_eq!(
            render_down(&Down::Stopped {
                pid: 4242,
                released: vec![process(5000, Some(21094)), process(6000, Some(906))],
            }),
            "Gateway stopped (PID 4242); 22000 MiB of GPU memory released\n"
        );
        assert_eq!(
            render_down(&Down::Stopped {
                pid: 4242,
                released: vec![process(5000, None)],
            }),
            "Gateway stopped (PID 4242)\n"
        );
        assert_eq!(render_down(&Down::NotRunning), "No gateway running\n");
    }

    #[test]
    fn status_gives_a_kill_only_for_what_no_gateway_runs() {
        let status = |leftovers| Status {
            gateway: None,
            gpu: None,
            leftovers,
            hold: None,
        };
        let run = Leftover {
            process: process(5000, Some(19876)),
            other_gateway: Some(7000),
        };
        let other = "Run by another gateway: PID 5000 (llama-server, 19876 MiB) under llama-swap \
                     PID 7000; `ai-ctl up` refuses to start until they are gone\n";
        assert_eq!(
            render_status(&status(vec![run.clone()])),
            format!("Gateway     stopped\n{other}")
        );
        let left = "Left by an earlier gateway: PID 6000 (llama-server); `ai-ctl up` refuses to \
                    start until they are gone, and ai-ctl never stops a backend itself: end them \
                    with `kill 6000`\n";
        assert_eq!(
            render_status(&status(vec![run.clone(), left_behind(6000, None)])),
            format!("Gateway     stopped\n{left}{other}")
        );
        let beside_a_gateway = Status {
            gateway: Some(serving(Some(vec![]), vec![])),
            ..status(vec![run.clone(), left_behind(6000, None)])
        };
        assert!(render_status(&beside_a_gateway).ends_with(&format!("{left}{other}")));
        assert_eq!(
            render_status_json(&status(vec![run]))["leftovers"],
            json!([
                { "pid": 5000, "name": "llama-server", "mib": 19876, "gateway_pid": 7000 }
            ])
        );
    }

    fn left_behind(pid: u32, mib: Option<u64>) -> Leftover {
        Leftover {
            process: process(pid, mib),
            other_gateway: None,
        }
    }

    fn hold() -> Hold {
        Hold {
            reason: "trial \u{1b}[31mof an engine".into(),
            since: crate::domain::timestamp::Timestamp::parse("2026-10-09T18:02:11Z").unwrap(),
        }
    }

    #[test]
    fn status_names_the_hold_whether_the_gateway_still_runs_or_not() {
        let line = "Hold        since 2026-10-09 18:02 UTC: trial \\u001B[31mof an engine; \
                    `ai-ctl up` refuses to start until `ai-ctl up --lift-hold` lifts it\n";
        let stopped = Status {
            gateway: None,
            gpu: None,
            leftovers: vec![],
            hold: Some(hold()),
        };
        assert_eq!(
            render_status(&stopped),
            format!("Gateway     stopped\n{line}")
        );
        let mut running = Status {
            gateway: Some(serving(Some(vec![]), vec![])),
            ..stopped
        };
        assert_eq!(
            render_status(&running),
            format!(
                "Gateway     running on http://127.0.0.1:8080 (PID 4242)\n{line}\
                 Models      none loaded\n"
            )
        );
        running.gateway.as_mut().unwrap().configuration = Configuration::Outdated;
        let outdated = render_status(&running);
        assert!(
            outdated.ends_with("run `ai-ctl down`, then `ai-ctl up --lift-hold`, to apply it\n"),
            "{outdated}"
        );
    }

    #[test]
    fn status_json_gives_the_hold_as_it_was_set_or_null() {
        let mut status = Status {
            gateway: None,
            gpu: None,
            leftovers: vec![],
            hold: Some(hold()),
        };
        assert_eq!(
            render_status_json(&status)["hold"],
            json!({ "reason": "trial \u{1b}[31mof an engine", "since": "2026-10-09T18:02:11Z" })
        );
        status.hold = None;
        let document = render_status_json(&status);
        assert_eq!(document.get("hold"), Some(&Value::Null));
    }

    #[test]
    fn a_started_gateway_names_its_address_its_models_and_its_log() {
        let up = Up::Started {
            pid: 4242,
            release: Release::parse("v263").unwrap(),
            listen: listen(),
            log: "/home/me/.local/state/ai-ctl/logs/gateway.log".into(),
            preload: vec!["qwen3.8-27b".into()],
        };
        assert_eq!(
            render_up(&up),
            "Gateway up on http://127.0.0.1:8080 (llama-swap v263, PID 4242)\n\
             Loading in the background: qwen3.8-27b\n\
             Log: /home/me/.local/state/ai-ctl/logs/gateway.log\n"
        );
        assert_eq!(
            render_up(&Up::Running {
                pid: 4242,
                listen: listen()
            }),
            "Gateway up already on http://127.0.0.1:8080 (PID 4242)\n"
        );
    }

    #[test]
    fn each_step_is_one_line() {
        let events = [
            Event::Forgotten {
                pid: 7,
                liveness: Liveness::Exited,
            },
            Event::Forgotten {
                pid: 7,
                liveness: Liveness::Reused(Some("/usr/bin/bash".into())),
            },
            Event::Forgotten {
                pid: 7,
                liveness: Liveness::Reused(None),
            },
            Event::Pulling {
                image: "ghcr.io/ggml-org/llama.cpp:server-cuda13".into(),
            },
            Event::Starting {
                release: Release::parse("v263").unwrap(),
                listen: listen(),
            },
            Event::Unloading,
            Event::Stopping { pid: 4242 },
            Event::Killing { pid: 4242 },
            Event::Releasing {
                processes: vec![process(5000, Some(21094)), process(6000, None)],
            },
            Event::Releasing {
                processes: vec![process(8000, None)],
            },
            Event::Warning("cannot remove /x".into()),
        ];
        let lines: Vec<String> = events.iter().map(render_event).collect();
        assert_eq!(
            lines,
            [
                "The gateway recorded with PID 7 has exited; record removed",
                "The gateway recorded with PID 7 is gone; PID 7 now runs /usr/bin/bash; record removed",
                "The gateway recorded with PID 7 is gone; PID 7 now runs another user's program; record removed",
                "Pulling ghcr.io/ggml-org/llama.cpp:server-cuda13; an image takes several minutes",
                "Starting llama-swap v263 on 127.0.0.1:8080",
                "Unloading the models",
                "Stopping llama-swap (PID 4242)",
                "llama-swap (PID 4242) outlived SIGTERM; sending SIGKILL",
                "Waiting for PID 5000, 6000 to release 21094 MiB of GPU memory",
                "Waiting for PID 8000 to end",
                "warning: cannot remove /x",
            ]
        );
    }

    fn serving(models: Option<Vec<RunningModel>>, held: Vec<GpuProcess>) -> Serving {
        Serving {
            pid: 4242,
            listen: listen(),
            models,
            configuration: Configuration::Current,
            held,
        }
    }

    const GPU: Option<GpuMemory> = Some(GpuMemory {
        used_mib: 19891,
        usable_mib: 24075,
    });

    #[test]
    fn a_running_gateway_shows_its_models_and_their_memory() {
        let status = Status {
            gateway: Some(serving(
                Some(vec![RunningModel {
                    id: "qwen3.6-35b-a3b".into(),
                    state: "ready".into(),
                    proxy: None,
                    loaded: None,
                }]),
                vec![process(5000, Some(19876))],
            )),
            gpu: GPU,
            leftovers: vec![],
            hold: None,
        };
        assert_eq!(
            render_status(&status),
            "Gateway     running on http://127.0.0.1:8080 (PID 4242)\n\
             Models      qwen3.6-35b-a3b (ready)\n\
             GPU memory  19891 of 24075 MiB in use, 19876 MiB by the gateway's models\n"
        );
    }

    #[test]
    fn a_gateway_without_models_or_an_api_says_what_it_knows() {
        let mut gateway = serving(Some(vec![]), vec![]);
        let status = Status {
            gateway: Some(gateway.clone()),
            gpu: None,
            leftovers: vec![],
            hold: None,
        };
        assert_eq!(
            render_status(&status),
            "Gateway     running on http://127.0.0.1:8080 (PID 4242)\n\
             Models      none loaded\n"
        );
        gateway.models = None;
        gateway.configuration = Configuration::Outdated;
        let status = Status {
            gateway: Some(gateway),
            gpu: None,
            leftovers: vec![],
            hold: None,
        };
        assert_eq!(
            render_status(&status),
            "Gateway     running on http://127.0.0.1:8080 (PID 4242)\n\
             The inventory, a file of a model that embeds, a build or llama-swap changed since \
             the gateway started, or another ai-ctl started it; run `ai-ctl down`, then \
             `ai-ctl up`, to apply it\n"
        );
        let mut gateway = serving(Some(vec![]), vec![]);
        gateway.configuration = Configuration::Unknown(
            "cannot size the models to the GPU's memory: cannot read the GPU: NVML: Unknown Error"
                .into(),
        );
        let status = Status {
            gateway: Some(gateway),
            gpu: None,
            leftovers: vec![],
            hold: None,
        };
        assert_eq!(
            render_status(&status),
            "Gateway     running on http://127.0.0.1:8080 (PID 4242)\n\
             Models      none loaded\n\
             Cannot tell whether the gateway runs on what this ai-ctl gives from the inventory, \
             the builds and llama-swap: cannot size the models to the GPU's memory: cannot read \
             the GPU: NVML: Unknown Error\n"
        );
    }

    #[test]
    fn a_stopped_gateway_shows_the_gpu_and_what_was_left_on_it() {
        let status = Status {
            gateway: None,
            gpu: GPU,
            leftovers: vec![left_behind(5000, Some(19876)), left_behind(6000, None)],
            hold: None,
        };
        assert_eq!(
            render_status(&status),
            "Gateway     stopped\n\
             GPU memory  19891 of 24075 MiB in use\n\
             Left by an earlier gateway: PID 5000 (llama-server, 19876 MiB), \
             PID 6000 (llama-server); `ai-ctl up` refuses to start until they are gone, \
             and ai-ctl never stops a backend itself: end them with `kill 5000 6000`\n"
        );
    }

    #[test]
    fn the_document_of_a_running_gateway_gives_what_a_client_reads() {
        let status = Status {
            gateway: Some(serving(
                Some(vec![RunningModel {
                    id: "qwen3.8-27b".into(),
                    state: "ready".into(),
                    proxy: None,
                    loaded: None,
                }]),
                vec![process(5000, Some(19876)), process(6000, Some(2001))],
            )),
            gpu: GPU,
            leftovers: vec![left_behind(991, Some(21000))],
            hold: None,
        };
        assert_eq!(
            render_status_json(&status),
            json!({
                "running": true,
                "gateway": {
                    "pid": 4242,
                    "listen": "127.0.0.1:8080",
                    "url": "http://127.0.0.1:8080",
                    "models": [{ "id": "qwen3.8-27b", "state": "ready", "loaded": null }],
                    "configuration": { "state": "current", "reason": null },
                    "gpu_mib": 21877,
                },
                "gpu": { "used_mib": 19891, "usable_mib": 24075 },
                "leftovers": [{ "pid": 991, "name": "llama-server", "mib": 21000, "gateway_pid": null }],
                "hold": null,
            })
        );
        // What a model's server says of its model.
        for loaded in [false, true] {
            let mut status = status.clone();
            let gateway = status.gateway.as_mut().unwrap();
            gateway.models.as_mut().unwrap()[0].loaded = Some(loaded);
            assert_eq!(
                render_status_json(&status)["gateway"]["models"][0]["loaded"],
                json!(loaded)
            );
        }
    }

    #[test]
    fn the_document_of_a_stopped_gateway_keeps_the_gpu_and_what_was_left_on_it() {
        let status = Status {
            gateway: None,
            gpu: GPU,
            leftovers: vec![left_behind(5000, Some(19876)), left_behind(6000, None)],
            hold: None,
        };
        assert_eq!(
            render_status_json(&status),
            json!({
                "running": false,
                "gateway": null,
                "gpu": { "used_mib": 19891, "usable_mib": 24075 },
                "leftovers": [
                    { "pid": 5000, "name": "llama-server", "mib": 19876, "gateway_pid": null },
                    { "pid": 6000, "name": "llama-server", "mib": null, "gateway_pid": null },
                ],
                "hold": null,
            })
        );
        let unread = Status {
            gateway: None,
            gpu: None,
            leftovers: vec![],
            hold: None,
        };
        assert_eq!(
            render_status_json(&unread),
            json!({ "running": false, "gateway": null, "gpu": null, "leftovers": [], "hold": null })
        );
    }

    /// The `gateway` object of a status holding `gateway`.
    fn gateway_document(gateway: Serving, gpu: Option<GpuMemory>) -> Value {
        render_status_json(&Status {
            gateway: Some(gateway),
            gpu,
            leftovers: vec![],
            hold: None,
        })["gateway"]
            .clone()
    }

    #[test]
    fn the_document_tells_no_model_loaded_from_an_api_that_did_not_answer() {
        let none_loaded = gateway_document(serving(Some(vec![]), vec![]), GPU);
        assert_eq!(none_loaded["models"], json!([]));
        let no_answer = gateway_document(serving(None, vec![]), GPU);
        assert_eq!(no_answer["models"], Value::Null);
    }

    #[test]
    fn the_document_gives_the_configurations_state_and_why_it_is_unknown() {
        let mut gateway = serving(Some(vec![]), vec![]);
        gateway.configuration = Configuration::Outdated;
        assert_eq!(
            gateway_document(gateway.clone(), GPU)["configuration"],
            json!({ "state": "outdated", "reason": null })
        );
        gateway.configuration = Configuration::Unknown("cannot read the GPU".into());
        assert_eq!(
            gateway_document(gateway, GPU)["configuration"],
            json!({ "state": "unknown", "reason": "cannot read the GPU" })
        );
    }

    #[test]
    fn the_gateways_memory_is_null_when_the_gpu_or_the_driver_does_not_tell() {
        let holding = |held| serving(Some(vec![]), held);
        assert_eq!(gateway_document(holding(vec![]), GPU)["gpu_mib"], json!(0));
        assert_eq!(
            gateway_document(holding(vec![]), None)["gpu_mib"],
            Value::Null
        );
        let untold = vec![process(5000, Some(19876)), process(6000, None)];
        assert_eq!(
            gateway_document(holding(untold), GPU)["gpu_mib"],
            Value::Null
        );
    }

    /// 40000 MiB available, `a` and `b` running, the machine protected.
    fn ram() -> Ram {
        use crate::domain::memory::Share;
        let share = |model: &str, ram_mib, held_mib| Share {
            model: model.into(),
            ram_mib,
            held_mib,
        };
        Ram {
            available_mib: 40000,
            reserve: Reserve::Kept(8192),
            models: Some(vec![share("a", 11801, 4600), share("b", 2000, 1900)]),
            earlyoom: Some(Earlyoom::Acts(Threshold::Percent(10.0))),
        }
    }

    #[test]
    fn the_ram_line_tells_what_is_kept_and_what_the_models_hold() {
        assert_eq!(
            render_ram(&ram()),
            "RAM         40000 MiB available, 8192 MiB kept for the rest of the machine; a holds \
             4600 of the 11801 MiB it declares; b holds 1900 of the 2000 MiB it declares\n"
        );
        let idle = Ram {
            models: Some(vec![]),
            ..ram()
        };
        let text = "RAM         40000 MiB available, 8192 MiB kept for the rest of the machine\n";
        assert_eq!(render_ram(&idle), text);
        let unread = Ram {
            models: None,
            reserve: Reserve::Unknown,
            earlyoom: None,
            ..ram()
        };
        assert_eq!(render_ram(&unread), "RAM         40000 MiB available\n");
    }

    #[test]
    fn a_missing_protection_of_the_ram_is_told() {
        let unguarded = Ram {
            models: Some(vec![]),
            reserve: Reserve::Unset,
            earlyoom: Some(Earlyoom::Missing),
            ..ram()
        };
        assert_eq!(
            render_ram(&unguarded),
            "RAM         40000 MiB available; no model's start is checked, the inventory setting \
             no `ram_reserve_mib`\n\
             earlyoom is not installed: another program that fills the RAM would stall the \
             machine; `ai-ctl doctor` gives the commands\n"
        );
    }

    #[test]
    fn the_rams_document_gives_each_figure_and_the_protections_state() {
        assert_eq!(
            ram_json(Some(&ram())),
            json!({
                "available_mib": 40000,
                "reserve_mib": 8192,
                "models": [
                    { "id": "a", "ram_mib": 11801, "held_mib": 4600 },
                    { "id": "b", "ram_mib": 2000, "held_mib": 1900 },
                ],
                "earlyoom": "acts",
            })
        );
        let state = |earlyoom| {
            ram_json(Some(&Ram {
                earlyoom,
                models: None,
                reserve: Reserve::Unset,
                ..ram()
            }))
        };
        assert_eq!(
            state(Some(Earlyoom::WaitsForSwap))["earlyoom"],
            json!("waits_for_swap")
        );
        assert_eq!(state(Some(Earlyoom::Stopped))["earlyoom"], json!("stopped"));
        assert_eq!(state(Some(Earlyoom::Missing))["earlyoom"], json!("missing"));
        assert_eq!(
            state(None),
            json!({ "available_mib": 40000, "reserve_mib": null, "models": null, "earlyoom": null })
        );
        assert_eq!(ram_json(None), Value::Null);
    }

    #[test]
    fn following_says_why_it_ended() {
        assert_eq!(render_log_end(LogEnd::Printed), None);
        assert_eq!(
            render_log_end(LogEnd::NoGateway),
            Some("No gateway running; nothing more to follow")
        );
        assert_eq!(render_log_end(LogEnd::Stopped), Some("The gateway stopped"));
        assert!(render_log_end(LogEnd::Replaced).is_some());
    }
}

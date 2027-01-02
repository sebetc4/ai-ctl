//! The gateway's lifecycle: `up` starts it on the configuration the
//! inventory gives, once the images its models run are in local storage;
//! `down` stops it, returning once the processes it ran have ended;
//! `status` and `logs` read it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};

use crate::domain::gateway::{
    BINARY, OLDEST, PINNED, Release, Sha256, SwapStanding, swap_standing,
};
use crate::domain::gateway_config::{CONTAINER_PREFIX, ModelEntry, llama_cpp_config_fault};
use crate::domain::inventory::{Inventory, check_id, is_pinned};
use crate::domain::machine::{Gpu, GpuProcess, Probed};
use crate::domain::recipe::LLAMA_CPP;
use crate::domain::text::escape_controls;

use super::gateway_config::{Configurator, Prepared};
use super::ports::{
    Containers, GatewayApi, GatewayProcess, GatewayRecord, GatewayStore, Hold, Liveness, PortCheck,
    ProcessTable, RamProtection, RunningModel, Signal, StartedGateway, found_gpu,
};

/// How often a starting or stopping gateway is checked.
const POLL: Duration = Duration::from_millis(100);
/// The first pause of a stop's checks, doubled up to `POLL`: llama-swap
/// ends a millisecond or two after SIGTERM once its models are unloaded.
const FIRST_STOP_POLL: Duration = Duration::from_millis(5);
/// llama-swap listens within a second; 30 s leaves room for a loaded
/// machine.
const START_WAIT: Duration = Duration::from_secs(30);
/// The most a health check waits to connect, and as much to read: a
/// refused port answers in a tenth of a millisecond and llama-swap's
/// `/health` in about a millisecond, so a slow check is one that will not
/// answer, and the deadline leaves room for the next.
const CHECK: Duration = Duration::from_millis(500);
/// llama-swap stops its models within 30 s of SIGTERM, then forces its own
/// exit 5 s later, which may leave a server it was starting.
const FORCED_EXIT: Duration = Duration::from_secs(35);
/// SIGKILL follows only a gateway that its own forced exit did not end.
const STOP_WAIT: Duration = Duration::from_secs(40);
/// What SIGKILL leaves the process to end.
const KILL_WAIT: Duration = Duration::from_secs(5);
/// The driver releases a process's memory as it exits: 30 s is for a
/// process still exiting.
const RELEASE_WAIT: Duration = Duration::from_secs(30);
/// How long the servers of a gateway that failed to start, or was forced to
/// end, are looked for: one may still be on its way to its scope, through the
/// guard and `systemd-run`.
const LATE_SERVER_WAIT: Duration = Duration::from_secs(1);
/// The lines of the log a failure quotes.
const TAIL: usize = 15;
/// What to do about another program on the gateway's address.
const ANOTHER_PROGRAM: &str = "stop it, or give the gateway another `listen` address in the \
     inventory. A program you do not know may have taken the API key from a client while the \
     gateway was down: change the key, as docs/security.md §3 says";
/// Why no command gives a way to end what another gateway runs.
const NO_OTHER_GATEWAY: &str = "ai-ctl stops no other gateway than its own";
/// The most of the log read at once.
const LOG_CHUNK: usize = 1 << 20;

/// A step of `up` or `down`, for the user to follow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The recorded gateway no longer runs; its record was removed.
    Forgotten {
        pid: u32,
        liveness: Liveness,
    },
    Pulling {
        image: String,
    },
    Starting {
        release: Release,
        listen: SocketAddr,
    },
    /// The hold is recorded; the stop follows.
    Held,
    /// Asking the gateway to stop its models.
    Unloading,
    /// SIGTERM sent to the gateway.
    Stopping {
        pid: u32,
    },
    /// The gateway outlived SIGTERM; SIGKILL follows.
    Killing {
        pid: u32,
    },
    /// Waiting for the gateway's processes to end.
    Releasing {
        processes: Vec<GpuProcess>,
    },
    /// Something went wrong that does not change the outcome.
    Warning(String),
}

/// What `up` found or did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Up {
    Started {
        pid: u32,
        release: Release,
        listen: SocketAddr,
        log: PathBuf,
        /// The models the gateway loads now that it runs.
        preload: Vec<String>,
    },
    /// The gateway ran already, on the same configuration.
    Running { pid: u32, listen: SocketAddr },
}

/// What `down` found or did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Down {
    Stopped {
        pid: u32,
        /// The processes the gateway ran, all gone now; those on a GPU that
        /// could not be read are left out.
        released: Vec<GpuProcess>,
    },
    NotRunning,
}

/// The GPU's memory, in MiB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GpuMemory {
    pub used_mib: u64,
    /// What processes can allocate: the total less what the driver reserves.
    pub usable_mib: u64,
}

/// Whether a running gateway runs on the configuration, address and
/// release `up` would start it with now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Configuration {
    Current,
    Outdated,
    /// They cannot be worked out, for this reason.
    Unknown(String),
}

/// The gateway `status` found running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Serving {
    pub pid: u32,
    pub listen: SocketAddr,
    /// The models it runs; `None` when its API did not answer.
    pub models: Option<Vec<RunningModel>>,
    pub configuration: Configuration,
    /// Its processes on the GPU; empty when the GPU cannot be read.
    pub held: Vec<GpuProcess>,
}

impl Serving {
    /// Where the gateway runs: `running on http://127.0.0.1:8080 (PID 1234)`.
    pub fn running_on(&self) -> String {
        format!("running on http://{} (PID {})", self.listen, self.pid)
    }
}

/// `models` for a message: `qwen3.8-27b (ready), …`, a model whose server
/// holds none sent to its log. Each caller words an empty list, or none,
/// its own way.
pub fn models_list(models: &[RunningModel]) -> String {
    models
        .iter()
        .map(|model| match model.loaded {
            Some(false) => format!(
                "{id} ({state}, holding no model: `ai-ctl logs {id}` says why)",
                id = model.id,
                state = model.state
            ),
            _ => format!("{} ({})", model.id, model.state),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A server that runs outside the recorded gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leftover {
    pub process: GpuProcess,
    /// The llama-swap that runs it, another gateway's, such as one with a
    /// state directory of its own; `None` once its gateway is gone.
    pub other_gateway: Option<u32>,
}

/// What `status` found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// `None` when no gateway runs.
    pub gateway: Option<Serving>,
    /// `None` when the GPU cannot be read.
    pub gpu: Option<GpuMemory>,
    /// The servers earlier gateways left and those another gateway runs, on
    /// the GPU or not.
    pub leftovers: Vec<Leftover>,
    /// What keeps the gateway stopped, if anything.
    pub hold: Option<Hold>,
}

/// What `doctor` reads of the gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspection {
    pub status: Status,
    /// A record whose process is gone: its PID, and what runs under it now.
    pub stale: Option<(u32, Liveness)>,
}

/// How printing the gateway's log ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogEnd {
    /// The log is printed, not followed.
    Printed,
    /// Nothing to follow: no gateway runs.
    NoGateway,
    /// The followed gateway stopped; its log is printed to the end.
    Stopped,
    /// A new log replaced the one followed.
    Replaced,
}

/// What `up` starts the gateway with.
struct Target {
    prepared: Prepared,
    /// The configuration file.
    config: String,
    release: Release,
    binary: PathBuf,
}

/// Whom the GPU's processes belong to.
#[derive(Default)]
struct Owners {
    /// The GPU's processes the running gateway holds; empty when none runs.
    gateway: BTreeSet<u32>,
    /// The GPU's processes that run in ai-ctl's containers.
    containers: BTreeSet<u32>,
    /// Those that run in another's, where a path is the container's own.
    other_containers: BTreeSet<u32>,
    /// Those another gateway runs, each with that gateway's PID.
    other_gateways: BTreeMap<u32, u32>,
}

impl Owners {
    /// `process`, which the running gateway does not hold.
    fn leftover(&self, process: &GpuProcess) -> Leftover {
        Leftover {
            process: process.clone(),
            other_gateway: self.other_gateways.get(&process.pid).copied(),
        }
    }
}

/// The reading of the gateway that `status` and `doctor` share: whether it
/// runs, what it serves and what the GPU holds. It changes nothing of the
/// gateway and never waits.
pub struct Inspector<'a> {
    pub configurator: Configurator<'a>,
    pub releases: &'a dyn GatewayStore,
    pub gateway: &'a dyn GatewayProcess,
    pub processes: &'a dyn ProcessTable,
    pub api: &'a dyn GatewayApi,
    pub containers: &'a dyn Containers,
}

/// The lifecycle use cases, with the ports they drive.
pub struct Lifecycle<'a> {
    pub configurator: Configurator<'a>,
    pub releases: &'a dyn GatewayStore,
    pub gateway: &'a dyn GatewayProcess,
    pub processes: &'a dyn ProcessTable,
    pub ports: &'a dyn PortCheck,
    pub api: &'a dyn GatewayApi,
    pub containers: &'a dyn Containers,
    /// Whether the user's systemd answers, which each native server's scope
    /// needs.
    pub protection: &'a dyn RamProtection,
    /// Waits between two checks of a starting or stopping gateway.
    pub pause: fn(Duration),
    /// The monotonic clock the waits are bounded by.
    pub now: fn() -> Instant,
}

impl Lifecycle<'_> {
    /// Starts the gateway as [`Self::start`] does, or refuses while a hold
    /// stands; with `lift_hold`, starts it whatever the hold, which goes only
    /// once the gateway answers.
    pub fn up(&self, lift_hold: bool, events: &mut dyn FnMut(Event)) -> Result<Up> {
        let _lock = self.gateway.lock("starting the gateway")?;
        if !lift_hold && let Some(hold) = self.gateway.hold()? {
            bail!(
                "the gateway is held stopped, {}; once it may run again, start it with \
                 `ai-ctl up --lift-hold`",
                hold.describe()
            );
        }
        let up = self.start(events)?;
        if lift_hold && let Err(err) = self.gateway.lift_hold() {
            events(Event::Warning(format!(
                "the gateway runs, but its hold cannot be lifted, and the next `ai-ctl up` will \
                 refuse to start ({err:#})"
            )));
        }
        Ok(up)
    }

    /// Starts the gateway, unless it runs already on the same configuration,
    /// address and release, and answers. A gateway that does not answer is
    /// stopped and its record removed; one that outlives the stop stays
    /// recorded.
    fn start(&self, events: &mut dyn FnMut(Event)) -> Result<Up> {
        let reading = self.configurator.gpu.gpu();
        let target = self.inspector().target(&reading)?;
        let listen = target.prepared.listen;
        for reason in &target.prepared.unidentified {
            events(Event::Warning(reason.clone()));
        }

        if let Some(record) = self.running(events)? {
            ensure!(
                self.inspector().is_current(&record, &target)?,
                "the gateway (PID {}) runs on another configuration, address or release \
                 than this ai-ctl gives from the inventory, the files of the models that embed, \
                 the builds and llama-swap; run `ai-ctl down`, then this `up` again",
                record.pid
            );
            // A start whose wait and stop both failed leaves its gateway
            // recorded, and so does an `up` interrupted while it waits.
            let cause = match self.api.healthy(listen, CHECK) {
                Ok(true) => {
                    return Ok(Up::Running {
                        pid: record.pid,
                        listen,
                    });
                }
                Ok(false) => String::new(),
                Err(err) => format!(" ({err:#})"),
            };
            bail!(
                "the gateway (PID {}) runs but does not answer on {listen}{cause}; run \
                 `ai-ctl down`, then this `up` again{}",
                record.pid,
                self.tail()
            );
        }

        ensure!(
            self.ports.is_free(listen)?,
            "{listen} is taken by another program; {ANOTHER_PROGRAM}"
        );
        let (servers, guarded) = self.inspector().servers(on_the_gpu(&reading), events);
        let owners = self.inspector().owners(&servers, &guarded, None, events);
        let leftovers = self.inspector().leftovers(&servers, &owners, events);
        if !leftovers.is_empty() {
            bail!("{}, then run this `up` again", refused_beside(&leftovers));
        }
        let prepared = &target.prepared;
        if prepared
            .config
            .models
            .iter()
            .any(ModelEntry::runs_in_a_scope)
        {
            self.user_systemd()?;
        }
        if let Some((fault, remedy)) = refused_llama_cpp_config(self.gateway, &prepared.inventory) {
            bail!("{fault}; {remedy}, then run this `up` again");
        }
        for warning in prepared.inventory.unread_flags() {
            events(Event::Warning(warning));
        }
        if target.release != PINNED.release {
            let (standing, remedy) = off_the_pin(target.release);
            events(Event::Warning(format!(
                "llama-swap {standing}; run `{remedy}`, then `ai-ctl down` and this `up` again"
            )));
        }
        for image in &prepared.images {
            if !is_pinned(image) {
                events(Event::Warning(format!(
                    "the image {image} is named by its tag, which its registry can move to other \
                     content; pin it in the inventory as {image}@sha256:<digest>"
                )));
            }
            if !self.containers.image_exists(image)? {
                events(Event::Pulling {
                    image: image.clone(),
                });
                self.containers.pull(image)?;
            }
        }

        events(Event::Starting {
            release: target.release,
            listen,
        });
        let files = target.prepared.config.files();
        let mut started = self
            .gateway
            .start(&target.binary, &target.config, &files, listen)?;
        self.wait_until_healthy(started.as_mut(), listen, events)?;
        Ok(Up::Started {
            pid: started.pid(),
            release: target.release,
            listen,
            log: self.gateway.log(),
            preload: target.prepared.config.preload,
        })
    }

    /// Fails unless the user's systemd answers: llama-swap takes `up`'s
    /// environment, and the guard finds that systemd through it.
    fn user_systemd(&self) -> Result<()> {
        let why = match self.protection.user_systemd() {
            Probed::Found(()) => return Ok(()),
            Probed::Missing => "systemctl not found".to_owned(),
            Probed::Failed(err) => err,
        };
        bail!(
            "the user's systemd does not answer ({why}); no model that runs natively could \
             start, each server running in a scope it makes: run this `up` from a login \
             session, where $XDG_RUNTIME_DIR is set"
        )
    }

    /// Stops the gateway: its models first, through its API, then the
    /// gateway itself, SIGTERM then SIGKILL; and returns once the processes
    /// it ran are gone. ai-ctl never stops a backend itself: one still there
    /// after that is an error naming it. `hold` is recorded before the stop,
    /// so that no client's `up` slips in between, nor after an interruption.
    pub fn down(&self, hold: Option<&Hold>, events: &mut dyn FnMut(Event)) -> Result<Down> {
        let _lock = self.gateway.lock("stopping the gateway")?;
        if let Some(hold) = hold {
            if let Some(standing) = self.gateway.hold()? {
                bail!(
                    "the gateway is held stopped already, {}; `ai-ctl down` stops what still \
                     runs under that hold, and `ai-ctl up --lift-hold` ends it by starting the \
                     gateway",
                    standing.describe()
                );
            }
            self.gateway.set_hold(hold)?;
            events(Event::Held);
        }
        let record = self.running(events)?;
        let reading = self.configurator.gpu.gpu();
        let Some(record) = record else {
            warn_unseen(&reading, events);
            let leftovers = self.inspector().stranded(&reading, events);
            let left = abandoned(&leftovers);
            if !left.is_empty() {
                events(Event::Warning(format!(
                    "processes an earlier gateway left still run: {}; {}",
                    named(&left),
                    how_to_end(&left)
                )));
            }
            if let Some(run) = run_by_another_gateway(&leftovers) {
                events(Event::Warning(format!(
                    "another gateway runs {run}; {NO_OTHER_GATEWAY}"
                )));
            }
            return Ok(Down::NotRunning);
        };
        let (servers, guarded) = self.inspector().servers(on_the_gpu(&reading), events);
        let owners = self
            .inspector()
            .owners(&servers, &guarded, Some(record.pid), events);
        let of_the_gateway = Waited {
            needs_the_gpu: !held(on_the_gpu(&reading), &owners).is_empty(),
            processes: held(&servers, &owners),
            seen: servers.iter().map(|server| server.pid).collect(),
        };

        events(Event::Unloading);
        if let Err(err) = self.api.unload_all(record.listen) {
            events(Event::Warning(format!(
                "cannot unload the models ({err:#}); stopping the gateway stops them"
            )));
        }
        events(Event::Stopping { pid: record.pid });
        let stopping = (self.now)();
        self.stop(
            record.pid,
            &mut || Ok(self.gateway.liveness(&record)? != Liveness::Running),
            events,
        )?;
        let ended = (self.now)();
        let forced = ended - stopping >= FORCED_EXIT;
        let late_servers = ended
            + if forced {
                LATE_SERVER_WAIT
            } else {
                Duration::ZERO
            };
        // The gateway is gone: a record left behind reads as no gateway to
        // the next command, so the wait for the GPU goes on.
        if let Err(err) = self.gateway.forget() {
            events(Event::Warning(format!(
                "the gateway stopped, but its record cannot be removed ({err:#})"
            )));
        }

        Ok(Down::Stopped {
            pid: record.pid,
            released: self.wait_for_release(of_the_gateway, late_servers, events)?,
        })
    }

    /// Whether the gateway runs, with what it serves, and what the GPU
    /// holds, observed without the lock, so that a `status` never stops an
    /// `up` or a `down`. A record whose process is gone is removed under the
    /// lock, and left to the ai-ctl that holds it.
    pub fn status(&self, events: &mut dyn FnMut(Event)) -> Result<Status> {
        let record = match self.gateway.record()? {
            Some(record) if self.gateway.liveness(&record)? != Liveness::Running => {
                match self
                    .gateway
                    .lock("removing the record of a gateway that stopped")
                {
                    // Read again under the lock: an `up` may have recorded
                    // another gateway since.
                    Ok(_lock) => self.running(events)?,
                    Err(err) => {
                        events(Event::Warning(format!(
                            "the gateway recorded with PID {} no longer runs; its record is \
                             left in place ({err:#})",
                            record.pid
                        )));
                        None
                    }
                }
            }
            record => record,
        };
        let reading = self.configurator.gpu.gpu();
        warn_unread(&reading, "the GPU's memory is left out", events);
        self.inspector().observe(record, &reading, events)
    }

    /// Copies the gateway's log to `out`; with `follow`, then copies what
    /// the running gateway adds to it, until it stops.
    pub fn log(&self, follow: bool, out: &mut dyn Write) -> Result<LogEnd> {
        let Some(mut offset) = self.copy_log(0, out)? else {
            bail!(
                "no gateway log at {}: the gateway has not run yet; start it with {}",
                self.gateway.log().display(),
                how_to_start(self.gateway)
            );
        };
        if !follow {
            return Ok(LogEnd::Printed);
        }
        let Some(record) = live_record(self.gateway)? else {
            return Ok(LogEnd::NoGateway);
        };
        loop {
            (self.pause)(POLL);
            // Read after the check, the log holds all the gateway wrote
            // before it stopped.
            let running = self.gateway.liveness(&record)? == Liveness::Running;
            let Some(copied) = self.copy_log(offset, out)? else {
                return Ok(LogEnd::Replaced);
            };
            offset += copied;
            if !running {
                return Ok(LogEnd::Stopped);
            }
        }
    }

    /// Copies to `out` the output of `model` the running gateway kept, then
    /// its live output, until the gateway ends the stream.
    pub fn model_log(&self, model: &str, out: &mut dyn Write) -> Result<()> {
        check_id("model", model)?;
        let Some(record) = live_record(self.gateway)? else {
            bail!(
                "no gateway runs, and a model's output is kept by the gateway while it runs; \
                 `ai-ctl logs` prints the gateway's log, which holds the output of every model \
                 since the last `ai-ctl up`"
            );
        };
        self.api.stream_log(record.listen, model, out)
    }

    /// Copies the log from `offset` to its end; how much it copied, or
    /// `None` when there is no log or another one replaced it.
    fn copy_log(&self, offset: u64, out: &mut dyn Write) -> Result<Option<u64>> {
        let mut copied = 0;
        loop {
            let Some(bytes) = self.gateway.read_log(offset + copied, LOG_CHUNK)? else {
                return Ok(None);
            };
            if bytes.is_empty() {
                return Ok(Some(copied));
            }
            out.write_all(&bytes)
                .and_then(|()| out.flush())
                .context("cannot write the log")?;
            copied += bytes.len() as u64;
        }
    }

    /// The recorded gateway when it runs; a record whose process is gone is
    /// removed, or left with a warning when it cannot be.
    fn running(&self, events: &mut dyn FnMut(Event)) -> Result<Option<GatewayRecord>> {
        let Some(record) = self.gateway.record()? else {
            return Ok(None);
        };
        match self.gateway.liveness(&record)? {
            Liveness::Running => Ok(Some(record)),
            liveness => {
                match self.gateway.forget() {
                    Ok(()) => events(Event::Forgotten {
                        pid: record.pid,
                        liveness,
                    }),
                    Err(err) => events(Event::Warning(format!(
                        "the gateway recorded with PID {} no longer runs, but its record cannot \
                         be removed ({err:#})",
                        record.pid
                    ))),
                }
                Ok(None)
            }
        }
    }

    /// Waits until each process of a stopped gateway has ended, those it
    /// started after `waited` was listed included, and returns them all; new
    /// ones are looked for until `late_servers` at least.
    fn wait_for_release(
        &self,
        waited: Waited,
        late_servers: Instant,
        events: &mut dyn FnMut(Event),
    ) -> Result<Vec<GpuProcess>> {
        let Waited {
            mut needs_the_gpu,
            mut processes,
            mut seen,
        } = waited;
        let inspector = self.inspector();
        let events = &mut without_repeats(events);
        announce(&processes, events);
        let deadline = (self.now)() + RELEASE_WAIT;
        let (reading, left) = loop {
            let reading = self.configurator.gpu.gpu();
            let guarded = self
                .processes
                .guarded()
                .context("cannot tell whether the gateway's servers have ended")?;
            let running = inspector.with_guarded(on_the_gpu(&reading), &guarded, events);
            let new: Vec<GpuProcess> = running
                .iter()
                .filter(|process| seen.insert(process.pid))
                .cloned()
                .collect();
            let new = abandoned(&inspector.started_by_a_gateway(&new, &guarded, events));
            announce(&new, events);
            needs_the_gpu |= new
                .iter()
                .any(|process| on_the_gpu(&reading).contains(process));
            processes.extend(new);
            let left: Vec<GpuProcess> = processes
                .iter()
                .filter(|process| {
                    guarded.contains(&process.pid) || running.iter().any(|on| on.pid == process.pid)
                })
                .cloned()
                .collect();
            let until = if left.is_empty() {
                late_servers
            } else {
                deadline
            };
            match self.time_left(until) {
                Some(time_left) => (self.pause)(POLL.min(time_left)),
                None => break (reading, left),
            }
        };
        if left.is_empty() && needs_the_gpu {
            found_gpu(&reading).context("cannot wait for the GPU's memory to be released")?;
        }
        warn_unseen(&reading, events);
        ensure!(
            left.is_empty(),
            "the gateway stopped, but its processes still run or hold GPU memory after {} s: {}; \
             {}",
            RELEASE_WAIT.as_secs(),
            named(&left),
            how_to_end(&left)
        );
        Ok(processes)
    }

    /// Polls the started gateway until it answers, from its own socket: an
    /// answer from another program on the address is not the gateway's. When
    /// it exits first, or never answers or cannot be checked and is stopped,
    /// its record goes and the error quotes its log; a gateway that outlives
    /// the stop stays recorded.
    fn wait_until_healthy(
        &self,
        started: &mut dyn StartedGateway,
        listen: SocketAddr,
        events: &mut dyn FnMut(Event),
    ) -> Result<()> {
        let mut last_error = None;
        let mut unknown = None;
        let mut owner_unknown = None;
        let mut another = false;
        let deadline = (self.now)() + START_WAIT;
        while let Some(time_left) = self.time_left(deadline) {
            match started.exited() {
                Ok(Some(status)) => {
                    self.forget(events);
                    bail!(
                        "llama-swap exited ({status}) before answering on {listen}{}{}{}",
                        another_answers(another),
                        self.left_by_the_start(events),
                        self.tail()
                    );
                }
                Ok(None) => {}
                Err(err) => {
                    unknown = Some(err);
                    break;
                }
            }
            match self.api.healthy(listen, time_left.min(CHECK)) {
                Ok(true) => match self.ports.listens(started.pid(), listen) {
                    Ok(true) => return Ok(()),
                    Ok(false) => another = true,
                    Err(err) => {
                        owner_unknown = Some(err);
                        break;
                    }
                },
                Ok(false) => {}
                Err(err) => last_error = Some(err),
            }
            if let Some(time_left) = self.time_left(deadline) {
                (self.pause)(POLL.min(time_left));
            }
        }
        let failure = match (unknown, owner_unknown) {
            (Some(err), _) => {
                format!("cannot tell whether llama-swap, started on {listen}, still runs ({err:#})")
            }
            (None, Some(err)) => format!(
                "cannot tell whether the answer on {listen} comes from the llama-swap ai-ctl \
                 started ({err:#})"
            ),
            (None, None) => {
                let cause =
                    last_error.map_or_else(String::new, |err| format!(" (last error: {err:#})"));
                format!(
                    "llama-swap did not answer on {listen} within {} s{cause}{}",
                    START_WAIT.as_secs(),
                    another_answers(another)
                )
            }
        };
        let pid = started.pid();
        let stopped = self
            .stop(pid, &mut || Ok(started.exited()?.is_some()), events)
            .or_else(|err| match started.exited() {
                Ok(Some(_)) => Ok(()),
                _ => Err(err),
            });
        let stopped = match stopped {
            Ok(()) => {
                self.forget(events);
                format!("stopped it{}", self.left_by_the_start(events))
            }
            Err(err) => format!("could not stop it: {err:#}; it stays recorded for `ai-ctl down`"),
        };
        bail!("{failure}; {stopped}{}", self.tail())
    }

    /// What the error of a start that failed says of the processes its gateway
    /// left; `up` starts beside none. A server may still be on its way to its
    /// scope when the gateway ends.
    fn left_by_the_start(&self, events: &mut dyn FnMut(Event)) -> String {
        let events = &mut without_repeats(events);
        let deadline = (self.now)() + LATE_SERVER_WAIT;
        let (reading, left) = loop {
            let reading = self.configurator.gpu.gpu();
            let left = abandoned(&self.inspector().stranded(&reading, events));
            match self.time_left(deadline).filter(|_| left.is_empty()) {
                Some(time_left) => (self.pause)(POLL.min(time_left)),
                None => break (reading, left),
            }
        };
        warn_unseen(&reading, events);
        if left.is_empty() {
            return String::new();
        }
        format!(
            "; processes it started still run: {}; {}",
            named(&left),
            how_to_end(&left)
        )
    }

    /// The time left until `deadline`; `None` once it has passed.
    fn time_left(&self, deadline: Instant) -> Option<Duration> {
        deadline
            .checked_duration_since((self.now)())
            .filter(|time_left| !time_left.is_zero())
    }

    /// Stops the gateway `pid`: SIGTERM, then SIGKILL when it outlives
    /// llama-swap's own shutdown; `gone` tells whether it has ended, checked
    /// at once after each signal, then after pauses that grow to `POLL`.
    fn stop(
        &self,
        pid: u32,
        gone: &mut dyn FnMut() -> Result<bool>,
        events: &mut dyn FnMut(Event),
    ) -> Result<()> {
        for (signal, wait) in [(Signal::Terminate, STOP_WAIT), (Signal::Kill, KILL_WAIT)] {
            if signal == Signal::Kill {
                events(Event::Killing { pid });
            }
            self.gateway.signal(pid, signal)?;
            let deadline = (self.now)() + wait;
            let mut poll = FIRST_STOP_POLL;
            loop {
                if gone()? {
                    return Ok(());
                }
                let Some(time_left) = self.time_left(deadline) else {
                    break;
                };
                (self.pause)(poll.min(time_left));
                poll = (poll * 2).min(POLL);
            }
        }
        bail!("PID {pid} still runs after SIGKILL")
    }

    /// Removes the record of a gateway that no longer runs; a failure is
    /// reported, since the error being raised matters more.
    fn forget(&self, events: &mut dyn FnMut(Event)) {
        if let Err(err) = self.gateway.forget() {
            events(Event::Warning(format!("{err:#}")));
        }
    }

    /// The end of the log, for an error message.
    fn tail(&self) -> String {
        let log = self.gateway.log();
        match self.gateway.log_tail(TAIL) {
            Ok(tail) if !tail.trim().is_empty() => {
                format!(
                    "; the last lines of {}:\n{}",
                    log.display(),
                    tail.trim_end()
                )
            }
            Ok(_) => format!("; {} is empty", log.display()),
            Err(err) => format!("; cannot read {}: {err:#}", log.display()),
        }
    }

    /// The inspection on the lifecycle's ports.
    fn inspector(&self) -> Inspector<'_> {
        Inspector {
            configurator: self.configurator,
            releases: self.releases,
            gateway: self.gateway,
            processes: self.processes,
            api: self.api,
            containers: self.containers,
        }
    }
}

impl Inspector<'_> {
    /// What `status` reports, on a reading of the GPU the caller has taken
    /// and reports itself, and without the lock: a stale record is
    /// reported, not removed.
    pub fn inspect(
        &self,
        reading: &Probed<Gpu>,
        events: &mut dyn FnMut(Event),
    ) -> Result<Inspection> {
        let (record, stale) = match self.gateway.record()? {
            Some(record) => match self.gateway.liveness(&record)? {
                Liveness::Running => (Some(record), None),
                liveness => (None, Some((record.pid, liveness))),
            },
            None => (None, None),
        };
        Ok(Inspection {
            status: self.observe(record, reading, events)?,
            stale,
        })
    }

    /// The gateway of `record`, running, with what it serves, and what the
    /// GPU of `reading` holds.
    fn observe(
        &self,
        record: Option<GatewayRecord>,
        reading: &Probed<Gpu>,
        events: &mut dyn FnMut(Event),
    ) -> Result<Status> {
        let hold = self.gateway.hold()?;
        let gpu = reading.found();
        let (servers, guarded) = self.servers(on_the_gpu(reading), events);
        // An `up` this reading does not wait for may have recorded its
        // gateway since, whose servers are then no leftovers.
        let record = record.or_else(|| {
            live_record(self.gateway).unwrap_or_else(|err| {
                events(Event::Warning(format!(
                    "cannot tell whether a gateway started meanwhile ({err:#}); the processes \
                     said to be left may be its own"
                )));
                None
            })
        });
        let gateway = record.as_ref().map(|record| record.pid);
        let owners = self.owners(&servers, &guarded, gateway, events);
        let held = held(on_the_gpu(reading), &owners);
        let leftovers = self.leftovers(&servers, &owners, events);
        let gateway = record.map(|record| {
            let models = self
                .api
                .running(record.listen)
                .map_err(|err| {
                    events(Event::Warning(format!(
                        "cannot list the gateway's models ({err:#})"
                    )));
                })
                .ok()
                .map(|models| self.with_loaded(models, events));
            let configuration = match self
                .target(reading)
                .and_then(|target| self.is_current(&record, &target))
            {
                Ok(true) => Configuration::Current,
                Ok(false) => Configuration::Outdated,
                Err(err) => Configuration::Unknown(format!("{err:#}")),
            };
            Serving {
                pid: record.pid,
                listen: record.listen,
                models,
                configuration,
                held,
            }
        });
        Ok(Status {
            gateway,
            gpu: gpu.map(|gpu| GpuMemory {
                used_mib: gpu.memory_used >> 20,
                usable_mib: gpu.usable_mib(),
            }),
            leftovers,
            hold,
        })
    }

    /// `models`, each ready one with what its server says of its model: a
    /// server can answer ready and hold none, as Basalt does once it
    /// refused to load it, which llama-swap takes for ready.
    fn with_loaded(
        &self,
        mut models: Vec<RunningModel>,
        events: &mut dyn FnMut(Event),
    ) -> Vec<RunningModel> {
        for model in &mut models {
            let Some(server) = model.proxy.filter(|_| model.state == "ready") else {
                continue;
            };
            model.loaded = self.api.model_loaded(server).unwrap_or_else(|err| {
                events(Event::Warning(format!(
                    "cannot tell whether {} holds its model ({err:#})",
                    model.id
                )));
                None
            });
        }
        models
    }

    /// What `up` would start the gateway with now, on the GPU of `reading`.
    fn target(&self, reading: &Probed<Gpu>) -> Result<Target> {
        let prepared = self.configurator.prepare_on(reading)?;
        let release = self
            .releases
            .current()?
            .ok_or_else(|| anyhow!("llama-swap is not installed; run `ai-ctl gateway install`"))?;
        ensure!(
            release >= OLDEST,
            "llama-swap {release} cannot read the configuration this ai-ctl writes, which needs \
             {OLDEST} or later; run `ai-ctl gateway install`"
        );
        // A release runs only once an ai-ctl checked it against the digest
        // it pins for it: an older ai-ctl's `--version` installed one against
        // its release's own checksums or a digest the user gave, and
        // recorded nothing. Only the pinned release's record can be checked
        // here; another one's was written by an ai-ctl that pins it.
        let record = self.releases.digest(release)?;
        if release == PINNED.release {
            ensure!(
                record == Some(Sha256::parse(PINNED.sha256)?),
                "llama-swap {release} was never checked against the digest this ai-ctl pins for \
                 it; run `ai-ctl gateway install`"
            );
        } else {
            ensure!(
                record.is_some(),
                "llama-swap {release} was never checked against a digest an ai-ctl pins for it; \
                 run `ai-ctl gateway install`"
            );
        }
        Ok(Target {
            config: prepared.config.to_yaml(),
            prepared,
            release,
            binary: self.releases.binary(release),
        })
    }

    /// Whether the gateway of `record` runs on `target`, from the binary as
    /// it is now: `gateway install` replaces a release's binary when it
    /// checks it again, and the kernel then names the one a gateway still
    /// runs `<path> (deleted)`.
    fn is_current(&self, record: &GatewayRecord, target: &Target) -> Result<bool> {
        let replaced = self.processes.program(record.pid)?.is_some_and(|program| {
            program
                .as_os_str()
                .as_encoded_bytes()
                .ends_with(b" (deleted)")
        });
        Ok(record.binary == target.binary
            && !replaced
            && record.listen == target.prepared.listen
            && self.gateway.config()?.as_deref() == Some(target.config.as_str()))
    }

    /// The processes `on_the_gpu`, then the servers of a build that the
    /// guard started and that are not among them; with the servers the guard
    /// started.
    fn servers(
        &self,
        on_the_gpu: &[GpuProcess],
        events: &mut dyn FnMut(Event),
    ) -> (Vec<GpuProcess>, Vec<u32>) {
        let guarded = self.guarded(events);
        (self.with_guarded(on_the_gpu, &guarded, events), guarded)
    }

    /// The servers the guard started; none, with a warning, when they cannot
    /// be listed.
    fn guarded(&self, events: &mut dyn FnMut(Event)) -> Vec<u32> {
        self.processes.guarded().unwrap_or_else(|err| {
            events(Event::Warning(format!(
                "cannot list the servers the guard started ({err:#}); one left on the CPU is not \
                 seen"
            )));
            Vec::new()
        })
    }

    /// The processes that only a gateway starts, on the GPU of `reading` or
    /// not, while none runs. A server of a build that the user runs by hand
    /// is none of them: `up` starts beside none, and no stop waits for it.
    fn stranded(&self, reading: &Probed<Gpu>, events: &mut dyn FnMut(Event)) -> Vec<Leftover> {
        let (running, guarded) = self.servers(on_the_gpu(reading), events);
        self.started_by_a_gateway(&running, &guarded, events)
    }

    /// Those of `processes` that the guard started, as `guarded` lists them,
    /// or that run in ai-ctl's containers.
    fn started_by_a_gateway(
        &self,
        processes: &[GpuProcess],
        guarded: &[u32],
        events: &mut dyn FnMut(Event),
    ) -> Vec<Leftover> {
        let owners = self.owners(processes, guarded, None, events);
        processes
            .iter()
            .filter(|process| {
                guarded.contains(&process.pid) || owners.containers.contains(&process.pid)
            })
            .map(|process| owners.leftover(process))
            .collect()
    }

    /// [`Self::servers`], the guard's as `guarded` lists them.
    fn with_guarded(
        &self,
        on_the_gpu: &[GpuProcess],
        guarded: &[u32],
        events: &mut dyn FnMut(Event),
    ) -> Vec<GpuProcess> {
        let mut servers = on_the_gpu.to_vec();
        for &pid in guarded {
            if servers.iter().any(|server| server.pid == pid) {
                continue;
            }
            if let Some(name) = self
                .program_of_a_build(pid, events)
                .as_deref()
                .and_then(Path::file_name)
            {
                servers.push(GpuProcess {
                    pid,
                    // Whoever runs the process chooses its name.
                    name: escape_controls(&name.to_string_lossy()),
                    memory: None,
                });
            }
        }
        servers
    }

    /// The program of the process `pid` when it lies in the build store.
    fn program_of_a_build(&self, pid: u32, events: &mut dyn FnMut(Event)) -> Option<PathBuf> {
        self.program(pid, events)
            .filter(|program| self.configurator.builds.contains(program))
    }

    /// The program of the process `pid`; none, with a warning, when it cannot
    /// be read.
    fn program(&self, pid: u32, events: &mut dyn FnMut(Event)) -> Option<PathBuf> {
        self.processes.program(pid).unwrap_or_else(|err| {
            events(Event::Warning(format!(
                "cannot read the program of PID {pid} ({err:#}); leaving it out"
            )));
            None
        })
    }

    /// Which of `processes` the gateway `gateway` holds — its descendants, and
    /// the processes of ai-ctl's containers, which run under conmon —, which
    /// another gateway runs, a llama-swap ai-ctl installed being among their
    /// parents, outside any container, where a path is the container's own, and
    /// which run in ai-ctl's containers. Each process is placed by walking up
    /// its parents; podman is asked only when one may run in a container, which
    /// none of `guarded` does, whatever its parents: only the user's systemd
    /// makes the scope the guard starts a server in. What cannot be read is
    /// left out, with a warning.
    fn owners(
        &self,
        processes: &[GpuProcess],
        guarded: &[u32],
        gateway: Option<u32>,
        events: &mut dyn FnMut(Event),
    ) -> Owners {
        let mut owners = Owners::default();
        let mut roots: Option<Vec<u32>> = None;
        for process in processes {
            let chain = self.ancestry(process.pid, events);
            let reaches = |pids: &[u32]| chain.iter().any(|(pid, _)| pids.contains(pid));
            if gateway.is_some_and(|gateway| reaches(&[gateway])) {
                owners.gateway.insert(process.pid);
                continue;
            }
            let candidate = !guarded.contains(&process.pid)
                && (chain
                    .iter()
                    .any(|(_, name)| name.as_deref() == Some("conmon"))
                    || self.in_container(process.pid, events));
            if !candidate {
                let other_gateway = chain.iter().find(|(pid, name)| {
                    name.as_deref() == Some(BINARY)
                        && self
                            .program(*pid, events)
                            .is_some_and(|program| self.releases.contains(&program))
                });
                if let Some((other_gateway, _)) = other_gateway {
                    owners.other_gateways.insert(process.pid, *other_gateway);
                }
                continue;
            }
            let roots = roots.get_or_insert_with(|| {
                self.containers
                    .pids(CONTAINER_PREFIX)
                    .unwrap_or_else(|err| {
                        events(Event::Warning(format!(
                            "cannot list ai-ctl's containers ({err:#}); leaving their processes out"
                        )));
                        Vec::new()
                    })
            });
            if reaches(roots) {
                owners.containers.insert(process.pid);
                if gateway.is_some() {
                    owners.gateway.insert(process.pid);
                }
            } else {
                owners.other_containers.insert(process.pid);
            }
        }
        owners
    }

    /// The process `pid` and its ancestors below PID 1, each with its
    /// program name when it can be read. A process whose parent cannot be
    /// read ends the walk, with a warning when it is not gone, and so does a
    /// PID met twice.
    fn ancestry(&self, pid: u32, events: &mut dyn FnMut(Event)) -> Vec<(u32, Option<String>)> {
        let mut chain: Vec<(u32, Option<String>)> = Vec::new();
        let mut current = pid;
        while current > 1 && !chain.iter().any(|(seen, _)| *seen == current) {
            match self.processes.stat(current) {
                Ok(Some(stat)) => {
                    chain.push((current, Some(stat.name)));
                    current = stat.parent;
                }
                Ok(None) => {
                    chain.push((current, None));
                    break;
                }
                Err(err) => {
                    chain.push((current, None));
                    events(Event::Warning(format!(
                        "cannot read the parent of PID {current} ({err:#}); leaving the \
                         processes above it out"
                    )));
                    break;
                }
            }
        }
        chain
    }

    /// Whether the process `pid` runs in a podman container; `false`, with a
    /// warning, when its cgroup cannot be read.
    fn in_container(&self, pid: u32, events: &mut dyn FnMut(Event)) -> bool {
        self.processes.in_container(pid).unwrap_or_else(|err| {
            events(Event::Warning(format!(
                "cannot read the cgroup of PID {pid} ({err:#}); leaving it out of ai-ctl's \
                 containers"
            )));
            false
        })
    }

    /// Those of `processes` that a gateway left behind or that another one runs:
    /// the programs of the build store the running gateway does not own, and,
    /// while no gateway runs, the processes of ai-ctl's containers.
    fn leftovers(
        &self,
        processes: &[GpuProcess],
        owners: &Owners,
        events: &mut dyn FnMut(Event),
    ) -> Vec<Leftover> {
        processes
            .iter()
            .filter(|process| {
                !owners.gateway.contains(&process.pid)
                    && !owners.other_containers.contains(&process.pid)
                    && (owners.containers.contains(&process.pid)
                        || self.program_of_a_build(process.pid, events).is_some())
            })
            .map(|process| owners.leftover(process))
            .collect()
    }
}

/// The recorded gateway when it runs; a record whose process is gone is
/// left as it is.
pub fn live_record(gateway: &dyn GatewayProcess) -> Result<Option<GatewayRecord>> {
    Ok(match gateway.record()? {
        Some(record) if gateway.liveness(&record)? == Liveness::Running => Some(record),
        _ => None,
    })
}

/// The command that starts the gateway while `hold` stands, if any, for a
/// reader told of that hold.
pub fn up_command(hold: Option<&Hold>) -> &'static str {
    match hold {
        Some(_) => "ai-ctl up --lift-hold",
        None => "ai-ctl up",
    }
}

/// How to start the gateway, for a message that tells no hold: the command,
/// with the hold that must end first when one stands, or why it cannot be
/// read, which `up` refuses to start on too.
pub fn how_to_start(gateway: &dyn GatewayProcess) -> String {
    let held = match gateway.hold() {
        Ok(None) => return "`ai-ctl up`".to_owned(),
        Ok(Some(hold)) => hold.describe(),
        Err(err) => format!("{err:#}"),
    };
    format!("`ai-ctl up --lift-hold` once its hold may end ({held})")
}

/// The command that installs the llama-swap release this ai-ctl pins.
pub const SWAP_REMEDY: &str = "ai-ctl gateway install";

/// How `release`, another than the pinned one, stands against it, and the
/// command that sets it right: what `doctor` reports of a current release
/// an ai-ctl checked, and what `up` warns of before it starts it.
pub fn off_the_pin(release: Release) -> (String, String) {
    let pinned = PINNED.release;
    match swap_standing(release) {
        SwapStanding::Ahead => (
            format!(
                "{release} is current, ahead of {pinned}, the release this ai-ctl pins and was \
                 tested with"
            ),
            format!("{SWAP_REMEDY}   # back to {pinned}; or run an ai-ctl that pins {release}"),
        ),
        _ => (
            format!("{release} is current, behind {pinned}, the release this ai-ctl pins"),
            SWAP_REMEDY.to_owned(),
        ),
    }
}

/// Why no gateway starts on `inventory` and what to do about it, while a
/// model runs on a native build of llama.cpp and a configuration file of
/// llama.cpp's own exists where the gateway's servers look for them. A
/// server in a container reads the image's files, not the machine's.
pub fn refused_llama_cpp_config(
    gateway: &dyn GatewayProcess,
    inventory: &Inventory,
) -> Option<(String, String)> {
    if inventory.models_on(LLAMA_CPP.project).is_empty() {
        return None;
    }
    llama_cpp_config_fault(&gateway.llama_cpp_config_files())
}

/// Warns, the warning opening with `consequence`, when `reading` holds no
/// GPU.
fn warn_unread(reading: &Probed<Gpu>, consequence: &str, events: &mut dyn FnMut(Event)) {
    if let Err(err) = found_gpu(reading) {
        events(Event::Warning(format!("{consequence}: {err:#}")));
    }
}

/// Warns, when `reading` holds no GPU, of what a gateway may have left and
/// the guard does not list.
fn warn_unseen(reading: &Probed<Gpu>, events: &mut dyn FnMut(Event)) {
    warn_unread(reading, "a container left on the GPU is not seen", events);
}

/// `events`, each given once: a loop that looks again meets the same warnings.
fn without_repeats(events: &mut dyn FnMut(Event)) -> impl FnMut(Event) {
    let mut given = Vec::new();
    move |event| {
        if !given.contains(&event) {
            given.push(event.clone());
            events(event);
        }
    }
}

/// What a failed start adds when another program answered on the address
/// while llama-swap did not.
fn another_answers(another: bool) -> String {
    if another {
        format!(", where another program answers: {ANOTHER_PROGRAM}")
    } else {
        String::new()
    }
}

/// The processes `down` waits for.
struct Waited {
    processes: Vec<GpuProcess>,
    /// Whether one of them is on the GPU, which must then be read.
    needs_the_gpu: bool,
    /// The processes listed while the gateway ran, its own or not: another
    /// server that runs once it has stopped is one it started since.
    seen: BTreeSet<u32>,
}

/// Says that `down` waits for `processes`, unless there is none.
fn announce(processes: &[GpuProcess], events: &mut dyn FnMut(Event)) {
    if !processes.is_empty() {
        events(Event::Releasing {
            processes: processes.to_vec(),
        });
    }
}

/// The processes on the GPU of `reading`, none when it was not read.
fn on_the_gpu(reading: &Probed<Gpu>) -> &[GpuProcess] {
    reading.found().map_or(&[], |gpu| &gpu.processes)
}

/// Those of `processes` that `owners` gives the gateway.
fn held(processes: &[GpuProcess], owners: &Owners) -> Vec<GpuProcess> {
    processes
        .iter()
        .filter(|process| owners.gateway.contains(&process.pid))
        .cloned()
        .collect()
}

/// The GPU memory `processes` hold, in MiB, as far as the driver reports it.
pub fn mib(processes: &[GpuProcess]) -> u64 {
    processes
        .iter()
        .filter_map(|process| process.memory)
        .sum::<u64>()
        >> 20
}

/// `processes` named for a message, `PID 5000 (llama-server, 21094 MiB), …`,
/// with the memory each holds when the driver reports it.
pub fn named(processes: &[GpuProcess]) -> String {
    processes
        .iter()
        .map(|process| match process.memory {
            Some(bytes) => format!(
                "PID {} ({}, {} MiB)",
                process.pid,
                process.name,
                bytes >> 20
            ),
            None => format!("PID {} ({})", process.pid, process.name),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Why `up` starts nothing beside `leftovers`, and what ends each.
fn refused_beside(leftovers: &[Leftover]) -> String {
    const CONSEQUENCE: &str = "a model started now would not find the memory the inventory gives \
         it, or its port";
    const WAIT: &str = "wait until the other gateway stops";
    let left = abandoned(leftovers);
    let left_running = format!(
        "processes an earlier gateway left still run, and hold {} MiB of the GPU's memory: {}",
        mib(&left),
        named(&left)
    );
    match run_by_another_gateway(leftovers) {
        None => format!("{left_running}; {CONSEQUENCE}, and {}", how_to_end(&left)),
        Some(run) if left.is_empty() => {
            format!("another gateway runs {run}; {CONSEQUENCE}, and {NO_OTHER_GATEWAY}: {WAIT}")
        }
        Some(run) => format!(
            "{left_running}; another gateway runs {run}; {CONSEQUENCE}, and {}, and {WAIT}",
            how_to_end(&left)
        ),
    }
}

/// What the user does about `processes`, which outlived their gateway.
fn how_to_end(processes: &[GpuProcess]) -> String {
    format!(
        "ai-ctl never stops a backend itself: end them with `{}`",
        kill_command(processes)
    )
}

/// Those of `leftovers` whose gateway is gone.
pub fn abandoned(leftovers: &[Leftover]) -> Vec<GpuProcess> {
    leftovers
        .iter()
        .filter(|leftover| leftover.other_gateway.is_none())
        .map(|leftover| leftover.process.clone())
        .collect()
}

/// Those of `leftovers` another gateway runs, each with that gateway,
/// `PID 5000 (llama-server, 21094 MiB) under llama-swap PID 7000, …`; `None`
/// when there is none.
pub fn run_by_another_gateway(leftovers: &[Leftover]) -> Option<String> {
    let mut by_gateway: BTreeMap<u32, Vec<GpuProcess>> = BTreeMap::new();
    for leftover in leftovers {
        if let Some(gateway) = leftover.other_gateway {
            by_gateway
                .entry(gateway)
                .or_default()
                .push(leftover.process.clone());
        }
    }
    let run: Vec<String> = by_gateway
        .iter()
        .map(|(gateway, processes)| format!("{} under llama-swap PID {gateway}", named(processes)))
        .collect();
    (!run.is_empty()).then(|| run.join(", "))
}

/// The command that ends `processes`, `kill 5000 6000`, which ai-ctl never
/// runs itself.
pub fn kill_command(processes: &[GpuProcess]) -> String {
    let pids: Vec<String> = processes
        .iter()
        .map(|process| process.pid.to_string())
        .collect();
    format!("kill {}", pids.join(" "))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;
    use crate::application::fakes::{
        ClosedPipe, FakeApi, FakeBuilds, FakeContainers, FakeDigests, FakeGateway, FakeInventory,
        FakePorts, FakeProcesses, FakeProtection, FakeReleases, Logged, OTHER_DIGEST, SWAP_BINARY,
        ScriptedGpu, UNIDENTIFIED, UnreadableFiles, advance, broken_pipe, embedding_model, gpu,
        gpu_running, hold, inventory, inventory_parts, listen, now, on_basalt, record,
    };
    use crate::application::ports::GpuProbe;
    use crate::domain::build::{Build, BuildId};
    use crate::domain::inventory::{
        AudiocppFields, Backend, BackendKind, BackendSource, FlagValue, Inventory, Model,
    };

    struct World {
        inventory: FakeInventory,
        builds: FakeBuilds,
        gpu: ScriptedGpu,
        releases: FakeReleases,
        gateway: FakeGateway,
        processes: FakeProcesses,
        ports: FakePorts,
        api: FakeApi,
        containers: FakeContainers,
        protection: FakeProtection,
    }

    impl World {
        fn new() -> Self {
            Self {
                inventory: FakeInventory(Ok(Some(inventory("/models")))),
                builds: FakeBuilds::current_b11538(),
                gpu: ScriptedGpu::new(vec![Probed::Found(gpu())]),
                releases: FakeReleases::current("v287"),
                gateway: FakeGateway::default(),
                processes: FakeProcesses::default(),
                ports: FakePorts::default(),
                api: FakeApi::answering_after(2),
                containers: FakeContainers::default(),
                protection: FakeProtection::healthy(),
            }
        }

        fn lifecycle(&self) -> Lifecycle<'_> {
            Lifecycle {
                configurator: Configurator {
                    inventory: &self.inventory,
                    builds: &self.builds,
                    gpu: &self.gpu,
                    digests: &FakeDigests,
                    server_files: crate::application::fakes::server_files(),
                },
                releases: &self.releases,
                gateway: &self.gateway,
                processes: &self.processes,
                ports: &self.ports,
                api: &self.api,
                containers: &self.containers,
                protection: &self.protection,
                pause: advance,
                now,
            }
        }

        fn up(&self) -> (Result<Up>, Vec<Event>) {
            let mut events = Vec::new();
            let result = self.lifecycle().up(false, &mut |event| events.push(event));
            (result, events)
        }

        fn up_lifting_the_hold(&self) -> (Result<Up>, Vec<Event>) {
            let mut events = Vec::new();
            let result = self.lifecycle().up(true, &mut |event| events.push(event));
            (result, events)
        }

        fn down(&self) -> (Result<Down>, Vec<Event>) {
            let mut events = Vec::new();
            let result = self.lifecycle().down(None, &mut |event| events.push(event));
            (result, events)
        }

        fn down_holding(&self, hold: &Hold) -> (Result<Down>, Vec<Event>) {
            let mut events = Vec::new();
            let result = self
                .lifecycle()
                .down(Some(hold), &mut |event| events.push(event));
            (result, events)
        }

        fn status(&self) -> (Result<Status>, Vec<Event>) {
            let mut events = Vec::new();
            let result = self.lifecycle().status(&mut |event| events.push(event));
            (result, events)
        }

        /// What `log` printed, and how it ended.
        fn log(&self, follow: bool) -> (Result<LogEnd>, String) {
            let mut out = Vec::new();
            let result = self.lifecycle().log(follow, &mut out);
            (result, String::from_utf8(out).unwrap())
        }

        /// The configuration `up` writes.
        fn config(&self) -> String {
            Configurator {
                inventory: &self.inventory,
                builds: &self.builds,
                gpu: &self.gpu,
                digests: &FakeDigests,
                server_files: crate::application::fakes::server_files(),
            }
            .generate()
            .unwrap()
            .to_yaml()
        }
    }

    fn release() -> Release {
        Release::parse("v287").unwrap()
    }

    fn message<T: std::fmt::Debug>(result: Result<T>) -> String {
        format!("{:#}", result.unwrap_err())
    }

    #[test]
    fn up_starts_the_gateway_and_returns_once_it_answers() {
        let world = World::new();
        let (result, events) = world.up();
        assert_eq!(
            result.unwrap(),
            Up::Started {
                pid: 4242,
                release: release(),
                listen: listen(),
                log: "/state/logs/gateway.log".into(),
                preload: vec!["qwen3.8-27b".into()],
            }
        );
        assert_eq!(
            events,
            [Event::Starting {
                release: release(),
                listen: listen(),
            }]
        );
        assert_eq!(world.api.calls.get(), 3);
        assert_eq!(
            world.gateway.config.borrow().as_deref(),
            Some(world.config().as_str())
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(4242)));
    }

    #[test]
    fn up_writes_the_files_its_models_read() {
        let mut world = World::new();
        let mut parts = inventory_parts("/models");
        parts.backends.push(Backend {
            id: "audio-native".into(),
            kind: BackendKind::AudiocppServer,
            source: BackendSource::Build("audio.cpp".into()),
        });
        parts.models.push(Model {
            id: "qwen3-tts".into(),
            backend: "audio-native".into(),
            repo: None,
            dir: "tts/qwen3-tts-1.7b-base".into(),
            files: BTreeMap::new(),
            flags: BTreeMap::new(),
            ctx_size: None,
            vram_mib: Some(6200),
            ram_mib: None,
            ttl: None,
            preload: false,
            sd: Default::default(),
            concurrency_limit: None,
            embedding: None,
            audiocpp: AudiocppFields {
                family: Some("qwen3_tts".into()),
                ..AudiocppFields::default()
            },
        });
        world.inventory = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        let v0_9_3 = BuildId::parse("v0.9.3").unwrap();
        world.builds.builds.push(Build {
            project: "audio.cpp".into(),
            cmake_flags: crate::application::fakes::recipe_flags(&crate::domain::recipe::AUDIO_CPP),
            id: v0_9_3.clone(),
            patches: vec!["api-key.patch".into()],
            ..crate::application::fakes::b11538()
        });
        world
            .builds
            .other_currents
            .insert("audio.cpp".into(), v0_9_3);

        let (result, _) = world.up();
        assert!(result.is_ok(), "{result:?}");
        let files = world.gateway.files.borrow();
        let paths: Vec<&Path> = files.iter().map(|file| file.path.as_path()).collect();
        assert_eq!(paths, [Path::new("/state/gateway/audiocpp/qwen3-tts.json")]);
        assert!(files[0].content.contains("\"family\": \"qwen3_tts\""));
    }

    #[test]
    fn up_needs_an_installed_llama_swap() {
        let mut world = World::new();
        world.releases = FakeReleases::none();
        assert_eq!(
            message(world.up().0),
            "llama-swap is not installed; run `ai-ctl gateway install`"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn up_needs_a_llama_swap_that_reads_the_capacity_router() {
        let mut world = World::new();
        world.releases = FakeReleases::current("v266");
        assert_eq!(
            message(world.up().0),
            "llama-swap v266 cannot read the configuration this ai-ctl writes, which needs v267 \
             or later; run `ai-ctl gateway install`"
        );
        assert_eq!(world.gateway.started.get(), 0);

        // Behind the pin or ahead of it, a release that reads the
        // configuration, and whose check an ai-ctl recorded, runs: `doctor`
        // names the difference.
        for release in ["v267", "v300"] {
            let mut world = World::new();
            world.releases = FakeReleases::current(release);
            world.up().0.unwrap();
            assert_eq!(world.gateway.started.get(), 1, "{release}");
        }
    }

    #[test]
    fn up_warns_of_a_release_off_the_pin_before_it_starts_it() {
        for (release, warning) in [
            (
                "v286",
                "llama-swap v286 is current, behind v287, the release this ai-ctl pins; run \
                 `ai-ctl gateway install`, then `ai-ctl down` and this `up` again",
            ),
            (
                "v288",
                "llama-swap v288 is current, ahead of v287, the release this ai-ctl pins and was \
                 tested with; run `ai-ctl gateway install   # back to v287; or run an ai-ctl \
                 that pins v288`, then `ai-ctl down` and this `up` again",
            ),
        ] {
            let mut world = World::new();
            world.releases = FakeReleases::current(release);
            let (result, events) = world.up();
            assert!(matches!(result.unwrap(), Up::Started { .. }), "{release}");
            assert_eq!(events[0], Event::Warning(warning.into()), "{release}");
        }

        let (result, events) = World::new().up();
        assert!(matches!(result.unwrap(), Up::Started { .. }));
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::Warning(_))),
            "{events:?}"
        );
    }

    #[test]
    fn up_refuses_a_release_off_the_pin_that_no_ai_ctl_checked_against_its_pin() {
        // An older ai-ctl's `--version` installed it against its release's
        // own checksums, or a digest the user gave, and recorded nothing.
        for release in ["v267", "v286", "v288", "v300"] {
            let mut world = World::new();
            world.releases = FakeReleases::current(release);
            world.releases.record = None;
            assert_eq!(
                message(world.up().0),
                format!(
                    "llama-swap {release} was never checked against a digest an ai-ctl pins \
                     for it; run `ai-ctl gateway install`"
                ),
            );
            assert_eq!(world.gateway.started.get(), 0, "{release}");
        }
        // Installed by an ai-ctl that pins it, which recorded its check.
        let mut world = World::new();
        world.releases = FakeReleases::current("v288");
        world.releases.record = Some(OTHER_DIGEST);
        world.up().0.unwrap();
        assert_eq!(world.gateway.started.get(), 1);
    }

    #[test]
    fn up_refuses_a_release_whose_record_cannot_be_read() {
        for release in ["v286", "v287", "v288"] {
            let mut world = World::new();
            world.releases = FakeReleases::current(release);
            world.releases.digest_fails = true;
            assert_eq!(
                message(world.up().0),
                format!(
                    "cannot read /data/llama-swap/{release}/archive.sha256: Permission denied \
                     (os error 13)"
                ),
            );
            assert_eq!(world.gateway.started.get(), 0, "{release}");
        }
    }

    #[test]
    fn up_refuses_the_pinned_release_never_checked_against_its_pin() {
        for record in [None, Some(OTHER_DIGEST)] {
            let mut world = World::new();
            world.releases.record = record;
            assert_eq!(
                message(world.up().0),
                "llama-swap v287 was never checked against the digest this ai-ctl pins for it; \
                 run `ai-ctl gateway install`",
                "{record:?}"
            );
            assert_eq!(world.gateway.started.get(), 0);
        }
    }

    #[test]
    fn up_needs_an_inventory() {
        let mut world = World::new();
        world.inventory = FakeInventory(Ok(None));
        assert!(message(world.up().0).starts_with("no inventory at "));
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn a_gateway_running_on_the_same_configuration_is_left_alone() {
        let mut world = World::new();
        world.api = FakeApi::answering_after(0);
        *world.gateway.record.borrow_mut() = Some(record(1234));
        *world.gateway.config.borrow_mut() = Some(world.config());
        let (result, events) = world.up();
        assert_eq!(
            result.unwrap(),
            Up::Running {
                pid: 1234,
                listen: listen(),
            }
        );
        assert!(events.is_empty());
        assert_eq!(world.api.calls.get(), 1, "one health check");
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn a_gateway_whose_binary_was_replaced_since_it_started_is_not_current() {
        // `gateway install` checked its release again and replaced its
        // directory: the gateway still runs the binary it started from.
        let mut world = World::new();
        world.api = FakeApi::answering_after(0);
        *world.gateway.record.borrow_mut() = Some(record(1234));
        *world.gateway.config.borrow_mut() = Some(world.config());
        world
            .processes
            .programs
            .insert(1234, format!("{SWAP_BINARY} (deleted)").into());
        assert_eq!(
            message(world.up().0),
            "the gateway (PID 1234) runs on another configuration, address or release than \
             this ai-ctl gives from the inventory, the files of the models that embed, the builds \
             and llama-swap; run `ai-ctl down`, then this `up` again"
        );
        assert_eq!(world.gateway.started.get(), 0);

        let mut world = serving(0);
        *world.gateway.config.borrow_mut() = Some(world.config());
        world
            .processes
            .programs
            .insert(1234, format!("{SWAP_BINARY} (deleted)").into());
        let gateway = world.status().0.unwrap().gateway.unwrap();
        assert_eq!(gateway.configuration, Configuration::Outdated);
        world.processes.programs.insert(1234, SWAP_BINARY.into());
        let gateway = world.status().0.unwrap().gateway.unwrap();
        assert_eq!(gateway.configuration, Configuration::Current);
        // A program that cannot be read leaves it unknown.
        world.processes.program_fails = Some(0);
        let gateway = world.status().0.unwrap().gateway.unwrap();
        assert_eq!(
            gateway.configuration,
            Configuration::Unknown(
                "cannot read /proc/1234/exe: Too many open files (os error 24)".to_owned()
            )
        );
    }

    #[test]
    fn a_recorded_gateway_that_does_not_answer_is_not_up_already() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.gateway.tail = "ERROR models failed to start\n".into();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        *world.gateway.config.borrow_mut() = Some(world.config());
        assert_eq!(
            message(world.up().0),
            "the gateway (PID 1234) runs but does not answer on 127.0.0.1:8080; run `ai-ctl \
             down`, then this `up` again; the last lines of /state/logs/gateway.log:\n\
             ERROR models failed to start"
        );
        assert_eq!(world.api.calls.get(), 1, "one health check");

        world.api.healthy_fails = true;
        let text = message(world.up().0);
        assert!(
            text.starts_with(
                "the gateway (PID 1234) runs but does not answer on 127.0.0.1:8080 (GET \
                 http://127.0.0.1:8080/health: connection reset by peer); run `ai-ctl down`"
            ),
            "{text}"
        );
        assert_eq!(world.gateway.started.get(), 0);
        assert!(world.gateway.signals.borrow().is_empty(), "left running");
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(1234)));
    }

    #[test]
    fn a_gateway_running_on_another_configuration_is_not_restarted() {
        let cases: [fn(&World); 3] = [
            |world| *world.gateway.config.borrow_mut() = Some("models: {}\n".into()),
            |world| {
                world.gateway.record.borrow_mut().as_mut().unwrap().listen =
                    "127.0.0.1:8081".parse().unwrap();
            },
            |world| {
                world.gateway.record.borrow_mut().as_mut().unwrap().binary =
                    "/data/llama-swap/v262/llama-swap".into();
            },
        ];
        for change in cases {
            let world = World::new();
            *world.gateway.record.borrow_mut() = Some(record(1234));
            *world.gateway.config.borrow_mut() = Some(world.config());
            change(&world);
            assert_eq!(
                message(world.up().0),
                "the gateway (PID 1234) runs on another configuration, address or release than \
                 this ai-ctl gives from the inventory, the files of the models that embed, the \
                 builds and llama-swap; run `ai-ctl down`, then this `up` again"
            );
            assert_eq!(world.gateway.started.get(), 0);
            assert!(world.gateway.signals.borrow().is_empty());
        }
    }

    #[test]
    fn a_stale_record_is_removed_before_starting() {
        for liveness in [
            Liveness::Exited,
            Liveness::Reused(Some("/usr/bin/bash".into())),
            Liveness::Reused(None),
        ] {
            let mut world = World::new();
            *world.gateway.record.borrow_mut() = Some(record(1234));
            world.gateway.liveness = Some(liveness.clone());
            let (result, events) = world.up();
            assert!(matches!(result.unwrap(), Up::Started { pid: 4242, .. }));
            assert_eq!(
                events[0],
                Event::Forgotten {
                    pid: 1234,
                    liveness
                }
            );
            assert_eq!(world.gateway.started.get(), 1);
        }
    }

    #[test]
    fn up_refuses_a_taken_address() {
        let mut world = World::new();
        world.ports.taken = true;
        assert_eq!(
            message(world.up().0),
            "127.0.0.1:8080 is taken by another program; stop it, or give the gateway another \
             `listen` address in the inventory. A program you do not know may have taken the \
             API key from a client while the gateway was down: change the key, as \
             docs/security.md §3 says"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn up_starts_nothing_where_the_users_systemd_does_not_answer() {
        let mut world = World::new();
        world.protection.user_systemd = Probed::Failed(
            "Failed to connect to user scope bus via local transport: \
             $DBUS_SESSION_BUS_ADDRESS and $XDG_RUNTIME_DIR not defined"
                .into(),
        );
        assert_eq!(
            message(world.up().0),
            "the user's systemd does not answer (Failed to connect to user scope bus via local \
             transport: $DBUS_SESSION_BUS_ADDRESS and $XDG_RUNTIME_DIR not defined); no model \
             that runs natively could start, each server running in a scope it makes: run \
             this `up` from a login session, where $XDG_RUNTIME_DIR is set"
        );
        assert_eq!(world.gateway.started.get(), 0);
        // A model in a container needs no scope.
        let mut world = on_images(&[PINNED_IMAGE]);
        world.protection.user_systemd = Probed::Missing;
        world.up().0.unwrap();
        assert_eq!(world.gateway.started.get(), 1);
        // Beside a native one, it starts no more than that one.
        let mut parts = inventory_parts("/models");
        parts.backends.push(Backend {
            id: "llama-cuda13".into(),
            kind: BackendKind::LlamaServer,
            source: BackendSource::Image(PINNED_IMAGE.into()),
        });
        let mut in_a_container = parts.models[0].clone();
        in_a_container.id = "qwen3.8-27b-image".into();
        in_a_container.backend = "llama-cuda13".into();
        parts.models.push(in_a_container);
        world.inventory = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        world.gateway.started.set(0);
        world.gateway.record.replace(None);
        let error = message(world.up().0);
        assert!(
            error.starts_with("the user's systemd does not answer (systemctl not found); "),
            "{error}"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    const SYSTEM_CONFIG: &str = "/etc/llama.cpp/config.ini";
    const USER_CONFIG: &str = "/home/user/.config/llama.cpp/config.ini";

    #[test]
    fn up_starts_no_gateway_while_a_native_llama_server_would_apply_a_configuration_file() {
        let mut world = World::new();
        world.gateway.llama_cpp_config_files = vec![SYSTEM_CONFIG.into()];
        assert_eq!(
            message(world.up().0),
            "llama-server applies /etc/llama.cpp/config.ini before its command: an `api-key` \
             there is a second key, and an option the inventory does not give a model is taken \
             from there; remove or rename /etc/llama.cpp/config.ini, then run this `up` again"
        );
        assert_eq!(world.gateway.started.get(), 0);

        world.gateway.llama_cpp_config_files = vec![SYSTEM_CONFIG.into(), USER_CONFIG.into()];
        let both = message(world.up().0);
        assert!(
            both.ends_with(
                "; remove or rename /etc/llama.cpp/config.ini and \
                 /home/user/.config/llama.cpp/config.ini, then run this `up` again"
            ),
            "{both}"
        );
        assert_eq!(world.gateway.started.get(), 0);

        world.gateway.llama_cpp_config_files.clear();
        world.up().0.unwrap();
        assert_eq!(world.gateway.started.get(), 1);
    }

    #[test]
    fn a_configuration_file_of_llama_cpp_stops_no_gateway_whose_models_run_elsewhere() {
        // A container has the image's `/etc` and home.
        let mut world = on_images(&[PINNED_IMAGE]);
        world.gateway.llama_cpp_config_files = vec![USER_CONFIG.into()];
        world.up().0.unwrap();
        assert_eq!(world.gateway.started.get(), 1);
        // Basalt's server reads no such file.
        let mut world = World::new();
        let mut parts = inventory_parts("/models");
        on_basalt(&mut world.builds, &mut parts);
        world.inventory = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        world.gateway.llama_cpp_config_files = vec![USER_CONFIG.into()];
        world.up().0.unwrap();
        assert_eq!(world.gateway.started.get(), 1);
    }

    #[test]
    fn up_refuses_an_address_it_cannot_bind() {
        let mut world = World::new();
        world.ports.is_free_fails = true;
        assert_eq!(
            message(world.up().0),
            "cannot bind 127.0.0.1:8080: Cannot assign requested address (os error 99)"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    /// The official CUDA 13 image the bench compared, pinned by digest.
    const PINNED_IMAGE: &str = "ghcr.io/ggml-org/llama.cpp:server-cuda13-b11541@sha256:42e80867b03cc22e8cf744c07e0b3194f078838ab6c476095ecdc1621271ec95";

    /// A world whose model runs on [`PINNED_IMAGE`], `images` in local
    /// storage.
    fn on_images(images: &[&str]) -> World {
        on_image(PINNED_IMAGE, images)
    }

    /// A world whose model runs on `image`, `images` in local storage.
    fn on_image(image: &str, images: &[&str]) -> World {
        let mut parts = inventory_parts("/models");
        parts.backends.push(Backend {
            id: "llama-cuda13".into(),
            kind: BackendKind::LlamaServer,
            source: BackendSource::Image(image.into()),
        });
        parts.models[0].backend = "llama-cuda13".into();
        let mut world = World::new();
        world.inventory = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        world.containers.local = images.iter().map(|&image| image.to_owned()).collect();
        world
    }

    #[test]
    fn up_pulls_a_missing_image_before_starting() {
        let world = on_images(&[]);
        let (result, events) = world.up();
        result.unwrap();
        assert_eq!(world.containers.pulled.borrow().as_slice(), [PINNED_IMAGE]);
        assert_eq!(
            events[0],
            Event::Pulling {
                image: PINNED_IMAGE.into()
            }
        );
    }

    #[test]
    fn up_leaves_a_local_image_alone() {
        let world = on_images(&[PINNED_IMAGE]);
        world.up().0.unwrap();
        assert!(world.containers.pulled.borrow().is_empty());
    }

    #[test]
    fn up_warns_of_an_image_named_by_its_tag_only() {
        let tagged = "ghcr.io/ggml-org/llama.cpp:server-cuda13";
        let world = on_image(tagged, &[tagged]);
        let (result, events) = world.up();
        result.unwrap();
        assert_eq!(
            events[0],
            Event::Warning(format!(
                "the image {tagged} is named by its tag, which its registry can move to other \
                 content; pin it in the inventory as {tagged}@sha256:<digest>"
            ))
        );

        let (result, events) = on_images(&[PINNED_IMAGE]).up();
        result.unwrap();
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, Event::Warning(_))),
            "{events:?}"
        );
    }

    #[test]
    fn up_warns_of_a_flag_ai_ctl_did_not_read_in_its_server_and_starts() {
        let mut parts = inventory_parts("/models");
        parts.models[0]
            .flags
            .insert("thread".into(), FlagValue::Int(8));
        let mut world = World::new();
        world.inventory = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        let (result, events) = world.up();
        assert!(matches!(result.unwrap(), Up::Started { .. }));
        assert_eq!(
            events[0],
            Event::Warning(
                "model `qwen3.8-27b`: flag `thread` is not among the flags ai-ctl read in \
                 llama.cpp v1.2.0; it may be misspelled, or newer than that release, and could \
                 move the server or replace its model"
                    .into()
            )
        );
    }

    #[test]
    fn up_warns_of_a_model_that_gives_its_vectors_no_identity_and_starts() {
        let mut parts = inventory_parts("/models");
        parts.models.push(embedding_model());
        let mut world = World::new();
        world.inventory = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        assert!(!world.up().1.contains(&Event::Warning(UNIDENTIFIED.into())));

        let mut events = Vec::new();
        let world = World {
            inventory: world.inventory,
            ..World::new()
        };
        let mut lifecycle = world.lifecycle();
        lifecycle.configurator.digests = &UnreadableFiles;
        let up = lifecycle
            .up(false, &mut |event| events.push(event))
            .unwrap();
        assert!(matches!(up, Up::Started { .. }));
        assert_eq!(events[0], Event::Warning(UNIDENTIFIED.into()));
    }

    #[test]
    fn up_starts_nothing_when_an_image_cannot_be_pulled() {
        let mut world = on_images(&[]);
        world.containers.pull_fails = true;
        let (result, events) = world.up();
        assert_eq!(
            message(result),
            format!("podman pull {PINNED_IMAGE}: manifest unknown")
        );
        assert_eq!(
            events,
            [Event::Pulling {
                image: PINNED_IMAGE.into()
            }]
        );
        assert_eq!(world.gateway.started.get(), 0);
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
    }

    #[test]
    fn up_starts_nothing_when_an_image_cannot_be_looked_for() {
        let mut world = on_images(&[PINNED_IMAGE]);
        world.containers.image_exists_fails = true;
        assert_eq!(
            message(world.up().0),
            format!("podman image exists {PINNED_IMAGE}: cannot connect to the storage")
        );
        assert!(world.containers.pulled.borrow().is_empty());
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn a_gateway_exiting_before_it_answers_is_forgotten_and_its_log_quoted() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.gateway.exits_after = Some(3);
        world.gateway.tail = "ERROR http server error: bind: address already in use\n".into();
        let message = message(world.up().0);
        assert_eq!(
            message,
            "llama-swap exited (exit status: 1) before answering on 127.0.0.1:8080; \
             the last lines of /state/logs/gateway.log:\n\
             ERROR http server error: bind: address already in use"
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
        assert!(world.gateway.signals.borrow().is_empty());
    }

    #[test]
    fn an_answer_from_another_program_is_not_taken_for_the_gateway() {
        let mut world = World::new();
        world.ports.held_by_another = true;
        world.gateway.exits_after = Some(3);
        world.gateway.tail = "ERROR http server error: bind: address already in use\n".into();
        assert_eq!(
            message(world.up().0),
            "llama-swap exited (exit status: 1) before answering on 127.0.0.1:8080, where \
             another program answers: stop it, or give the gateway another `listen` address \
             in the inventory. A program you do not know may have taken the API key from a \
             client while the gateway was down: change the key, as docs/security.md §3 says; \
             the last lines of /state/logs/gateway.log:\n\
             ERROR http server error: bind: address already in use"
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
    }

    #[test]
    fn a_start_timeout_names_another_program_that_answers() {
        let mut world = World::new();
        world.ports.held_by_another = true;
        assert_eq!(
            message(world.up().0),
            "llama-swap did not answer on 127.0.0.1:8080 within 30 s, where another program \
             answers: stop it, or give the gateway another `listen` address in the inventory. \
             A program you do not know may have taken the API key from a client while the \
             gateway was down: change the key, as docs/security.md §3 says; stopped it; \
             /state/logs/gateway.log is empty"
        );
    }

    #[test]
    fn a_gateway_whose_listener_cannot_be_checked_is_stopped() {
        let mut world = World::new();
        world.ports.listens_fails = true;
        assert_eq!(
            message(world.up().0),
            "cannot tell whether the answer on 127.0.0.1:8080 comes from the llama-swap \
             ai-ctl started (cannot read /proc/net/tcp: Permission denied (os error 13)); \
             stopped it; /state/logs/gateway.log is empty"
        );
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate]
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
    }

    #[test]
    fn a_gateway_that_never_answers_is_stopped_and_forgotten() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        let message = message(world.up().0);
        assert_eq!(
            message,
            "llama-swap did not answer on 127.0.0.1:8080 within 30 s; stopped it; \
             /state/logs/gateway.log is empty"
        );
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate]
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
        // One check every 100 ms for 30 s.
        assert_eq!(world.api.calls.get(), 300);
    }

    #[test]
    fn a_start_timeout_gives_the_health_checks_last_error() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.api.healthy_fails = true;
        assert_eq!(
            message(world.up().0),
            "llama-swap did not answer on 127.0.0.1:8080 within 30 s (last error: \
             GET http://127.0.0.1:8080/health: connection reset by peer); stopped it; \
             /state/logs/gateway.log is empty"
        );
    }

    #[test]
    fn a_gateway_that_accepts_and_never_answers_holds_up_30_s() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.api.hangs = true;
        let start = now();
        let message = message(world.up().0);
        assert_eq!(now() - start, START_WAIT + LATE_SERVER_WAIT);
        assert_eq!(
            message,
            "llama-swap did not answer on 127.0.0.1:8080 within 30 s (last error: \
             GET http://127.0.0.1:8080/health: no answer within 500 ms); \
             stopped it; /state/logs/gateway.log is empty"
        );
    }

    #[test]
    fn a_start_never_waits_past_its_30_s() {
        // The deadline falls inside a check that hangs, then between two
        // checks that fail at once.
        for (first, hangs) in [
            (Duration::from_millis(250), true),
            (Duration::from_millis(30), false),
        ] {
            let mut world = World::new();
            world.api = FakeApi::silent();
            world.api.first_check = Some(first);
            world.api.hangs = hangs;
            let start = now();
            let message = message(world.up().0);
            assert_eq!(now() - start, START_WAIT + LATE_SERVER_WAIT, "{first:?}");
            assert!(
                message.starts_with("llama-swap did not answer"),
                "{message}"
            );
        }
    }

    #[test]
    fn a_log_that_cannot_be_read_is_named_in_the_error() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.gateway.log_tail_fails = true;
        assert_eq!(
            message(world.up().0),
            "llama-swap did not answer on 127.0.0.1:8080 within 30 s; stopped it; \
             cannot read /state/logs/gateway.log: Permission denied (os error 13)"
        );
    }

    #[test]
    fn a_record_that_cannot_be_removed_is_a_warning_beside_the_error() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.gateway.exits_after = Some(3);
        world.gateway.forget_fails = true;
        let (result, events) = world.up();
        assert_eq!(
            message(result),
            "llama-swap exited (exit status: 1) before answering on 127.0.0.1:8080; \
             /state/logs/gateway.log is empty"
        );
        assert_eq!(
            events.last(),
            Some(&Event::Warning(
                "cannot remove /state/gateway/gateway.json: Read-only file system (os error 30)"
                    .into()
            ))
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(4242)));
    }

    #[test]
    fn a_gateway_up_cannot_stop_stays_recorded() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.gateway.immortal = true;
        let message = message(world.up().0);
        assert_eq!(
            world
                .gateway
                .record
                .borrow()
                .as_ref()
                .map(|record| record.pid),
            Some(4242)
        );
        assert_eq!(
            message,
            "llama-swap did not answer on 127.0.0.1:8080 within 30 s; could not stop it: \
             PID 4242 still runs after SIGKILL; it stays recorded for `ai-ctl down`; \
             /state/logs/gateway.log is empty"
        );
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate, Signal::Kill]
        );
    }

    #[test]
    fn a_gateway_whose_exit_cannot_be_read_is_stopped_and_forgotten() {
        // Once: the check fails while the gateway starts. Twice: it fails
        // again while it stops, and the check after tells it has exited.
        for failures in [1, 2] {
            let mut world = World::new();
            world.api = FakeApi::silent();
            world.gateway.wait_failures.set(failures);
            let message = message(world.up().0);
            assert_eq!(
                message,
                "cannot tell whether llama-swap, started on 127.0.0.1:8080, still runs \
                 (cannot wait for llama-swap: No child processes (os error 10)); stopped it; \
                 /state/logs/gateway.log is empty",
                "{failures} failures"
            );
            assert_eq!(
                world.gateway.signals.borrow().as_slice(),
                [Signal::Terminate]
            );
            assert_eq!(world.gateway.record.borrow().as_ref(), None);
        }
    }

    #[test]
    fn a_gateway_that_outlives_sigterm_is_killed() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.gateway.stubborn = true;
        assert!(message(world.up().0).contains("; stopped it;"));
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate, Signal::Kill]
        );
    }

    /// A world whose gateway, PID 1234, runs the model PID 5000, with Xorg
    /// beside it on the GPU; the model leaves after `stays` more readings.
    fn serving(stays: usize) -> World {
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.processes.spawned(&[
            (777, "Xorg", 1),
            (5000, "llama-server", 1234),
            (1234, "llama-swap", USER_SYSTEMD),
        ]);
        let both = gpu_running(&[(777, "Xorg", 50), (5000, "llama-server", 21094)]);
        let mut readings = vec![both.clone(); stays + 1];
        readings.push(gpu_running(&[(777, "Xorg", 50)]));
        world.gpu = ScriptedGpu::new(readings);
        world
    }

    fn llama_server(pid: u32) -> GpuProcess {
        GpuProcess {
            pid,
            name: "llama-server".into(),
            memory: Some(21094 << 20),
        }
    }

    #[test]
    fn gpu_processes_are_named_with_their_memory_and_a_kill_command() {
        let processes = [
            llama_server(5000),
            GpuProcess {
                pid: 6000,
                name: "llama-server".into(),
                memory: None,
            },
        ];
        assert_eq!(
            named(&processes),
            "PID 5000 (llama-server, 21094 MiB), PID 6000 (llama-server)"
        );
        assert_eq!(kill_command(&processes), "kill 5000 6000");
    }

    #[test]
    fn a_serving_gateway_is_described_by_its_address_and_models() {
        let serving = Serving {
            pid: 1234,
            listen: listen(),
            models: None,
            configuration: Configuration::Current,
            held: vec![],
        };
        assert_eq!(
            serving.running_on(),
            "running on http://127.0.0.1:8080 (PID 1234)"
        );
        let model = |id: &str, state: &str| RunningModel {
            id: id.into(),
            state: state.into(),
            proxy: None,
            loaded: None,
        };
        assert_eq!(
            models_list(&[
                model("qwen3.8-27b", "ready"),
                model("gemma-4-31b", "starting")
            ]),
            "qwen3.8-27b (ready), gemma-4-31b (starting)"
        );
        // A server that answers ready and holds no model, and one that
        // says it holds it.
        let holding = |loaded| RunningModel {
            loaded: Some(loaded),
            ..model("qwen3.8-27b-basalt", "ready")
        };
        assert_eq!(
            models_list(&[holding(false), holding(true)]),
            "qwen3.8-27b-basalt (ready, holding no model: `ai-ctl logs qwen3.8-27b-basalt` \
             says why), qwen3.8-27b-basalt (ready)"
        );
    }

    #[test]
    fn down_unloads_stops_and_waits_for_the_gateways_gpu_memory() {
        let world = serving(2);
        let (result, events) = world.down();
        assert_eq!(
            result.unwrap(),
            Down::Stopped {
                pid: 1234,
                released: vec![llama_server(5000)],
            }
        );
        assert_eq!(
            events,
            [
                Event::Unloading,
                Event::Stopping { pid: 1234 },
                Event::Releasing {
                    processes: vec![llama_server(5000)]
                },
            ]
        );
        assert_eq!(world.api.unloads.get(), 1);
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate]
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
        // One reading before the stop, then until the model is gone.
        assert_eq!(world.gpu.reads.get(), 4);
    }

    #[test]
    fn down_with_a_hold_stops_the_gateway_and_keeps_it_stopped() {
        let world = serving(0);
        assert!(matches!(
            world.down_holding(&hold()).0.unwrap(),
            Down::Stopped { pid: 1234, .. }
        ));
        assert_eq!(world.gateway.hold.borrow().as_ref(), Some(&hold()));

        let already_stopped = World::new();
        assert_eq!(
            already_stopped.down_holding(&hold()).0.unwrap(),
            Down::NotRunning
        );
        assert_eq!(
            already_stopped.gateway.hold.borrow().as_ref(),
            Some(&hold())
        );
    }

    #[test]
    fn a_hold_stands_before_the_gateway_is_asked_to_stop() {
        let mut interrupted = serving(0);
        interrupted.gateway.signal_fails = true;
        let (result, events) = interrupted.down_holding(&hold());
        assert!(result.is_err());
        assert_eq!(events[..2], [Event::Held, Event::Unloading]);
        assert_eq!(interrupted.gateway.hold.borrow().as_ref(), Some(&hold()));

        let mut unwritable = serving(0);
        unwritable.gateway.set_hold_fails = true;
        let (result, events) = unwritable.down_holding(&hold());
        assert_eq!(
            message(result),
            "cannot write /state/gateway/hold.json: Read-only file system (os error 30)"
        );
        assert_eq!(events, []);
        assert_eq!(unwritable.api.unloads.get(), 0);
        assert!(unwritable.gateway.signals.borrow().is_empty());
    }

    #[test]
    fn a_hold_is_set_only_by_the_holder_of_the_lock() {
        let mut world = serving(0);
        world.gateway.locked = true;
        assert!(world.down_holding(&hold()).0.is_err());
        assert_eq!(world.gateway.hold.borrow().as_ref(), None);
    }

    #[test]
    fn a_second_hold_is_refused_and_the_first_one_stands() {
        let world = serving(0);
        *world.gateway.hold.borrow_mut() = Some(hold());
        let second = Hold {
            reason: "another trial".into(),
            ..hold()
        };
        let (result, events) = world.down_holding(&second);
        assert_eq!(events, []);
        assert_eq!(
            message(result),
            "the gateway is held stopped already, since 2026-10-09 18:02 UTC: trial of an engine; \
             `ai-ctl down` stops what still runs under that hold, and `ai-ctl up --lift-hold` \
             ends it by starting the gateway"
        );
        assert_eq!(world.gateway.hold.borrow().as_ref(), Some(&hold()));
        assert!(world.gateway.signals.borrow().is_empty());

        let mut unreadable = serving(0);
        unreadable.gateway.hold_fails = true;
        assert_eq!(
            message(unreadable.down_holding(&second).0),
            "cannot read /state/gateway/hold.json: Permission denied (os error 13)"
        );
        assert_eq!(unreadable.gateway.hold.borrow().as_ref(), None);
        assert!(unreadable.gateway.signals.borrow().is_empty());
    }

    #[test]
    fn a_plain_down_stops_a_held_gateway_and_leaves_its_hold() {
        let world = serving(0);
        *world.gateway.hold.borrow_mut() = Some(hold());
        assert!(matches!(world.down().0.unwrap(), Down::Stopped { .. }));
        assert_eq!(world.gateway.hold.borrow().as_ref(), Some(&hold()));
    }

    #[test]
    fn up_starts_nothing_while_a_hold_stands() {
        let refusal = "the gateway is held stopped, since 2026-10-09 18:02 UTC: trial of an \
                       engine; once it may run again, start it with `ai-ctl up --lift-hold`";
        for world in [World::new(), serving(0)] {
            *world.gateway.hold.borrow_mut() = Some(hold());
            assert_eq!(message(world.up().0), refusal);
            assert_eq!(world.gateway.started.get(), 0);
            assert_eq!(world.gateway.hold.borrow().as_ref(), Some(&hold()));
        }

        let mut unreadable = World::new();
        unreadable.gateway.hold_fails = true;
        assert_eq!(
            message(unreadable.up().0),
            "cannot read /state/gateway/hold.json: Permission denied (os error 13)"
        );
        assert_eq!(unreadable.gateway.started.get(), 0);
    }

    #[test]
    fn up_lifts_the_hold_once_the_gateway_answers() {
        let stopped = World::new();
        *stopped.gateway.hold.borrow_mut() = Some(hold());
        assert!(matches!(
            stopped.up_lifting_the_hold().0.unwrap(),
            Up::Started { .. }
        ));
        assert_eq!(stopped.gateway.hold.borrow().as_ref(), None);

        // What a `down --hold` interrupted before its stop leaves.
        let mut still_running = serving(1);
        still_running.api = FakeApi::answering_after(0);
        *still_running.gateway.config.borrow_mut() = Some(still_running.config());
        *still_running.gateway.hold.borrow_mut() = Some(hold());
        assert!(matches!(
            still_running.up_lifting_the_hold().0.unwrap(),
            Up::Running { pid: 1234, .. }
        ));
        assert_eq!(still_running.gateway.hold.borrow().as_ref(), None);

        // A hold that cannot be read is lifted all the same.
        let mut unreadable = World::new();
        *unreadable.gateway.hold.borrow_mut() = Some(hold());
        unreadable.gateway.hold_fails = true;
        assert!(unreadable.up_lifting_the_hold().0.is_ok());
        assert_eq!(unreadable.gateway.hold.borrow().as_ref(), None);
    }

    #[test]
    fn a_start_that_fails_leaves_the_hold() {
        let mut never_answers = World::new();
        never_answers.api = FakeApi::silent();
        let mut refused = World::new();
        refused.ports.taken = true;
        for world in [never_answers, refused] {
            *world.gateway.hold.borrow_mut() = Some(hold());
            assert!(world.up_lifting_the_hold().0.is_err());
            assert_eq!(world.gateway.hold.borrow().as_ref(), Some(&hold()));
        }
    }

    #[test]
    fn a_failed_up_that_lifts_the_hold_names_no_command_the_hold_refuses() {
        let beside_a_leftover = left_behind();
        let mut on_a_llama_cpp_config = World::new();
        on_a_llama_cpp_config.gateway.llama_cpp_config_files = vec![SYSTEM_CONFIG.into()];
        let mut without_systemd = World::new();
        without_systemd.protection.user_systemd = Probed::Missing;
        let on_another_configuration = serving(0);
        *on_another_configuration.gateway.config.borrow_mut() = Some("models: {}\n".into());
        let mut silent = serving(0);
        silent.api = FakeApi::silent();
        *silent.gateway.config.borrow_mut() = Some(silent.config());
        let mut off_the_pin = World::new();
        off_the_pin.releases = FakeReleases::current("v286");
        off_the_pin.api = FakeApi::silent();
        for (world, refusal) in [
            (beside_a_leftover, "an earlier gateway left"),
            (on_a_llama_cpp_config, "llama-server applies"),
            (without_systemd, "the user's systemd does not answer"),
            (on_another_configuration, "runs on another configuration"),
            (silent, "runs but does not answer"),
            (off_the_pin, "did not answer"),
        ] {
            *world.gateway.hold.borrow_mut() = Some(hold());
            let (result, events) = world.up_lifting_the_hold();
            let error = message(result);
            assert!(error.contains(refusal), "{error}");
            assert!(!error.contains("`ai-ctl up`"), "{error}");
            assert!(!format!("{events:?}").contains("`ai-ctl up`"), "{events:?}");
        }
    }

    #[test]
    fn a_hold_that_cannot_be_lifted_is_a_warning_once_the_gateway_runs() {
        let mut world = World::new();
        *world.gateway.hold.borrow_mut() = Some(hold());
        world.gateway.lift_hold_fails = true;
        let (result, events) = world.up_lifting_the_hold();
        assert!(matches!(result.unwrap(), Up::Started { .. }));
        assert_eq!(
            events.last(),
            Some(&Event::Warning(
                "the gateway runs, but its hold cannot be lifted, and the next `ai-ctl up` will \
                 refuse to start (cannot remove /state/gateway/hold.json: Read-only file system \
                 (os error 30))"
                    .into()
            ))
        );
    }

    #[test]
    fn status_reads_the_hold_and_fails_on_one_it_cannot_read() {
        let world = World::new();
        assert_eq!(world.status().0.unwrap().hold, None);
        *world.gateway.hold.borrow_mut() = Some(hold());
        assert_eq!(world.status().0.unwrap().hold, Some(hold()));

        let mut unreadable = World::new();
        unreadable.gateway.hold_fails = true;
        assert_eq!(
            message(unreadable.status().0),
            "cannot read /state/gateway/hold.json: Permission denied (os error 13)"
        );
    }

    /// A gateway whose one model runs on the CPU, PID 8000, the servers the
    /// guard started read as `guarded` lists them, call after call.
    fn serving_on_the_cpu(guarded: &[&[u32]]) -> World {
        let mut world = left_on_the_cpu();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.processes.spawned(&[
            (1234, "llama-swap", USER_SYSTEMD),
            (8000, "llama-server", 1234),
        ]);
        let guarded = guarded.iter().map(|pids| pids.to_vec()).collect();
        world.processes.guarded = RefCell::new(guarded);
        world
    }

    #[test]
    fn down_waits_for_a_server_on_the_cpu_and_releases_no_gpu_memory() {
        let world = serving_on_the_cpu(&[&[8000], &[8000], &[]]);
        let (result, events) = world.down();
        let Down::Stopped { released, .. } = result.unwrap() else {
            panic!("the gateway ran");
        };
        assert_eq!(released, [on_the_cpu(8000)]);
        assert!(events.contains(&Event::Releasing {
            processes: vec![on_the_cpu(8000)]
        }));
        assert_eq!(world.gpu.reads.get(), 3);
    }

    #[test]
    fn down_names_a_server_on_the_cpu_that_outlives_the_gateway() {
        let world = serving_on_the_cpu(&[&[8000]]);
        assert_eq!(
            message(world.down().0),
            "the gateway stopped, but its processes still run or hold GPU memory after 30 s: PID \
             8000 (llama-server); ai-ctl never stops a backend itself: end them with `kill 8000`"
        );
    }

    #[test]
    fn down_follows_a_server_on_the_cpu_whether_the_gpu_is_read_or_not() {
        let unread = || Probed::Failed("NVML: GPU is lost".into());
        for readings in [vec![unread()], vec![Probed::Found(gpu()), unread()]] {
            let mut world = serving_on_the_cpu(&[&[8000]]);
            world.gpu = ScriptedGpu::new(readings);
            let refused = message(world.down().0);
            assert!(
                refused.contains("PID 8000 (llama-server)") && refused.contains("`kill 8000`"),
                "{refused}"
            );
        }
    }

    #[test]
    fn down_waits_for_a_server_the_gateway_started_after_the_unload() {
        let mut world = serving_on_the_cpu(&[&[8000], &[8001]]);
        world
            .processes
            .spawned(&[(8001, "llama-server", USER_SYSTEMD)]);
        world.processes.programs.insert(8001, BUILD.into());
        let refused = message(world.down().0);
        assert!(
            refused.contains(": PID 8001 (llama-server); ") && refused.contains("`kill 8001`"),
            "{refused}"
        );
    }

    #[test]
    fn down_looks_for_a_late_server_once_the_gateway_was_forced_to_end() {
        let killed = |world: &mut World| world.gateway.stubborn = true;
        // Past the 35 s of its own forced exit, before SIGKILL.
        let forces_its_exit = |world: &mut World| world.gateway.lingers.set(380);
        for end in [killed as fn(&mut World), forces_its_exit] {
            // Not in its scope yet when the gateway ends.
            let mut world = serving_on_the_cpu(&[&[8000], &[], &[8001]]);
            world
                .processes
                .spawned(&[(8001, "llama-server", USER_SYSTEMD)]);
            world.processes.programs.insert(8001, BUILD.into());
            end(&mut world);
            let (result, _) = world.down();
            assert!(
                result.as_ref().is_err_and(|err| {
                    let refused = err.to_string();
                    refused.contains(": PID 8001 (llama-server); ")
                        && refused.contains("`kill 8001`")
                }),
                "{result:?}"
            );
        }
    }

    #[test]
    fn down_names_the_servers_the_guard_lists_when_the_gpu_is_lost_meanwhile() {
        let mut world = serving_on_the_cpu(&[&[5000, 8000]]);
        world.processes.spawned(&[(5000, "llama-server", 1234)]);
        world.processes.programs.insert(5000, BUILD.into());
        world.gpu = ScriptedGpu::new(vec![
            gpu_running(&[(5000, "llama-server", 21094)]),
            Probed::Failed("NVML: GPU is lost".into()),
        ]);
        let (result, events) = world.down();
        let refused = message(result);
        assert!(
            refused.contains("PID 5000 (llama-server, 21094 MiB), PID 8000 (llama-server); ")
                && refused.contains("`kill 5000 8000`"),
            "{refused}"
        );
        assert_eq!(events.last(), Some(&container_unseen()));
    }

    /// What `up` and `down` say of a container while the GPU is lost.
    fn container_unseen() -> Event {
        Event::Warning(
            "a container left on the GPU is not seen: cannot read the GPU: NVML: GPU is lost"
                .into(),
        )
    }

    #[test]
    fn down_needs_the_gpu_for_a_container_started_after_its_first_look() {
        let mut world = left_behind();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gpu = ScriptedGpu::new(vec![
            gpu_running(&[(777, "Xorg", 50)]),
            gpu_running(&[(777, "Xorg", 50), (6000, "llama-server", 21094)]),
            Probed::Failed("NVML: GPU is lost".into()),
        ]);
        let (result, _) = world.down();
        assert!(
            result.as_ref().is_err_and(|err| err
                .to_string()
                .starts_with("cannot wait for the GPU's memory to be released")),
            "{result:?}"
        );
    }

    #[test]
    fn a_container_a_gateway_left_on_a_gpu_that_cannot_be_read_is_warned_of() {
        let lost = || Probed::Failed("NVML: GPU is lost".into());
        let mut world = left_behind();
        world.gpu = ScriptedGpu::new(vec![lost()]);
        let (result, events) = world.down();
        assert_eq!(result.unwrap(), Down::NotRunning);
        assert_eq!(events, [container_unseen()]);

        // Started since the first look, on a card lost before it shows.
        let mut world = left_behind();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[(777, "Xorg", 50)]), lost()]);
        let (result, events) = world.down();
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(events.last(), Some(&container_unseen()));

        let mut world = World::new();
        world.api = FakeApi::silent();
        world.gpu = ScriptedGpu::new(vec![Probed::Found(gpu()), lost()]);
        let (_, events) = world.up();
        assert_eq!(events.last(), Some(&container_unseen()));
    }

    fn warnings(events: &[Event]) -> usize {
        let warns = |event: &&Event| matches!(event, Event::Warning(_));
        events.iter().filter(warns).count()
    }

    #[test]
    fn a_failed_up_says_once_what_it_cannot_list() {
        let mut world = World::new();
        world.api = FakeApi::silent();
        world.processes.guarded_fails = Some(1);
        let (_, events) = world.up();
        assert_eq!(warnings(&events), 1, "{events:?}");
    }

    #[test]
    fn down_waits_for_a_server_whose_program_can_no_longer_be_read() {
        let mut world = serving_on_the_cpu(&[&[8000]]);
        world.processes.program_fails = Some(1);
        let (result, events) = world.down();
        assert_eq!(warnings(&events), 1, "{events:?}");
        assert!(
            result.as_ref().is_err_and(|err| {
                let refused = err.to_string();
                refused.contains(": PID 8000 (llama-server); ") && refused.contains("`kill 8000`")
            }),
            "{result:?}"
        );
    }

    /// Beside [`serving_on_the_cpu`], a server of a build the user runs by
    /// hand, PID 9000, which takes the GPU while the gateway stops.
    fn beside_one_run_by_hand(guarded: &[&[u32]]) -> World {
        let mut world = serving_on_the_cpu(guarded);
        world
            .processes
            .spawned(&[(9000, "llama-server", USER_SYSTEMD)]);
        world.processes.programs.insert(9000, BUILD.into());
        let desktop = gpu_running(&[(777, "Xorg", 50)]);
        let by_hand = gpu_running(&[(777, "Xorg", 50), (9000, "llama-server", 21094)]);
        world.gpu = ScriptedGpu::new(vec![desktop, by_hand]);
        world
    }

    #[test]
    fn down_waits_for_no_server_the_user_runs_by_hand() {
        let world = beside_one_run_by_hand(&[&[8000], &[]]);
        let Down::Stopped { released, .. } = world.down().0.unwrap() else {
            panic!("the gateway ran");
        };
        assert_eq!(released, [on_the_cpu(8000)]);

        let mut world = beside_one_run_by_hand(&[&[]]);
        world.gateway.liveness = Some(Liveness::Exited);
        let (result, events) = world.down();
        assert_eq!(result.unwrap(), Down::NotRunning);
        assert_eq!(events.len(), 1, "{events:?}");
    }

    #[test]
    fn down_names_what_a_gateway_already_gone_left() {
        let mut world = left_on_the_cpu();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Exited);
        let (result, events) = world.down();
        assert_eq!(result.unwrap(), Down::NotRunning);
        assert_eq!(
            events[1],
            Event::Warning(
                "processes an earlier gateway left still run: PID 8000 (llama-server); ai-ctl \
                 never stops a backend itself: end them with `kill 8000`"
                    .into()
            )
        );
    }

    #[test]
    fn a_failed_up_names_the_servers_its_gateway_left() {
        let silent = |world: &mut World| world.api = FakeApi::silent();
        let exits = |world: &mut World| world.gateway.exits_after = Some(0);
        for fail in [silent as fn(&mut World), exits] {
            let mut world = left_on_the_cpu();
            // Not in its scope yet when the gateway ends.
            world.processes.guarded = RefCell::new([vec![], vec![], vec![8000]].into());
            fail(&mut world);
            let failed = message(world.up().0);
            assert!(
                failed.contains(
                    "processes it started still run: PID 8000 (llama-server); ai-ctl never stops \
                     a backend itself: end them with `kill 8000`"
                ),
                "{failed}"
            );
        }
    }

    #[test]
    fn status_warns_when_it_cannot_tell_whether_a_gateway_started_meanwhile() {
        let mut world = left_on_the_cpu();
        world.gateway.record_fails = Some(1);
        let (_, events) = world.status();
        assert_eq!(
            events,
            [Event::Warning(
                "cannot tell whether a gateway started meanwhile (cannot read \
                 /state/gateway/gateway.json: Permission denied (os error 13)); the processes \
                 said to be left may be its own"
                    .into()
            )]
        );
    }

    #[test]
    fn a_running_gateway_whose_model_can_no_longer_be_read_is_refused_after_the_reason() {
        let mut parts = inventory_parts("/models");
        parts.models.push(embedding_model());
        let mut world = World::new();
        world.inventory = FakeInventory(Ok(Some(Inventory::new(parts).unwrap())));
        *world.gateway.record.borrow_mut() = Some(record(1234));
        *world.gateway.config.borrow_mut() = Some(world.config());
        let mut lifecycle = world.lifecycle();
        lifecycle.configurator.digests = &UnreadableFiles;
        let mut events = Vec::new();
        let refused = message(lifecycle.up(false, &mut |event| events.push(event)));
        assert_eq!(events, [Event::Warning(UNIDENTIFIED.into())]);
        assert!(
            refused.contains("the inventory, the files of the models that embed,"),
            "{refused}"
        );
    }

    #[test]
    fn a_program_in_another_container_is_none_of_a_builds() {
        let mut world = left_behind();
        world.containers.running = vec![7000];
        world.processes.programs.insert(6000, BUILD.into());
        assert_eq!(
            abandoned(&world.status().0.unwrap().leftovers),
            [llama_server(5000)]
        );
    }

    #[test]
    fn the_name_of_a_server_on_the_cpu_cannot_drive_the_terminal() {
        let mut world = left_on_the_cpu();
        world
            .processes
            .programs
            .insert(8000, format!("{BUILD}\u{1b}[2K").into());
        let status = world.status().0.unwrap();
        assert_eq!(status.leftovers[0].process.name, "llama-server\\u001B[2K");
    }

    #[test]
    fn a_gateway_recorded_while_status_reads_the_machine_owns_its_server() {
        struct RecordedMeanwhile<'a>(&'a FakeGateway);
        impl GpuProbe for RecordedMeanwhile<'_> {
            fn gpu(&self) -> Probed<Gpu> {
                *self.0.record.borrow_mut() = Some(record(1234));
                Probed::Found(gpu())
            }
        }
        let world = serving_on_the_cpu(&[&[8000]]);
        *world.gateway.record.borrow_mut() = None;
        let mut lifecycle = world.lifecycle();
        let gpu = RecordedMeanwhile(&world.gateway);
        lifecycle.configurator.gpu = &gpu;
        let status = lifecycle.status(&mut |_| {}).unwrap();
        assert!(status.leftovers.is_empty(), "{:?}", status.leftovers);
        assert_eq!(status.gateway.unwrap().pid, 1234);
    }

    #[test]
    fn a_server_left_on_the_cpu_is_seen_when_the_gpu_cannot_be_read() {
        let mut world = left_on_the_cpu();
        world.gpu = ScriptedGpu::new(vec![Probed::Failed("NVML: GPU is lost".into())]);
        assert_eq!(
            abandoned(&world.status().0.unwrap().leftovers),
            [on_the_cpu(8000)]
        );
    }

    #[test]
    fn down_fails_when_the_servers_can_no_longer_be_listed() {
        let mut world = serving_on_the_cpu(&[&[8000]]);
        world.processes.guarded_fails = Some(1);
        let error = message(world.down().0);
        assert!(
            error.starts_with("cannot tell whether the gateway's servers have ended: "),
            "{error}"
        );
    }

    #[test]
    fn down_waits_for_the_processes_of_the_gateways_containers() {
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.containers.running = vec![6000];
        world
            .processes
            .spawned(&[(6000, "llama-server", 5990), (5990, "conmon", USER_SYSTEMD)]);
        world.gpu = ScriptedGpu::new(vec![
            gpu_running(&[(777, "Xorg", 50), (6000, "llama-server", 21094)]),
            gpu_running(&[(777, "Xorg", 50)]),
        ]);
        let (result, _) = world.down();
        assert_eq!(
            result.unwrap(),
            Down::Stopped {
                pid: 1234,
                released: vec![llama_server(6000)],
            }
        );
    }

    #[test]
    fn down_without_a_gateway_does_nothing() {
        let world = World::new();
        let (result, events) = world.down();
        assert_eq!(result.unwrap(), Down::NotRunning);
        assert!(events.is_empty());
        assert_eq!(world.api.unloads.get(), 0);
        assert!(world.gateway.signals.borrow().is_empty());
    }

    #[test]
    fn down_removes_a_stale_record_and_signals_nothing() {
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Reused(Some("/usr/bin/bash".into())));
        let (result, events) = world.down();
        assert_eq!(result.unwrap(), Down::NotRunning);
        assert_eq!(
            events,
            [Event::Forgotten {
                pid: 1234,
                liveness: Liveness::Reused(Some("/usr/bin/bash".into())),
            }]
        );
        assert!(world.gateway.signals.borrow().is_empty());
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
    }

    #[test]
    fn a_failed_unload_still_stops_the_gateway() {
        let mut world = serving(0);
        world.api.unload_fails = true;
        let (result, events) = world.down();
        assert!(matches!(result.unwrap(), Down::Stopped { .. }));
        assert_eq!(
            events[1],
            Event::Warning(
                "cannot unload the models (connection reset); stopping the gateway stops them"
                    .into()
            )
        );
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate]
        );
    }

    #[test]
    fn a_gateway_that_outlives_sigterm_is_killed_by_down() {
        let mut world = serving(0);
        world.gateway.stubborn = true;
        let start = now();
        let (result, events) = world.down();
        assert!(matches!(result.unwrap(), Down::Stopped { .. }));
        // SIGKILL comes no sooner than llama-swap's own stop ends.
        assert!(now() - start >= Duration::from_secs(35));
        assert!(events.contains(&Event::Killing { pid: 1234 }));
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate, Signal::Kill]
        );
    }

    #[test]
    fn a_gateway_that_outlives_sigkill_keeps_its_record() {
        let mut world = serving(0);
        world.gateway.immortal = true;
        assert_eq!(message(world.down().0), "PID 1234 still runs after SIGKILL");
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(1234)));
    }

    #[test]
    fn a_stopping_gateway_is_checked_soon_then_every_100_ms() {
        let world = serving(0);
        // llama-swap ends a millisecond or two after SIGTERM: the checks
        // come 5, 10, 20, 40 and 80 ms apart, then every 100 ms.
        world.gateway.lingers.set(7);
        let start = now();
        assert!(matches!(world.down().0.unwrap(), Down::Stopped { .. }));
        assert_eq!(now() - start, Duration::from_millis(355));
    }

    #[test]
    fn the_waits_after_each_signal_end_on_their_deadlines() {
        let mut world = serving(0);
        world.gateway.immortal = true;
        let start = now();
        assert_eq!(message(world.down().0), "PID 1234 still runs after SIGKILL");
        // 40 s after SIGTERM and 5 s after SIGKILL, though the checks'
        // pauses divide neither.
        assert_eq!(now() - start, Duration::from_secs(45));
    }

    #[test]
    fn a_signal_that_cannot_be_sent_ends_down_at_once() {
        let mut world = serving(0);
        world.gateway.signal_fails = true;
        let start = now();
        assert_eq!(
            message(world.down().0),
            "kill -s TERM 1234: kill: sending signal to 1234 failed: Operation not permitted"
        );
        assert_eq!(now() - start, Duration::ZERO);
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(1234)));
    }

    #[test]
    fn a_process_left_on_the_gpu_is_named_not_killed() {
        let world = serving(1000);
        assert_eq!(
            message(world.down().0),
            "the gateway stopped, but its processes still run or hold GPU memory after 30 s: \
             PID 5000 (llama-server, 21094 MiB); ai-ctl never stops a backend itself: end them \
             with `kill 5000`"
        );
        assert_eq!(
            world.gateway.signals.borrow().as_slice(),
            [Signal::Terminate]
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
    }

    #[test]
    fn a_slow_gpu_reading_does_not_stretch_the_release_wait() {
        let mut world = serving(1000);
        world.gpu.read_time = Duration::from_millis(28);
        let start = now();
        let message = message(world.down().0);
        // `down`'s reading before the wait, the wait, and its last reading,
        // which starts at the deadline.
        assert_eq!(now() - start, Duration::from_millis(28 + 30_000 + 28));
        assert!(message.contains("after 30 s"), "{message}");
    }

    #[test]
    fn down_stops_the_gateway_even_when_the_gpu_cannot_be_read() {
        let mut world = serving(0);
        world.gpu = ScriptedGpu::new(vec![Probed::Failed("NVML: driver not loaded".into())]);
        let (result, events) = world.down();
        assert_eq!(
            result.unwrap(),
            Down::Stopped {
                pid: 1234,
                released: vec![],
            }
        );
        assert_eq!(
            events.last(),
            Some(&Event::Warning(
                "a container left on the GPU is not seen: cannot read the GPU: NVML: driver not \
                 loaded"
                    .into()
            ))
        );
    }

    #[test]
    fn a_record_down_cannot_remove_is_a_warning_once_the_gateway_stopped() {
        let mut world = serving(0);
        world.gateway.forget_fails = true;
        let (result, events) = world.down();
        assert_eq!(
            result.map_err(|err| format!("{err:#}")),
            Ok(Down::Stopped {
                pid: 1234,
                released: vec![llama_server(5000)],
            })
        );
        assert!(
            events.contains(&Event::Warning(
                "the gateway stopped, but its record cannot be removed (cannot remove \
                 /state/gateway/gateway.json: Read-only file system (os error 30))"
                    .into()
            )),
            "{events:?}"
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(1234)));
    }

    #[test]
    fn a_stale_record_that_cannot_be_removed_reads_as_no_gateway() {
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Exited);
        world.gateway.forget_fails = true;
        let (result, events) = world.status();
        assert_eq!(
            result
                .map(|status| status.gateway)
                .map_err(|err| format!("{err:#}")),
            Ok(None)
        );
        assert_eq!(
            events,
            [Event::Warning(
                "the gateway recorded with PID 1234 no longer runs, but its record cannot be \
                 removed (cannot remove /state/gateway/gateway.json: Read-only file system \
                 (os error 30))"
                    .into()
            )]
        );
    }

    #[test]
    fn down_fails_when_the_gpu_is_lost_while_its_memory_is_released() {
        let both = gpu_running(&[(777, "Xorg", 50), (5000, "llama-server", 21094)]);
        for (lost, expected) in [
            (
                Probed::Missing,
                "cannot wait for the GPU's memory to be released: no NVIDIA GPU found; \
                 run `ai-ctl doctor`",
            ),
            (
                Probed::Failed("NVML: GPU is lost".into()),
                "cannot wait for the GPU's memory to be released: cannot read the GPU: \
                 NVML: GPU is lost",
            ),
        ] {
            let mut world = serving(0);
            world.gpu = ScriptedGpu::new(vec![both.clone(), lost]);
            assert_eq!(message(world.down().0), expected);
            assert_eq!(
                world.gateway.signals.borrow().as_slice(),
                [Signal::Terminate]
            );
            assert_eq!(world.gateway.record.borrow().as_ref(), None);
        }
    }

    #[test]
    fn containers_that_cannot_be_listed_are_left_out_with_a_warning() {
        let mut world = serving(0);
        world.containers.pids_fails = true;
        // Another container's process, under its conmon.
        world
            .processes
            .spawned(&[(6000, "llama-server", 5990), (5990, "conmon", USER_SYSTEMD)]);
        let other = (6000, "llama-server", 21094);
        world.gpu = ScriptedGpu::new(vec![
            gpu_running(&[(777, "Xorg", 50), (5000, "llama-server", 21094), other]),
            gpu_running(&[(777, "Xorg", 50), other]),
        ]);
        let (result, events) = world.down();
        assert_eq!(
            result.unwrap(),
            Down::Stopped {
                pid: 1234,
                released: vec![llama_server(5000)],
            }
        );
        assert_eq!(
            events[0],
            Event::Warning(
                "cannot list ai-ctl's containers (podman ps --filter name=ai-ctl-: cannot \
                 connect to the storage); leaving their processes out"
                    .into()
            )
        );
    }

    #[test]
    fn parents_that_cannot_be_read_are_left_out_with_a_warning() {
        let mut world = serving(0);
        world.processes.stat_fails = true;
        let (result, events) = world.down();
        assert_eq!(
            result.unwrap(),
            Down::Stopped {
                pid: 1234,
                released: vec![],
            }
        );
        let warning = |pid: u32| {
            Event::Warning(format!(
                "cannot read the parent of PID {pid} (cannot read /proc/{pid}/stat: Too many \
                 open files (os error 24)); leaving the processes above it out"
            ))
        };
        assert_eq!(events[..2], [warning(777), warning(5000)]);
    }

    #[test]
    fn a_cgroup_that_cannot_be_read_is_left_out_with_a_warning() {
        let mut world = left_behind();
        world.processes.in_container_fails = true;
        let (result, events) = world.status();
        // The container's process is known by its conmon.
        assert_eq!(
            abandoned(&result.unwrap().leftovers),
            [llama_server(5000), llama_server(6000)]
        );
        let warning = |pid: u32| {
            Event::Warning(format!(
                "cannot read the cgroup of PID {pid} (cannot read /proc/{pid}/cgroup: Too many \
                 open files (os error 24)); leaving it out of ai-ctl's containers"
            ))
        };
        let warnings: Vec<Event> = events
            .into_iter()
            .filter(|event| matches!(event, Event::Warning(_)))
            .collect();
        assert_eq!(warnings, [warning(777), warning(5000)]);
    }

    #[test]
    fn an_idle_gpu_asks_podman_nothing() {
        let mut world = World::new();
        world
            .processes
            .spawned(&[(777, "gnome-shell", USER_SYSTEMD)]);
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[(777, "gnome-shell", 50)])]);
        let status = world.status().0.unwrap();
        assert!(status.leftovers.is_empty());
        assert_eq!(world.containers.listed.get(), 0);

        // Nor beside a gateway whose processes are all its own.
        let world = serving(0);
        world.down().0.unwrap();
        assert_eq!(world.containers.listed.get(), 0);
    }

    #[test]
    fn a_container_whose_conmon_is_gone_is_found_by_its_cgroup() {
        let mut world = left_behind();
        world.processes.spawned(&[(6000, "llama-server", 1)]);
        world.processes.contained = vec![6000];
        let status = world.status().0.unwrap();
        assert_eq!(
            abandoned(&status.leftovers),
            [llama_server(5000), llama_server(6000)]
        );
    }

    #[test]
    fn another_containers_process_is_not_ai_ctls() {
        let mut world = left_behind();
        world.containers.running = vec![7000];
        let status = world.status().0.unwrap();
        assert_eq!(abandoned(&status.leftovers), [llama_server(5000)]);
        assert_eq!(world.containers.listed.get(), 1);
    }

    /// A container's server on the GPU, PID 6000, under a llama-swap of its
    /// own, PID 7000, each at a path of the container that names one of
    /// ai-ctl's stores.
    fn beside_a_containers_llama_swap() -> World {
        let mut world = World::new();
        world.processes.spawned(&[
            (5990, "conmon", USER_SYSTEMD),
            (7000, "llama-swap", 5990),
            (6000, "llama-server", 7000),
        ]);
        world.processes.programs =
            BTreeMap::from([(7000, SWAP_BINARY.into()), (6000, BUILD.into())]);
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[(6000, "llama-server", 21094)])]);
        world
    }

    #[test]
    fn a_llama_swap_in_anothers_container_is_no_other_gateway() {
        // Its cgroup names the container, or not, as with `--cgroups=disabled`.
        for contained in [vec![6000, 7000], vec![]] {
            let mut world = beside_a_containers_llama_swap();
            world.processes.contained = contained.clone();
            assert_eq!(world.status().0.unwrap().leftovers, [], "{contained:?}");
        }
    }

    #[test]
    fn a_llama_swap_in_ai_ctls_container_hides_no_server_from_down() {
        let mut world = beside_a_containers_llama_swap();
        world.containers.running = vec![7000];
        *world.gateway.record.borrow_mut() = Some(record(1234));
        assert_eq!(
            message(world.down().0),
            "the gateway stopped, but its processes still run or hold GPU memory after 30 s: PID \
             6000 (llama-server, 21094 MiB); ai-ctl never stops a backend itself: end them with \
             `kill 6000`"
        );
    }

    #[test]
    fn a_loop_of_parents_ends_the_walk() {
        let mut world = serving(0);
        world
            .processes
            .spawned(&[(5000, "llama-server", 5001), (5001, "loop", 5000)]);
        let held = world.status().0.unwrap().gateway.unwrap().held;
        assert!(held.is_empty());
    }

    #[test]
    fn the_walk_ends_below_pid_1() {
        let mut world = World::new();
        world
            .processes
            .spawned(&[(5000, "llama-server", 1), (1, "systemd", 0)]);
        let chain = world.lifecycle().inspector().ancestry(5000, &mut |_| {});
        assert_eq!(chain, [(5000, Some("llama-server".into()))]);
    }

    /// `systemd --user`, under which a killed gateway's processes and the
    /// containers' conmon run.
    const USER_SYSTEMD: u32 = 4571;

    /// A native model of the build store.
    const BUILD: &str = "/data/builds/llama.cpp/b11538/llama-server";

    fn model(id: &str, state: &str) -> RunningModel {
        RunningModel {
            id: id.into(),
            state: state.into(),
            proxy: None,
            loaded: None,
        }
    }

    #[test]
    fn status_reports_the_gateway_its_models_and_its_gpu_memory() {
        // Generating the configuration below reads the GPU once.
        let mut world = serving(1);
        *world.gateway.config.borrow_mut() = Some(world.config());
        world.api.models = Some(vec![model("qwen3.8-27b", "ready")]);
        let (result, events) = world.status();
        assert_eq!(
            result.unwrap(),
            Status {
                gateway: Some(Serving {
                    pid: 1234,
                    listen: listen(),
                    models: Some(vec![model("qwen3.8-27b", "ready")]),
                    configuration: Configuration::Current,
                    held: vec![llama_server(5000)],
                }),
                gpu: Some(GpuMemory {
                    used_mib: 16,
                    usable_mib: 24075,
                }),
                leftovers: vec![],
                hold: None,
            }
        );
        assert!(events.is_empty());
        // Once for the configuration above, once for `status`.
        assert_eq!(world.gpu.reads.get(), 2);
        assert!(world.gateway.signals.borrow().is_empty());
    }

    #[test]
    fn status_reads_whether_each_ready_models_server_holds_its_model() {
        let at = |port: u16| SocketAddr::from(([127, 0, 0, 1], port));
        let on = |id: &str, state: &str, port: u16| RunningModel {
            proxy: Some(at(port)),
            ..model(id, state)
        };
        let mut world = serving(1);
        *world.gateway.config.borrow_mut() = Some(world.config());
        world.api.models = Some(vec![
            on("qwen3.8-27b-basalt", "ready", 5801),
            on("qwen3.8-27b-llama", "ready", 5802),
            on("qwen4-35b-a3b-basalt", "starting", 5803),
            model("whisper", "ready"),
            on("flux", "ready", 5804),
        ]);
        world.api.loaded = BTreeMap::from([(at(5801), false), (at(5803), false)]);
        world.api.model_loaded_fails = Some(at(5804));
        let (result, events) = world.status();
        let models = result.unwrap().gateway.unwrap().models.unwrap();
        let loaded: Vec<(&str, Option<bool>)> = models
            .iter()
            .map(|model| (model.id.as_str(), model.loaded))
            .collect();
        assert_eq!(
            loaded,
            [
                ("qwen3.8-27b-basalt", Some(false)),
                ("qwen3.8-27b-llama", None),
                ("qwen4-35b-a3b-basalt", None),
                ("whisper", None),
                ("flux", None),
            ]
        );
        // Neither a model still starting nor one with no address is asked.
        assert_eq!(*world.api.asked.borrow(), [at(5801), at(5802), at(5804)]);
        assert_eq!(
            events,
            [Event::Warning(
                "cannot tell whether flux holds its model (GET http://127.0.0.1:5804/health: \
                 timed out)"
                    .into()
            )]
        );
    }

    #[test]
    fn status_reports_a_gateway_killed_outside_ai_ctl_as_stopped_and_removes_its_record() {
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Exited);
        let (result, events) = world.status();
        let status = result.unwrap();
        assert_eq!(status.gateway, None);
        assert_eq!(
            events,
            [Event::Forgotten {
                pid: 1234,
                liveness: Liveness::Exited,
            }]
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), None);
        assert_eq!(world.api.calls.get(), 0);
    }

    #[test]
    fn up_and_down_wait_for_no_one() {
        let mut world = World::new();
        world.gateway.locked = true;
        // The one that holds the lock may set a hold: it is read after.
        *world.gateway.hold.borrow_mut() = Some(hold());
        assert_eq!(
            message(world.up().0),
            "another ai-ctl is stopping the gateway"
        );
        assert_eq!(world.gateway.started.get(), 0);
        let mut world = serving(0);
        world.gateway.locked = true;
        assert_eq!(
            message(world.down().0),
            "another ai-ctl is stopping the gateway"
        );
        assert!(world.gateway.signals.borrow().is_empty());
        assert_eq!(world.api.unloads.get(), 0);
    }

    #[test]
    fn each_holder_of_the_lock_says_what_it_does() {
        let world = World::new();
        world.up().0.unwrap();
        assert_eq!(*world.gateway.locks.borrow(), ["starting the gateway"]);
        let world = serving(0);
        world.down().0.unwrap();
        assert_eq!(*world.gateway.locks.borrow(), ["stopping the gateway"]);
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Exited);
        world.status().0.unwrap();
        assert_eq!(
            *world.gateway.locks.borrow(),
            ["removing the record of a gateway that stopped"]
        );
    }

    #[test]
    fn status_observes_while_another_ai_ctl_holds_the_lock() {
        let mut world = serving(0);
        world.gateway.locked = true;
        let (result, _) = world.status();
        assert_eq!(result.unwrap().gateway.unwrap().pid, 1234);
    }

    #[test]
    fn status_leaves_a_stale_record_to_the_ai_ctl_that_holds_the_lock() {
        let mut world = World::new();
        world.gateway.locked = true;
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Exited);
        let (result, events) = world.status();
        assert_eq!(result.unwrap().gateway, None);
        assert_eq!(
            events,
            [Event::Warning(
                "the gateway recorded with PID 1234 no longer runs; its record is left in place \
                 (another ai-ctl is stopping the gateway)"
                    .into()
            )]
        );
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(1234)));
    }

    #[test]
    fn inspecting_reports_a_stale_record_and_leaves_it() {
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Reused(Some("/usr/bin/bash".into())));
        let mut events = Vec::new();
        let inspection = world
            .lifecycle()
            .inspector()
            .inspect(&Probed::Found(gpu()), &mut |event| events.push(event))
            .unwrap();
        assert_eq!(inspection.status.gateway, None);
        assert_eq!(
            inspection.stale,
            Some((1234, Liveness::Reused(Some("/usr/bin/bash".into()))))
        );
        assert!(events.is_empty());
        assert_eq!(world.gateway.record.borrow().as_ref(), Some(&record(1234)));
    }

    #[test]
    fn status_tells_a_gateway_running_on_an_older_configuration() {
        let world = serving(0);
        *world.gateway.config.borrow_mut() = Some("models: {}\n".into());
        let gateway = world.status().0.unwrap().gateway.unwrap();
        assert_eq!(gateway.configuration, Configuration::Outdated);
    }

    #[test]
    fn status_without_the_gateways_api_or_the_gpu_still_reports_it_running() {
        let mut world = serving(0);
        world.api.models = None;
        world.gpu = ScriptedGpu::new(vec![Probed::Failed("NVML: driver not loaded".into())]);
        let (result, events) = world.status();
        let status = result.unwrap();
        let gateway = status.gateway.unwrap();
        assert_eq!((gateway.pid, gateway.models), (1234, None));
        assert!(gateway.held.is_empty());
        assert_eq!(
            gateway.configuration,
            Configuration::Unknown(
                "cannot size the models to the GPU's memory: cannot read the GPU: \
                 NVML: driver not loaded"
                    .into()
            )
        );
        assert_eq!(status.gpu, None);
        assert_eq!(
            events,
            [
                Event::Warning(
                    "the GPU's memory is left out: cannot read the GPU: NVML: driver not loaded"
                        .into()
                ),
                Event::Warning(
                    "cannot list the gateway's models \
                     (GET http://127.0.0.1:8080/running: timed out)"
                        .into()
                ),
            ]
        );
    }

    /// No gateway runs; on the GPU, Xorg, a native model and a container's
    /// process a killed gateway left.
    fn left_behind() -> World {
        let mut world = World::new();
        world.processes.programs = BTreeMap::from([
            (777, "/usr/bin/Xorg".into()),
            (5000, BUILD.into()),
            (6000, "/app/llama-server".into()),
        ]);
        world.containers.running = vec![6000];
        world.processes.spawned(&[
            (777, "Xorg", 1),
            (5000, "llama-server", USER_SYSTEMD),
            (6000, "llama-server", 5990),
            (5990, "conmon", USER_SYSTEMD),
        ]);
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[
            (777, "Xorg", 50),
            (5000, "llama-server", 21094),
            (6000, "llama-server", 21094),
        ])]);
        world
    }

    #[test]
    fn status_lists_the_processes_a_killed_gateway_left_on_the_gpu() {
        let world = left_behind();
        let status = world.status().0.unwrap();
        assert_eq!(status.gateway, None);
        assert_eq!(
            abandoned(&status.leftovers),
            [llama_server(5000), llama_server(6000)]
        );
    }

    /// A server of each kind on the GPU, beside Xorg, each run by `parent`
    /// from its project's build; the servers as the GPU reports them.
    fn servers_of_every_kind(world: &mut World, parent: u32) -> Vec<GpuProcess> {
        let servers = [
            (5000, "llama-server", BUILD, 9120),
            (
                5001,
                "whisper-server",
                "/data/builds/whisper.cpp/v1.9.5/whisper-server",
                2252,
            ),
            (
                5002,
                "sd-server",
                "/data/builds/stable-diffusion.cpp/master-1024-77b72a2/sd-server",
                8400,
            ),
            (
                5003,
                "audiocpp_server",
                "/data/builds/audio.cpp/v0.9.3/audiocpp_server",
                4700,
            ),
        ];
        let mut on_gpu = vec![(777, "Xorg", 50)];
        world.processes.spawned(&[(777, "Xorg", 1)]);
        for (pid, name, program, mib) in servers {
            world.processes.spawned(&[(pid, name, parent)]);
            world.processes.programs.insert(pid, program.into());
            on_gpu.push((pid, name, mib));
        }
        let reading = gpu_running(&on_gpu);
        let processes = reading.found().unwrap().processes[1..].to_vec();
        world.gpu = ScriptedGpu::new(vec![reading]);
        processes
    }

    #[test]
    fn status_counts_a_server_of_every_kind_among_the_gateways_processes() {
        let mut world = serving(0);
        let servers = servers_of_every_kind(&mut world, 1234);
        let models = vec![
            model("qwen3.6-35b-a3b", "ready"),
            model("whisper-large-v3-turbo", "ready"),
            model("flux-3-image-klein", "starting"),
            model("qwen3-tts", "ready"),
        ];
        world.api.models = Some(models.clone());
        let status = world.status().0.unwrap();
        let gateway = status.gateway.unwrap();
        assert_eq!(gateway.models, Some(models));
        assert_eq!(gateway.held, servers);
        assert!(status.leftovers.is_empty());
    }

    #[test]
    fn status_lists_a_server_of_every_kind_a_killed_gateway_left() {
        let mut world = World::new();
        let servers = servers_of_every_kind(&mut world, USER_SYSTEMD);
        let status = world.status().0.unwrap();
        assert_eq!(status.gateway, None);
        assert_eq!(abandoned(&status.leftovers), servers);
    }

    #[test]
    fn a_program_that_cannot_be_read_is_left_out_with_a_warning() {
        let mut world = left_behind();
        world.processes.program_fails = Some(0);
        let (result, events) = world.status();
        // The container's process is known without its program.
        assert_eq!(abandoned(&result.unwrap().leftovers), [llama_server(6000)]);
        let warning = |pid: u32| {
            Event::Warning(format!(
                "cannot read the program of PID {pid} (cannot read /proc/{pid}/exe: \
                 Too many open files (os error 24)); leaving it out"
            ))
        };
        let warnings: Vec<Event> = events
            .into_iter()
            .filter(|event| matches!(event, Event::Warning(_)))
            .collect();
        assert_eq!(warnings, [warning(777), warning(5000)]);
    }

    #[test]
    fn a_removed_build_still_running_is_left_behind_too() {
        let mut world = left_behind();
        world
            .processes
            .programs
            .insert(5000, format!("{BUILD} (deleted)").into());
        assert!(
            world
                .status()
                .0
                .unwrap()
                .leftovers
                .contains(&leftover(5000, None))
        );
    }

    #[test]
    fn beside_a_running_gateway_only_another_gateways_build_is_left_behind() {
        let mut world = left_behind();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world
            .processes
            .spawned(&[(5000, "llama-server", 1234), (5100, "llama-server", 1)]);
        world.processes.programs.insert(5100, BUILD.into());
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[
            (5000, "llama-server", 21094),
            (5100, "llama-server", 21094),
            (6000, "llama-server", 21094),
        ])]);
        let status = world.status().0.unwrap();
        assert_eq!(abandoned(&status.leftovers), [llama_server(5100)]);
        assert_eq!(
            status.gateway.unwrap().held,
            [llama_server(5000), llama_server(6000)]
        );
    }

    /// Another gateway, the llama-swap PID 7000 of `program`, whose model on
    /// the GPU, PID 5000, the guard started; beside it, PID 5100, which a
    /// killed gateway left.
    fn beside_another_gateway(program: Option<&str>) -> World {
        let mut world = World::new();
        world.processes.spawned(&[
            (7000, "llama-swap", USER_SYSTEMD),
            (5000, "llama-server", 7000),
            (5100, "llama-server", USER_SYSTEMD),
        ]);
        world.processes.programs = BTreeMap::from([(5000, BUILD.into()), (5100, BUILD.into())]);
        if let Some(program) = program {
            world.processes.programs.insert(7000, program.into());
        }
        world.processes.guarded = RefCell::new([vec![5000, 5100]].into());
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[
            (5000, "llama-server", 21094),
            (5100, "llama-server", 21094),
        ])]);
        world
    }

    fn leftover(pid: u32, other_gateway: Option<u32>) -> Leftover {
        Leftover {
            process: llama_server(pid),
            other_gateway,
        }
    }

    #[test]
    fn a_server_another_gateway_runs_is_told_from_one_a_gateway_left() {
        // The release it runs may have been removed since.
        for program in [SWAP_BINARY, "/data/llama-swap/v286/llama-swap (deleted)"] {
            let world = beside_another_gateway(Some(program));
            assert_eq!(
                world.status().0.unwrap().leftovers,
                [leftover(5000, Some(7000)), leftover(5100, None)],
                "{program}"
            );
            // Beside the recorded gateway too.
            *world.gateway.record.borrow_mut() = Some(record(1234));
            assert_eq!(
                world.status().0.unwrap().leftovers,
                [leftover(5000, Some(7000)), leftover(5100, None)],
                "{program}"
            );
        }
    }

    #[test]
    fn only_a_living_llama_swap_ai_ctl_installed_is_another_gateway() {
        // One installed by hand, then one that has exited.
        for program in [Some("/usr/bin/llama-swap"), None] {
            let world = beside_another_gateway(program);
            assert_eq!(
                world.status().0.unwrap().leftovers,
                [leftover(5000, None), leftover(5100, None)],
                "{program:?}"
            );
        }
    }

    /// [`beside_another_gateway`], that gateway run from the shell of a
    /// container that shares the host's processes and home: its llama-swap
    /// and the model the guard started run under that shell's conmon.
    fn beside_a_gateway_run_from_a_container(program: Option<&str>) -> World {
        let mut world = beside_another_gateway(program);
        world
            .processes
            .spawned(&[(5990, "conmon", USER_SYSTEMD), (7000, "llama-swap", 5990)]);
        world.processes.guarded = RefCell::new([vec![5000]].into());
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[(5000, "llama-server", 21094)])]);
        world
    }

    #[test]
    fn status_names_the_gateway_of_a_server_the_guard_started_under_a_conmon() {
        let world = beside_a_gateway_run_from_a_container(Some(SWAP_BINARY));
        assert_eq!(
            world.status().0.unwrap().leftovers,
            [leftover(5000, Some(7000))]
        );
    }

    #[test]
    fn up_refuses_to_start_beside_a_gateway_run_under_a_conmon() {
        let world = beside_a_gateway_run_from_a_container(Some(SWAP_BINARY));
        let refused = world.up().0.map_err(|err| format!("{err:#}"));
        assert!(
            refused
                .as_ref()
                .is_err_and(|refused| refused.starts_with("another gateway runs PID 5000 ")),
            "{refused:?}"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn down_gives_no_kill_for_the_server_of_a_gateway_run_under_a_conmon() {
        let world = beside_a_gateway_run_from_a_container(Some(SWAP_BINARY));
        let (result, events) = world.down();
        assert_eq!(result.unwrap(), Down::NotRunning);
        assert_eq!(
            events,
            [Event::Warning(
                "another gateway runs PID 5000 (llama-server, 21094 MiB) under llama-swap PID \
                 7000; ai-ctl stops no other gateway than its own"
                    .into()
            )]
        );
    }

    #[test]
    fn a_server_the_guard_started_is_left_over_under_a_conmon_too() {
        // Its gateway, run by hand or gone, is no llama-swap ai-ctl installed.
        let world = beside_a_gateway_run_from_a_container(None);
        assert_eq!(world.status().0.unwrap().leftovers, [leftover(5000, None)]);
        let refused = world.up().0.map_err(|err| format!("{err:#}"));
        assert!(
            refused
                .as_ref()
                .is_err_and(|refused| refused.contains("`kill 5000`")),
            "{refused:?}"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn down_waits_for_no_server_a_gateway_under_a_conmon_starts_meanwhile() {
        let mut world = serving_on_the_cpu(&[&[8000], &[8001]]);
        world.processes.spawned(&[
            (5990, "conmon", USER_SYSTEMD),
            (7000, "llama-swap", 5990),
            (8001, "llama-server", 7000),
        ]);
        world.processes.programs.insert(7000, SWAP_BINARY.into());
        world.processes.programs.insert(8001, BUILD.into());
        let down = world.down().0.map_err(|err| format!("{err:#}"));
        let Ok(Down::Stopped { released, .. }) = down else {
            panic!("{down:?}");
        };
        assert_eq!(released, [on_the_cpu(8000)]);
    }

    #[test]
    fn leftovers_are_named_by_what_became_of_their_gateway() {
        let leftovers = [
            leftover(5000, Some(7000)),
            leftover(5100, None),
            leftover(5200, Some(7001)),
            leftover(5300, Some(7000)),
        ];
        assert_eq!(abandoned(&leftovers), [llama_server(5100)]);
        assert_eq!(
            run_by_another_gateway(&leftovers).as_deref(),
            Some(
                "PID 5000 (llama-server, 21094 MiB), PID 5300 (llama-server, 21094 MiB) under \
                 llama-swap PID 7000, PID 5200 (llama-server, 21094 MiB) under llama-swap PID 7001"
            )
        );
        assert_eq!(run_by_another_gateway(&leftovers[1..2]), None);
    }

    #[test]
    fn up_refuses_to_start_beside_another_gateways_server_and_gives_no_kill_for_it() {
        let mut world = beside_another_gateway(Some(SWAP_BINARY));
        assert_eq!(
            message(world.up().0),
            "processes an earlier gateway left still run, and hold 21094 MiB of the GPU's memory: \
             PID 5100 (llama-server, 21094 MiB); another gateway runs PID 5000 (llama-server, \
             21094 MiB) under llama-swap PID 7000; a model started now would not find the memory \
             the inventory gives it, or its port, and ai-ctl never stops a backend itself: end \
             them with `kill 5100`, and wait until the other gateway stops, then run this `up` \
             again"
        );
        assert_eq!(world.gateway.started.get(), 0);

        world.processes.guarded = RefCell::new([vec![5000]].into());
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[(5000, "llama-server", 21094)])]);
        assert_eq!(
            message(world.up().0),
            "another gateway runs PID 5000 (llama-server, 21094 MiB) under llama-swap PID 7000; a \
             model started now would not find the memory the inventory gives it, or its port, and \
             ai-ctl stops no other gateway than its own: wait until the other gateway stops, then \
             run this `up` again"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn down_without_a_gateway_gives_no_kill_for_another_gateways_server() {
        let world = beside_another_gateway(Some(SWAP_BINARY));
        let (result, events) = world.down();
        assert_eq!(result.unwrap(), Down::NotRunning);
        assert_eq!(
            events,
            [
                Event::Warning(
                    "processes an earlier gateway left still run: PID 5100 (llama-server, 21094 \
                     MiB); ai-ctl never stops a backend itself: end them with `kill 5100`"
                        .into()
                ),
                Event::Warning(
                    "another gateway runs PID 5000 (llama-server, 21094 MiB) under llama-swap PID \
                     7000; ai-ctl stops no other gateway than its own"
                        .into()
                ),
            ]
        );
    }

    #[test]
    fn down_waits_for_no_server_another_gateway_starts_meanwhile() {
        let mut world = serving_on_the_cpu(&[&[8000], &[8001]]);
        world.processes.spawned(&[
            (7000, "llama-swap", USER_SYSTEMD),
            (8001, "llama-server", 7000),
        ]);
        world.processes.programs.insert(7000, SWAP_BINARY.into());
        world.processes.programs.insert(8001, BUILD.into());
        let Down::Stopped { released, .. } = world.down().0.unwrap() else {
            panic!("the gateway ran");
        };
        assert_eq!(released, [on_the_cpu(8000)]);
    }

    #[test]
    fn a_failed_up_says_nothing_of_a_server_another_gateway_started_meanwhile() {
        let mut world = left_on_the_cpu();
        world.processes.guarded = RefCell::new([vec![], vec![8000]].into());
        world.processes.spawned(&[
            (7000, "llama-swap", USER_SYSTEMD),
            (8000, "llama-server", 7000),
        ]);
        world.processes.programs.insert(7000, SWAP_BINARY.into());
        world.api = FakeApi::silent();
        let failed = message(world.up().0);
        assert!(!failed.contains("PID 8000"), "{failed}");
    }

    /// A model on the CPU that a killed gateway left, PID 8000, which the
    /// GPU lists nowhere, the desktop on the GPU.
    fn left_on_the_cpu() -> World {
        let mut world = World::new();
        world.processes.guarded = RefCell::new([vec![8000]].into());
        world.processes.programs =
            BTreeMap::from([(777, "/usr/bin/Xorg".into()), (8000, BUILD.into())]);
        world
            .processes
            .spawned(&[(777, "Xorg", 1), (8000, "llama-server", USER_SYSTEMD)]);
        world.gpu = ScriptedGpu::new(vec![gpu_running(&[(777, "Xorg", 50)])]);
        world
    }

    fn on_the_cpu(pid: u32) -> GpuProcess {
        GpuProcess {
            memory: None,
            ..llama_server(pid)
        }
    }

    #[test]
    fn a_server_a_killed_gateway_left_on_the_cpu_is_seen_and_keeps_up_from_starting() {
        let world = left_on_the_cpu();
        assert_eq!(
            abandoned(&world.status().0.unwrap().leftovers),
            [on_the_cpu(8000)]
        );
        let refused = message(world.up().0);
        assert!(
            refused.contains("PID 8000 (llama-server)") && refused.contains("`kill 8000`"),
            "{refused}"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn a_server_the_guard_started_is_left_over_only_outside_the_gateway_and_from_a_build() {
        let mut world = left_on_the_cpu();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.processes.spawned(&[
            (1234, "llama-swap", 1),
            (8000, "llama-server", 1234),
            (8100, "sh", USER_SYSTEMD),
        ]);
        world.processes.guarded = RefCell::new([vec![8000, 8100]].into());
        world.processes.programs.insert(8100, "/usr/bin/sh".into());
        let status = world.status().0.unwrap();
        assert!(status.leftovers.is_empty());
        assert!(status.gateway.unwrap().held.is_empty());
    }

    #[test]
    fn a_server_on_the_gpu_that_the_guard_started_is_listed_once() {
        let mut world = left_behind();
        world.processes.guarded = RefCell::new([vec![5000]].into());
        let status = world.status().0.unwrap();
        assert_eq!(
            abandoned(&status.leftovers),
            [llama_server(5000), llama_server(6000)]
        );
    }

    #[test]
    fn servers_that_cannot_be_listed_are_left_out_with_a_warning() {
        let mut world = left_behind();
        world.processes.guarded_fails = Some(0);
        let (result, events) = world.status();
        assert_eq!(
            abandoned(&result.unwrap().leftovers),
            [llama_server(5000), llama_server(6000)]
        );
        assert_eq!(
            events[0],
            Event::Warning(
                "cannot list the servers the guard started (cannot list the processes of /proc: \
                 Too many open files (os error 24)); one left on the CPU is not seen"
                    .into()
            )
        );
    }

    #[test]
    fn up_refuses_to_start_beside_processes_a_killed_gateway_left() {
        let world = left_behind();
        assert_eq!(
            message(world.up().0),
            "processes an earlier gateway left still run, and hold 42188 MiB of the GPU's memory: \
             PID 5000 (llama-server, 21094 MiB), PID 6000 (llama-server, 21094 MiB); a model \
             started now would not find the memory the inventory gives it, or its port, and \
             ai-ctl never stops a backend itself: end them with `kill 5000 6000`, then run \
             this `up` again"
        );
        assert_eq!(world.gateway.started.get(), 0);
    }

    #[test]
    fn the_log_is_printed_whole() {
        let world = World::new();
        *world.gateway.log.borrow_mut() = Some(b"[INFO] llama-swap listening\n".to_vec());
        let (result, out) = world.log(false);
        assert_eq!(result.unwrap(), LogEnd::Printed);
        assert_eq!(out, "[INFO] llama-swap listening\n");
    }

    #[test]
    fn a_log_longer_than_a_chunk_is_printed_whole() {
        let world = World::new();
        let long: Vec<u8> = (0..LOG_CHUNK + 10).map(|i| b'a' + (i % 26) as u8).collect();
        *world.gateway.log.borrow_mut() = Some(long.clone());
        let (result, out) = world.log(false);
        assert_eq!(result.unwrap(), LogEnd::Printed);
        assert_eq!(out.into_bytes(), long);
    }

    #[test]
    fn no_log_is_an_error_naming_up() {
        let mut world = World::new();
        assert_eq!(
            message(world.log(false).0),
            "no gateway log at /state/logs/gateway.log: the gateway has not run yet; \
             start it with `ai-ctl up`"
        );
        *world.gateway.hold.borrow_mut() = Some(hold());
        assert_eq!(
            message(world.log(false).0),
            "no gateway log at /state/logs/gateway.log: the gateway has not run yet; \
             start it with `ai-ctl up --lift-hold` once its hold may end (since 2026-10-09 18:02 \
             UTC: trial of an engine)"
        );
        world.gateway.hold_fails = true;
        assert_eq!(
            message(world.log(false).0),
            "no gateway log at /state/logs/gateway.log: the gateway has not run yet; \
             start it with `ai-ctl up --lift-hold` once its hold may end (cannot read \
             /state/gateway/hold.json: Permission denied (os error 13))"
        );
    }

    #[test]
    fn following_without_a_gateway_prints_the_log_and_ends() {
        let world = World::new();
        *world.gateway.log.borrow_mut() = Some(b"[INFO] shutdown complete\n".to_vec());
        let (result, out) = world.log(true);
        assert_eq!(result.unwrap(), LogEnd::NoGateway);
        assert_eq!(out, "[INFO] shutdown complete\n");
    }

    fn writing(changes: Vec<Logged>) -> World {
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        *world.gateway.log.borrow_mut() = Some(b"one\n".to_vec());
        world.gateway.writes = true;
        *world.gateway.writing.borrow_mut() = changes.into();
        world
    }

    #[test]
    fn following_prints_what_the_gateway_writes_until_it_stops() {
        let world = writing(vec![
            Logged::Appends("two\n"),
            Logged::Appends("three\n"),
            Logged::Appends("[INFO] shutdown complete\n"),
        ]);
        let (result, out) = world.log(true);
        assert_eq!(result.unwrap(), LogEnd::Stopped);
        assert_eq!(out, "one\ntwo\nthree\n[INFO] shutdown complete\n");
    }

    #[test]
    fn following_ends_when_a_new_log_replaces_the_old_one() {
        let world = writing(vec![
            Logged::Appends("two\n"),
            Logged::Appends("three\n"),
            Logged::Replaces("x\n"),
            Logged::Appends("never read\n"),
        ]);
        let (result, out) = world.log(true);
        assert_eq!(result.unwrap(), LogEnd::Replaced);
        assert_eq!(out, "one\ntwo\nthree\n");
    }

    #[test]
    fn a_log_whose_reader_has_gone_stops_at_once() {
        let world = writing(vec![Logged::Appends("two\n"), Logged::Appends("three\n")]);
        let error = world.lifecycle().log(true, &mut ClosedPipe).unwrap_err();
        assert_eq!(error.to_string(), "cannot write the log");
        assert!(broken_pipe(&error));
        // Nothing was followed.
        assert_eq!(world.gateway.writing.borrow().len(), 2);
    }

    #[test]
    fn a_models_log_streams_from_the_running_gateway() {
        let world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        let mut out = Vec::new();
        world
            .lifecycle()
            .model_log("qwen3.8-27b", &mut out)
            .unwrap();
        assert_eq!(out, b"srv  load_model: loading model\n");
        assert_eq!(
            world.api.streamed.borrow().as_slice(),
            [(listen(), "qwen3.8-27b".to_owned())]
        );
    }

    #[test]
    fn a_models_log_needs_a_running_gateway_and_a_model_id() {
        let world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        let mut out = Vec::new();
        assert_eq!(
            message(world.lifecycle().model_log("../health", &mut out)),
            "model id `../health` must start with a letter or a digit and hold only ASCII \
             letters, digits, `.`, `_` and `-`"
        );
        let mut world = World::new();
        *world.gateway.record.borrow_mut() = Some(record(1234));
        world.gateway.liveness = Some(Liveness::Exited);
        assert!(
            message(world.lifecycle().model_log("qwen3.8-27b", &mut out))
                .starts_with("no gateway runs, and a model's output is kept by the gateway")
        );
        assert!(world.api.streamed.borrow().is_empty());
        assert!(out.is_empty());
    }
}

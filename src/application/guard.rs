//! The guard: what stands at the head of each model's command, and lets
//! its server start only when the machine's RAM holds it, and, for a native
//! build of llama.cpp, when no configuration file of llama.cpp's own exists.
//!
//! llama-swap starts and stops every server; the guard checks, records the
//! start, and gives its place to the server. Nothing runs when a model
//! stops: the next start drops each record whose process is gone.

use std::ffi::OsString;

use anyhow::{Context, Error, Result, anyhow};

use crate::domain::gateway_config::llama_cpp_config_fault;
use crate::domain::memory::{Budget, Scope, Share, admit, scope_name};

use super::ports::{Launcher, MachineMemory, ProcessTable, Start, StartRecords};

/// The guard, with the ports it reads.
#[derive(Clone, Copy)]
pub struct Guard<'a> {
    pub memory: &'a dyn MachineMemory,
    pub processes: &'a dyn ProcessTable,
    pub starts: &'a dyn StartRecords,
}

/// Where a model's server runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In a scope of its own, started by the process of this PID.
    Scope(u32),
    /// In a container, whose group podman makes: what it holds cannot be
    /// read from its client's process, so its start is not recorded.
    Container,
}

impl Guard<'_> {
    /// Gives this process's place to the server of `model`, `command`, once
    /// the machine's RAM holds it; unchecked and unlimited without a
    /// `budget`. A server `on_llama_cpp`, a native build of it, starts only
    /// where no configuration file of llama.cpp's own exists. Returns only
    /// when the server does not start, with why.
    pub fn start(
        &self,
        launcher: &dyn Launcher,
        model: &str,
        budget: Option<Budget>,
        place: Place,
        on_llama_cpp: bool,
        command: &[OsString],
    ) -> Error {
        let unstarted = |err: Error| err.context(format!("model `{model}` cannot start"));
        if on_llama_cpp
            && let Some((fault, remedy)) =
                llama_cpp_config_fault(&launcher.llama_cpp_config_files())
        {
            return unstarted(anyhow!("{fault}; {remedy}"));
        }
        let limit_mib = match budget.map(|budget| self.admit(model, budget, place)) {
            Some(Ok(left_mib)) => Some(left_mib),
            Some(Err(err)) => return unstarted(err),
            None => None,
        };
        let scope = match place {
            Place::Scope(pid) => Some(Scope {
                name: scope_name(model, pid),
                limit_mib,
            }),
            Place::Container => None,
        };
        unstarted(launcher.launch(scope.as_ref(), command))
    }

    /// Checks the start of `model` against the machine's RAM, and records
    /// it: the RAM left for it, in MiB. Fails with
    /// [`crate::domain::memory::Refused`] when too little is left, and when
    /// anything it needs cannot be read. One start is checked at a time, so
    /// that two do not count the same RAM as theirs.
    pub fn admit(&self, model: &str, budget: Budget, place: Place) -> Result<u64> {
        let _lock = self.starts.lock()?;
        let (mut starts, shares): (Vec<Start>, Vec<Share>) = self.running()?.into_iter().unzip();
        // Read after what the models hold: one still loading between the two
        // is then counted twice, where the other order would leave out what
        // it took.
        let left_mib = admit(model, budget, self.memory.available_mib()?, &shares)?;
        if let Place::Scope(pid) = place {
            let stat = self
                .processes
                .stat(pid)?
                .with_context(|| format!("no process has the guard's own PID {pid}"))?;
            starts.push(Start {
                model: model.to_owned(),
                pid,
                started: stat.started,
                ram_mib: budget.ram_mib,
            });
            self.starts.record(&starts)?;
        }
        Ok(left_mib)
    }

    /// What each model running declared and holds, by the records.
    pub fn shares(&self) -> Result<Vec<Share>> {
        Ok(self
            .running()?
            .into_iter()
            .map(|(_, share)| share)
            .collect())
    }

    /// The recorded starts whose process still runs, each with its model's
    /// RAM.
    fn running(&self) -> Result<Vec<(Start, Share)>> {
        let mut running = Vec::new();
        for start in self.starts.starts()? {
            let stat = self.processes.stat(start.pid)?;
            if stat.is_none_or(|stat| stat.started != start.started) {
                continue;
            }
            let scope = scope_name(&start.model, start.pid);
            let share = Share {
                model: start.model.clone(),
                ram_mib: start.ram_mib,
                // Not in its scope yet, it has taken nothing.
                held_mib: self.memory.held_mib(start.pid, &scope)?.unwrap_or(0),
            };
            running.push((start, share));
        }
        Ok(running)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::application::fakes::{
        FakeLauncher, FakeMemory, FakeProcesses, FakeStarts, Journal, Launched, started,
    };
    use crate::domain::memory::Refused;

    /// The process of the guard under test.
    const ME: u32 = 900;
    const RESERVE: u32 = 8192;

    #[derive(Default)]
    struct World {
        memory: FakeMemory,
        processes: FakeProcesses,
        starts: FakeStarts,
        journal: Journal,
    }

    impl World {
        /// A machine with `available` MiB of RAM, on which the guard runs.
        fn new(available: u64) -> Self {
            let mut world = World::default();
            world.memory.available = available;
            world.memory.journal = world.journal.clone();
            world.starts.journal = world.journal.clone();
            world.processes.spawned(&[(ME, "ai-ctl", 1)]);
            world
        }

        /// Adds a model running since an earlier start, in its scope once
        /// `held` is given.
        fn running(&mut self, model: &str, pid: u32, ram_mib: u32, held: Option<u64>) {
            self.processes.spawned(&[(pid, "basalt", 1)]);
            self.starts
                .starts
                .get_mut()
                .push(start(model, pid, ram_mib));
            if let Some(held) = held {
                self.memory.held.insert((pid, scope_name(model, pid)), held);
            }
        }

        fn guard(&self) -> Guard<'_> {
            Guard {
                memory: &self.memory,
                processes: &self.processes,
                starts: &self.starts,
            }
        }

        fn admit(&self, ram_mib: u32) -> Result<u64> {
            self.guard().admit("new", budget(ram_mib), Place::Scope(ME))
        }

        fn recorded(&self) -> Vec<Start> {
            self.starts.starts.borrow().clone()
        }
    }

    fn budget(ram_mib: u32) -> Budget {
        Budget {
            ram_mib,
            reserve_mib: RESERVE,
        }
    }

    fn start(model: &str, pid: u32, ram_mib: u32) -> Start {
        Start {
            model: model.to_owned(),
            pid,
            started: started(pid),
            ram_mib,
        }
    }

    /// Starts `new` in `world`: what was launched, and the error.
    fn started_in(world: &World, budget: Option<Budget>, place: Place) -> (Vec<Launched>, Error) {
        let launcher = FakeLauncher::default();
        let command = ["/b/basalt".into(), "serve".into()];
        let err = world
            .guard()
            .start(&launcher, "new", budget, place, false, &command);
        (launcher.launched.into_inner(), err)
    }

    #[test]
    fn a_native_llama_server_starts_only_where_no_configuration_file_of_llama_cpp_exists() {
        // How many servers were launched and starts recorded, and the error.
        let start = |files: &[&str], place, on_llama_cpp| {
            let world = World::new(30000);
            let launcher = FakeLauncher {
                llama_cpp_config_files: files.iter().map(PathBuf::from).collect(),
                ..FakeLauncher::default()
            };
            let err = world.guard().start(
                &launcher,
                "new",
                Some(budget(11801)),
                place,
                on_llama_cpp,
                &["/b/llama-server".into()],
            );
            let launched = launcher.launched.into_inner().len();
            (launched, world.recorded().len(), format!("{err:#}"))
        };
        const FILE: &str = "/etc/llama.cpp/config.ini";

        assert_eq!(
            start(&[FILE], Place::Scope(ME), true),
            (
                0,
                0,
                "model `new` cannot start: llama-server applies /etc/llama.cpp/config.ini before \
                 its command: an `api-key` there is a second key, and an option the inventory \
                 does not give a model is taken from there; remove or rename \
                 /etc/llama.cpp/config.ini"
                    .to_owned()
            )
        );
        assert_eq!(start(&[], Place::Scope(ME), true).0, 1);
        // Another kind of server, and a container, read no such file.
        assert_eq!(start(&[FILE], Place::Scope(ME), false).0, 1);
        assert_eq!(start(&[FILE], Place::Container, false).0, 1);
    }

    fn launched(scope: Option<Scope>) -> Vec<Launched> {
        vec![(scope, vec!["/b/basalt".into(), "serve".into()])]
    }

    fn scope(limit_mib: Option<u64>) -> Option<Scope> {
        Some(Scope {
            name: "ai-ctl-new-900.scope".into(),
            limit_mib,
        })
    }

    #[test]
    fn a_server_starts_in_its_scope_bounded_at_what_is_left() {
        let world = World::new(30000);
        let (asked, err) = started_in(&world, Some(budget(11801)), Place::Scope(ME));
        assert_eq!(asked, launched(scope(Some(21808))));
        // What the launch itself says, the model named: the gateway's log
        // does not name it.
        assert_eq!(
            format!("{err:#}"),
            "model `new` cannot start: systemd-run not found"
        );
    }

    #[test]
    fn a_model_without_a_budget_starts_unchecked_in_its_scope() {
        let world = World::new(0);
        let (asked, _) = started_in(&world, None, Place::Scope(ME));
        assert_eq!(asked, launched(scope(None)));
        assert!(world.journal.borrow().is_empty());
    }

    #[test]
    fn a_container_is_checked_and_left_to_podman() {
        let (asked, _) = started_in(&World::new(19993), Some(budget(11801)), Place::Container);
        assert_eq!(asked, launched(None));
        let (asked, err) = started_in(&World::new(19992), Some(budget(11801)), Place::Container);
        assert_eq!(asked, []);
        assert!(err.is::<Refused>());
    }

    #[test]
    fn nothing_is_launched_when_the_check_fails() {
        let (asked, err) = started_in(&World::new(0), Some(budget(1)), Place::Scope(ME));
        assert_eq!(asked, []);
        assert!(err.is::<Refused>());

        let mut world = World::new(30000);
        world.memory.available_mib_fails = true;
        let (asked, err) = started_in(&world, Some(budget(1)), Place::Scope(ME));
        assert_eq!(asked, []);
        let error = format!("{err:#}");
        assert!(
            error.starts_with("model `new` cannot start: cannot read /proc/meminfo"),
            "{error}"
        );
    }

    #[test]
    fn a_start_let_through_is_recorded_beside_the_models_running() {
        let mut world = World::new(30000);
        world.running("old", 500, 5000, Some(5000));
        assert_eq!(world.admit(11801).unwrap(), 21808);
        assert_eq!(
            world.recorded(),
            [start("old", 500, 5000), start("new", ME, 11801)]
        );
    }

    #[test]
    fn a_refused_start_records_nothing_and_says_why() {
        let mut world = World::new(30000);
        world.running("old", 500, 12000, Some(1000));
        let refused = world.admit(11801).unwrap_err();
        let refused = refused.downcast_ref::<Refused>().unwrap();
        assert_eq!(
            (refused.model.as_str(), refused.left_mib),
            ("new", 30000 - 8192 - 11000)
        );
        assert_eq!(world.recorded(), [start("old", 500, 12000)]);
    }

    #[test]
    fn a_model_not_in_its_scope_yet_has_all_it_declared_still_to_take() {
        let mut world = World::new(30000);
        world.running("starting", 500, 12000, None);
        let refused = world.admit(11801).unwrap_err();
        let refused = refused.downcast_ref::<Refused>().unwrap();
        assert_eq!(refused.left_mib, 30000 - 8192 - 12000);
    }

    #[test]
    fn a_model_gone_counts_for_nothing_and_its_record_is_dropped() {
        let mut world = World::new(19993);
        world
            .starts
            .starts
            .get_mut()
            .push(start("gone", 500, 12000));
        // Its PID was given to another process since.
        world.running("reused", 501, 12000, None);
        world.starts.starts.get_mut()[1].started -= 1;
        assert_eq!(world.admit(11801).unwrap(), 11801);
        assert_eq!(world.recorded(), [start("new", ME, 11801)]);
    }

    #[test]
    fn a_start_holds_the_lock_throughout_and_reads_what_is_available_last() {
        let mut world = World::new(30000);
        world.running("old", 500, 5000, Some(5000));
        world.admit(1000).unwrap();
        // A model loading between the two readings is counted twice that
        // way, where the other order would leave its RAM out.
        assert_eq!(
            *world.journal.borrow(),
            ["lock", "starts", "held", "available", "record", "unlock"]
        );
    }

    #[test]
    fn a_container_is_checked_and_not_recorded() {
        let world = World::new(19993);
        let admit = |ram_mib| {
            world
                .guard()
                .admit("boxed", budget(ram_mib), Place::Container)
        };
        assert_eq!(admit(11801).unwrap(), 11801);
        assert!(admit(11802).unwrap_err().is::<Refused>());
        assert_eq!(world.recorded(), []);
    }

    #[test]
    fn what_cannot_be_read_or_recorded_refuses_the_start() {
        type Break = fn(&mut World);
        let cases: [(Break, &str); 6] = [
            (
                |world| world.memory.available_mib_fails = true,
                "/proc/meminfo",
            ),
            (|world| world.memory.held_mib_fails = true, "memory.stat"),
            (|world| world.starts.lock_fails = true, "cannot lock"),
            (
                |world| world.starts.starts_fails = true,
                "cannot read /state",
            ),
            (
                |world| world.starts.record_fails = true,
                "cannot write /state",
            ),
            (|world| world.processes.stat_fails = true, "/stat"),
        ];
        for (broken, expected) in cases {
            let mut world = World::new(60000);
            world.running("old", 500, 5000, Some(5000));
            broken(&mut world);
            let error = format!("{:#}", world.admit(1000).unwrap_err());
            assert!(error.contains(expected), "{expected}: {error}");
            assert_eq!(world.recorded(), [start("old", 500, 5000)]);
        }
        let mut world = World::new(60000);
        world.processes.stats.clear();
        let error = format!("{:#}", world.admit(1000).unwrap_err());
        assert!(error.contains("PID 900"), "{error}");
    }

    #[test]
    fn the_shares_are_those_of_the_models_still_running() {
        let mut world = World::new(30000);
        world.running("old", 500, 12000, Some(4600));
        world.starts.starts.get_mut().push(start("gone", 501, 7000));
        world.running("starting", 502, 3000, None);
        let share = |model: &str, ram_mib, held_mib| Share {
            model: model.to_owned(),
            ram_mib,
            held_mib,
        };
        assert_eq!(
            world.guard().shares().unwrap(),
            [share("old", 12000, 4600), share("starting", 3000, 0)]
        );
    }
}

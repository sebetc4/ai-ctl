//! The machine's RAM as `status` and `doctor` tell it: what is available,
//! what the guard keeps of it, what the models hold, and whether something
//! stops a program before the RAM runs out.

use crate::domain::earlyoom::{Earlyoom, trigger};
use crate::domain::inventory::Inventory;
use crate::domain::machine::Probed;
use crate::domain::memory::Share;

use super::guard::Guard;
use super::ports::RamProtection;

/// What the guard keeps for everything that is not a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reserve {
    /// The inventory's `ram_reserve_mib`.
    Kept(u32),
    /// The inventory sets none: no start is checked.
    Unset,
    /// The inventory cannot be read.
    Unknown,
}

/// What was read of the machine's RAM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ram {
    pub available_mib: u64,
    pub reserve: Reserve,
    /// The running models that declared their RAM; `None` when they cannot
    /// be read.
    pub models: Option<Vec<Share>>,
    /// `None` when it cannot be read.
    pub earlyoom: Option<Earlyoom>,
}

/// Reads the RAM, each part it cannot read told to `warn`; `None` when the
/// RAM available is one of them.
pub fn read(
    guard: Guard,
    protection: &dyn RamProtection,
    inventory: Option<&Inventory>,
    warn: &mut dyn FnMut(String),
) -> Option<Ram> {
    let available_mib = match guard.memory.available_mib() {
        Ok(available_mib) => available_mib,
        Err(err) => {
            warn(format!("{err:#}"));
            return None;
        }
    };
    let models = guard
        .shares()
        .map_err(|err| warn(format!("cannot read what RAM the models hold ({err:#})")))
        .ok();
    let earlyoom = earlyoom(protection)
        .map_err(|err| warn(format!("cannot tell whether earlyoom runs ({err})")))
        .ok();
    Some(Ram {
        available_mib,
        reserve: match inventory.map(|inventory| inventory.gateway().ram_reserve_mib) {
            Some(Some(reserve_mib)) => Reserve::Kept(reserve_mib),
            Some(None) => Reserve::Unset,
            None => Reserve::Unknown,
        },
        models,
        earlyoom,
    })
}

/// Whether earlyoom guards the machine, or why that cannot be told.
pub fn earlyoom(protection: &dyn RamProtection) -> Result<Earlyoom, String> {
    match protection.earlyoom() {
        Probed::Missing => Ok(Earlyoom::Missing),
        Probed::Found(None) => Ok(Earlyoom::Stopped),
        Probed::Found(Some(options)) => Ok(Earlyoom::Running(trigger(&options))),
        Probed::Failed(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::fakes::{
        FakeMemory, FakeProcesses, FakeProtection, FakeStarts, inventory_parts, started,
    };
    use crate::application::ports::Start;
    use crate::domain::memory::scope_name;

    struct World {
        memory: FakeMemory,
        processes: FakeProcesses,
        starts: FakeStarts,
        protection: FakeProtection,
    }

    /// 40000 MiB available, the model `qwen` holding 4600 of its 11801.
    fn world() -> World {
        let mut world = World {
            memory: FakeMemory::default(),
            processes: FakeProcesses::default(),
            starts: FakeStarts::default(),
            protection: FakeProtection::healthy(),
        };
        world.memory.available = 40000;
        world
            .memory
            .held
            .insert((500, scope_name("qwen", 500)), 4600);
        world.processes.spawned(&[(500, "basalt", 1)]);
        world.starts.starts.get_mut().push(Start {
            model: "qwen".into(),
            pid: 500,
            started: started(500),
            ram_mib: 11801,
        });
        world
    }

    fn keeping(ram_reserve_mib: Option<u32>) -> Inventory {
        let mut parts = inventory_parts("/models");
        parts.gateway.ram_reserve_mib = ram_reserve_mib;
        Inventory::new(parts).unwrap()
    }

    fn read_in(world: &World, inventory: Option<&Inventory>) -> (Option<Ram>, Vec<String>) {
        let guard = Guard {
            memory: &world.memory,
            processes: &world.processes,
            starts: &world.starts,
        };
        let mut warnings = Vec::new();
        let ram = read(guard, &world.protection, inventory, &mut |warning| {
            warnings.push(warning);
        });
        (ram, warnings)
    }

    #[test]
    fn the_ram_is_read_with_what_the_guard_keeps_and_the_models_hold() {
        let (ram, warnings) = read_in(&world(), Some(&keeping(Some(8192))));
        let ram = ram.unwrap();
        assert_eq!(ram.available_mib, 40000);
        assert_eq!(ram.reserve, Reserve::Kept(8192));
        let models = ram.models.unwrap();
        assert_eq!(
            (
                models[0].model.as_str(),
                models[0].ram_mib,
                models[0].held_mib
            ),
            ("qwen", 11801, 4600)
        );
        assert_eq!(ram.earlyoom.unwrap().flaw(), None);
        assert_eq!(warnings, Vec::<String>::new());
    }

    #[test]
    fn no_reserve_is_told_from_an_inventory_that_cannot_be_read() {
        let reserve =
            |inventory: Option<&Inventory>| read_in(&world(), inventory).0.unwrap().reserve;
        assert_eq!(reserve(Some(&keeping(None))), Reserve::Unset);
        assert_eq!(reserve(None), Reserve::Unknown);
    }

    #[test]
    fn what_cannot_be_read_is_left_out_with_a_warning() {
        let mut world = world();
        world.starts.starts_fails = true;
        world.protection.earlyoom = Probed::Failed("Access denied".into());
        let (ram, warnings) = read_in(&world, None);
        let ram = ram.unwrap();
        assert_eq!((ram.models, ram.earlyoom), (None, None));
        assert_eq!(
            warnings,
            [
                "cannot read what RAM the models hold (cannot read /state/gateway/starts.json: \
                 Permission denied (os error 13))",
                "cannot tell whether earlyoom runs (Access denied)"
            ]
        );

        world.memory.available_mib_fails = true;
        let (ram, warnings) = read_in(&world, None);
        assert_eq!(ram, None);
        assert_eq!(
            warnings,
            ["cannot read /proc/meminfo: Too many open files (os error 24)"]
        );
    }

    #[test]
    fn earlyoom_is_missing_stopped_or_running_on_its_options() {
        let state = |earlyoom| {
            super::earlyoom(&FakeProtection {
                earlyoom,
                ..FakeProtection::healthy()
            })
        };
        assert_eq!(state(Probed::Missing), Ok(Earlyoom::Missing));
        assert_eq!(state(Probed::Found(None)), Ok(Earlyoom::Stopped));
        let options = vec!["-m".to_owned(), "4".to_owned()];
        assert_eq!(
            state(Probed::Found(Some(options.clone()))),
            Ok(Earlyoom::Running(trigger(&options)))
        );
        assert_eq!(state(Probed::Failed("no".into())), Err("no".into()));
    }
}

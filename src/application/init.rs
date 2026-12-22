//! `init`: installs the shipped inventory.

use std::path::Path;

use anyhow::{Result, bail};

use super::ports::{Installed, InventoryStore, MachineMemory};
use crate::domain::memory::suggested_reserve_mib;

/// Installs the inventory with `models_dir` and the reserve suggested for the
/// machine's RAM; refuses to replace an installed one, or a link to one that
/// is gone.
pub fn init(
    store: &dyn InventoryStore,
    memory: &dyn MachineMemory,
    models_dir: &Path,
) -> Result<()> {
    let ram_reserve_mib = suggested_reserve_mib(memory.total_mib()?);
    match store.install(models_dir, ram_reserve_mib)? {
        Installed::Written => Ok(()),
        Installed::AlreadyExists => bail!(
            "{} already exists; edit it, or move it away to install the shipped inventory again",
            store.location().display()
        ),
        Installed::DanglingLink { target } => bail!(
            "{} is a link to {}, which does not exist; restore it, or remove the link to \
             install the shipped inventory",
            store.location().display(),
            target.display()
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use anyhow::anyhow;

    use super::*;
    use crate::application::fakes::FakeMemory;
    use crate::domain::inventory::Inventory;

    /// A machine of `total` MiB.
    fn ram(total: u64) -> FakeMemory {
        FakeMemory {
            total,
            ..FakeMemory::default()
        }
    }

    struct Store {
        outcome: Result<Installed, String>,
        asked_for: RefCell<Option<(PathBuf, u32)>>,
    }

    impl Store {
        fn new(outcome: Result<Installed, String>) -> Self {
            Self {
                outcome,
                asked_for: RefCell::new(None),
            }
        }
    }

    impl InventoryStore for Store {
        fn location(&self) -> &Path {
            Path::new("/home/user/.config/ai-ctl/inventory.toml")
        }

        fn load(&self) -> Result<Option<Inventory>> {
            unreachable!("init never loads the inventory")
        }

        fn install(&self, models_dir: &Path, ram_reserve_mib: u32) -> Result<Installed> {
            *self.asked_for.borrow_mut() = Some((models_dir.to_owned(), ram_reserve_mib));
            self.outcome.clone().map_err(|message| anyhow!(message))
        }
    }

    #[test]
    fn installs_the_given_models_directory_and_the_reserve_of_the_machines_ram() {
        let store = Store::new(Ok(Installed::Written));
        init(&store, &ram(15_700), Path::new("/data/models")).unwrap();
        assert_eq!(
            *store.asked_for.borrow(),
            Some(("/data/models".into(), 2048))
        );
    }

    #[test]
    fn installs_nothing_when_the_ram_cannot_be_read() {
        let store = Store::new(Ok(Installed::Written));
        let unread = FakeMemory {
            total_mib_fails: true,
            ..FakeMemory::default()
        };
        let message = init(&store, &unread, Path::new("/data/models"))
            .unwrap_err()
            .to_string();
        assert!(
            message.starts_with("cannot read /proc/meminfo"),
            "{message}"
        );
        assert_eq!(*store.asked_for.borrow(), None);
    }

    #[test]
    fn refuses_to_replace_an_installed_inventory() {
        let store = Store::new(Ok(Installed::AlreadyExists));
        let message = init(&store, &ram(63_707), Path::new("/data/models"))
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("inventory.toml already exists"),
            "{message}"
        );
    }

    #[test]
    fn names_a_link_to_a_missing_inventory_and_its_target() {
        let store = Store::new(Ok(Installed::DanglingLink {
            target: "/data/dotfiles/inventory.toml".into(),
        }));
        let message = init(&store, &ram(63_707), Path::new("/data/models"))
            .unwrap_err()
            .to_string();
        assert_eq!(
            message,
            "/home/user/.config/ai-ctl/inventory.toml is a link to \
             /data/dotfiles/inventory.toml, which does not exist; restore it, or remove the \
             link to install the shipped inventory"
        );
    }

    #[test]
    fn passes_store_errors_through() {
        let store = Store::new(Err("/data/models is not a directory".into()));
        let message = init(&store, &ram(63_707), Path::new("/data/models"))
            .unwrap_err()
            .to_string();
        assert_eq!(message, "/data/models is not a directory");
    }
}

//! The machine's RAM, read from the kernel: what is available from
//! `/proc/meminfo`, what a model holds from its control group.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::application::ports::MachineMemory;

use super::files::read_unless_gone;

/// The kernel's files, under `/proc` and the control groups' mount.
pub struct SystemMemory {
    proc: PathBuf,
    groups: PathBuf,
}

impl SystemMemory {
    pub fn new() -> Self {
        Self {
            proc: "/proc".into(),
            groups: "/sys/fs/cgroup".into(),
        }
    }

    fn meminfo(&self, field: &str) -> Result<u64> {
        let path = self.proc.join("meminfo");
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        field_mib(&text, field).with_context(|| format!("{} gives no {field}", path.display()))
    }
}

impl Default for SystemMemory {
    fn default() -> Self {
        Self::new()
    }
}

impl MachineMemory for SystemMemory {
    fn total_mib(&self) -> Result<u64> {
        self.meminfo("MemTotal")
    }

    fn available_mib(&self) -> Result<u64> {
        self.meminfo("MemAvailable")
    }

    fn held_mib(&self, pid: u32, scope: &str) -> Result<Option<u64>> {
        let path = self.proc.join(pid.to_string()).join("cgroup");
        let Some(cgroup) = read_unless_gone(&path)? else {
            return Ok(None);
        };
        let Some(group) =
            group(&cgroup).filter(|group| group.file_name().is_some_and(|name| name == scope))
        else {
            return Ok(None);
        };
        let stat = self.groups.join(group).join("memory.stat");
        let Some(text) = read_unless_gone(&stat)? else {
            return Ok(None);
        };
        held_mib(&text)
            .map(Some)
            .with_context(|| format!("{} gives no anon and shmem", stat.display()))
    }
}

/// `field` of `/proc/meminfo`, in whole MiB; the kernel's `kB` are KiB.
fn field_mib(meminfo: &str, field: &str) -> Option<u64> {
    let value = meminfo
        .lines()
        .find_map(|line| line.strip_prefix(field)?.strip_prefix(':'))?;
    let kib: u64 = value.strip_suffix("kB")?.trim().parse().ok()?;
    Some(kib >> 10)
}

/// The group in a `/proc/<pid>/cgroup` file, under the mount: the unified
/// hierarchy's, the only one Fedora has.
pub(super) fn group(cgroup: &str) -> Option<&Path> {
    cgroup
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
        .map(Path::new)
}

/// The anonymous and shared memory in a group's `memory.stat`, its
/// descendants' included, in whole MiB; the page cache, which the kernel
/// takes back, is left out.
fn held_mib(stat: &str) -> Option<u64> {
    let bytes = |name: &str| -> Option<u64> {
        stat.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(' '))?
            .parse()
            .ok()
    };
    Some((bytes("anon")? + bytes("shmem")?) >> 20)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const MEMINFO: &str = include_str!("../../tests/fixtures/proc-meminfo.txt");
    const CGROUP: &str = include_str!("../../tests/fixtures/proc-cgroup-scope.txt");
    const STAT: &str = include_str!("../../tests/fixtures/cgroup-memory-stat.txt");
    /// The scope [`CGROUP`] names.
    const SCOPE: &str = "ai-ctl-fixture-1.scope";
    const GROUP: &str =
        "user.slice/user-1000.slice/user@1000.service/app.slice/ai-ctl-fixture-1.scope";

    /// The kernel's files under `root`, of the process 77 in [`SCOPE`].
    fn memory(root: &Path) -> SystemMemory {
        let memory = SystemMemory {
            proc: root.join("proc"),
            groups: root.join("groups"),
        };
        fs::create_dir_all(memory.proc.join("77")).unwrap();
        fs::create_dir_all(memory.groups.join(GROUP)).unwrap();
        fs::write(memory.proc.join("meminfo"), MEMINFO).unwrap();
        fs::write(memory.proc.join("77/cgroup"), CGROUP).unwrap();
        fs::write(memory.groups.join(GROUP).join("memory.stat"), STAT).unwrap();
        memory
    }

    #[test]
    fn the_machines_ram_is_read_in_mib() {
        let root = tempfile::tempdir().unwrap();
        let memory = memory(root.path());
        assert_eq!(memory.total_mib().unwrap(), 63707);
        assert_eq!(memory.available_mib().unwrap(), 48521);

        fs::write(memory.proc.join("meminfo"), "MemTotal: 1 kB\n").unwrap();
        let error = format!("{:#}", memory.available_mib().unwrap_err());
        assert!(error.ends_with("meminfo gives no MemAvailable"), "{error}");
        fs::remove_file(memory.proc.join("meminfo")).unwrap();
        let error = format!("{:#}", memory.available_mib().unwrap_err());
        assert!(error.starts_with("cannot read "), "{error}");
    }

    #[test]
    fn a_model_holds_the_anonymous_and_shared_memory_of_its_scope() {
        let root = tempfile::tempdir().unwrap();
        // 47132672 bytes of `anon`, 10485760 of `shmem`.
        assert_eq!(memory(root.path()).held_mib(77, SCOPE).unwrap(), Some(54));
    }

    #[test]
    fn a_process_out_of_its_scope_or_gone_holds_nothing_known() {
        let root = tempfile::tempdir().unwrap();
        let memory = memory(root.path());
        // Still in the group it was started from.
        assert_eq!(memory.held_mib(77, "ai-ctl-fixture-2.scope").unwrap(), None);
        assert_eq!(memory.held_mib(78, SCOPE).unwrap(), None);
        // Its group is removed between the two readings.
        fs::remove_dir_all(memory.groups.join(GROUP)).unwrap();
        assert_eq!(memory.held_mib(77, SCOPE).unwrap(), None);
    }

    #[test]
    fn a_memory_stat_that_cannot_be_read_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        let memory = memory(root.path());
        let stat = memory.groups.join(GROUP).join("memory.stat");
        fs::write(&stat, "anon 4096\nfile 0\n").unwrap();
        let error = format!("{:#}", memory.held_mib(77, SCOPE).unwrap_err());
        assert!(
            error.ends_with("memory.stat gives no anon and shmem"),
            "{error}"
        );
        fs::remove_file(&stat).unwrap();
        fs::create_dir(&stat).unwrap();
        assert!(memory.held_mib(77, SCOPE).is_err());
    }

    #[test]
    fn this_machine_tells_its_available_ram() {
        assert!(SystemMemory::new().available_mib().unwrap() > 0);
    }
}

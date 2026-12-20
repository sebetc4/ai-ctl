//! The guard's records: `starts.json`, in the gateway's directory, beside
//! the lock a start holds while it is checked.

use std::any::Any;
use std::fs::File;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::application::ports::{Start, StartRecords};

use super::files::{create_private_dir, read_if_present, replace_file};

const STARTS: &str = "starts.json";
/// Not the gateway's `.lock`, which `up` holds while llama-swap starts the
/// models it preloads.
const LOCK: &str = "starts.lock";

/// The records in the directory `dir`.
pub struct StartsFile {
    dir: PathBuf,
}

impl StartsFile {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }
}

/// A start as `starts.json` holds it.
#[derive(Serialize, Deserialize)]
struct StartJson {
    model: String,
    pid: u32,
    started: u64,
    ram_mib: u32,
}

impl StartRecords for StartsFile {
    fn lock(&self) -> Result<Box<dyn Any>> {
        create_private_dir(&self.dir)?;
        let path = self.dir.join(LOCK);
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        file.lock()
            .with_context(|| format!("cannot lock {}", path.display()))?;
        Ok(Box::new(file))
    }

    fn starts(&self) -> Result<Vec<Start>> {
        let path = self.dir.join(STARTS);
        let Some(text) = read_if_present(&path)? else {
            return Ok(Vec::new());
        };
        let starts: Vec<StartJson> = serde_json::from_str(&text).with_context(|| {
            format!(
                "{} is malformed; remove it once no model runs",
                path.display()
            )
        })?;
        Ok(starts
            .into_iter()
            .map(|start| Start {
                model: start.model,
                pid: start.pid,
                started: start.started,
                ram_mib: start.ram_mib,
            })
            .collect())
    }

    fn record(&self, starts: &[Start]) -> Result<()> {
        let starts: Vec<StartJson> = starts
            .iter()
            .map(|start| StartJson {
                model: start.model.clone(),
                pid: start.pid,
                started: start.started,
                ram_mib: start.ram_mib,
            })
            .collect();
        let text =
            serde_json::to_string_pretty(&starts).context("cannot serialize the models' starts")?;
        replace_file(&self.dir.join(STARTS), &format!("{text}\n"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::infrastructure::command;

    fn start(model: &str, pid: u32) -> Start {
        Start {
            model: model.to_owned(),
            pid,
            started: 134_379,
            ram_mib: 11801,
        }
    }

    #[test]
    fn the_starts_come_back_as_they_were_recorded() {
        let root = tempfile::tempdir().unwrap();
        let file = StartsFile::new(root.path().join("gateway"));
        assert_eq!(file.starts().unwrap(), []);
        drop(file.lock().unwrap());
        file.record(&[start("a", 1), start("b", 2)]).unwrap();
        assert_eq!(file.starts().unwrap(), [start("a", 1), start("b", 2)]);
        file.record(&[start("b", 2)]).unwrap();
        assert_eq!(file.starts().unwrap(), [start("b", 2)]);
        let mode = fs::metadata(root.path().join("gateway"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o700);
    }

    #[test]
    fn a_malformed_file_is_an_error_that_says_what_to_do() {
        let root = tempfile::tempdir().unwrap();
        let file = StartsFile::new(root.path().to_owned());
        fs::write(root.path().join("starts.json"), "{}").unwrap();
        let error = format!("{:#}", file.starts().unwrap_err());
        assert!(
            error.contains("starts.json is malformed; remove it once no model runs"),
            "{error}"
        );
    }

    #[test]
    fn the_lock_is_held_until_its_guard_is_dropped() {
        // A child forked by another test would hold the lock's file too.
        let _exclusive = command::exclusive();
        let root = tempfile::tempdir().unwrap();
        let file = StartsFile::new(root.path().to_owned());
        let held = file.lock().unwrap();
        let other = File::open(root.path().join("starts.lock")).unwrap();
        assert!(other.try_lock().is_err());
        drop(held);
        other.try_lock().unwrap();
    }
}

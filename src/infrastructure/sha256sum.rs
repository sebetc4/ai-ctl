//! Files hashed by `sha256sum`, and their digests kept.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::application::ports::FileDigests;
use crate::domain::gateway::Sha256;

use super::command::run_on_file;
use super::files::{create_private_dir, replace_file};

pub struct Sha256sum;

impl FileDigests for Sha256sum {
    fn sha256(&self, file: &Path) -> Result<Sha256> {
        let mut command = Command::new("sha256sum");
        // It escapes a name holding a backslash or a line break otherwise, and
        // opens the line of its digest with a backslash.
        command.args(["--zero", "--"]).arg(file);
        let output = run_on_file(command)?;
        let digest = output.split_whitespace().next().unwrap_or_default();
        Sha256::parse(digest)
            .with_context(|| format!("unexpected output of sha256sum for {}", file.display()))
    }
}

/// The digests [`Sha256sum`] computed, each kept in `record` until its file
/// changes: a model's files take seconds to read.
pub struct KeptDigests {
    record: PathBuf,
}

impl KeptDigests {
    pub fn new(record: PathBuf) -> Self {
        Self { record }
    }

    /// None when the record is missing or malformed: each file is then
    /// hashed again.
    fn kept(&self) -> Record {
        fs::read(&self.record)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    fn keep(&self, record: &Record) -> Result<()> {
        if let Some(dir) = self.record.parent() {
            create_private_dir(dir)?;
        }
        replace_file(&self.record, &serde_json::to_string(record)?)
    }
}

/// What tells that a file is still the one that was hashed.
#[derive(PartialEq, Serialize, Deserialize)]
struct Stamp {
    inode: u64,
    size: u64,
    changed_s: i64,
    changed_ns: i64,
}

impl Stamp {
    /// The time is the inode's change, which a program that restores a file's
    /// modification time does not set back.
    fn of(file: &Path) -> Result<Self> {
        let metadata =
            fs::metadata(file).with_context(|| format!("cannot read {}", file.display()))?;
        Ok(Self {
            inode: metadata.ino(),
            size: metadata.size(),
            changed_s: metadata.ctime(),
            changed_ns: metadata.ctime_nsec(),
        })
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    stamp: Stamp,
    sha256: String,
}

type Record = BTreeMap<PathBuf, Kept>;

impl FileDigests for KeptDigests {
    fn sha256(&self, file: &Path) -> Result<Sha256> {
        // Before the file is read: one that changes meanwhile is hashed again
        // by the next command.
        let stamp = Stamp::of(file)?;
        let mut record = self.kept();
        if let Some(kept) = record.get(file)
            && kept.stamp == stamp
            && let Ok(digest) = Sha256::parse(&kept.sha256)
        {
            return Ok(digest);
        }
        let digest = Sha256sum.sha256(file)?;
        let sha256 = digest.to_string();
        record.insert(file.to_owned(), Kept { stamp, sha256 });
        // A digest that cannot be kept costs the next command its reading.
        let _ = self.keep(&record);
        Ok(digest)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::super::command::run;
    use super::*;

    /// A file holding "abc" whose digest was kept, then replaced in the
    /// record by [`MARK`], which only a digest read there gives back.
    struct Marked {
        dir: tempfile::TempDir,
        file: PathBuf,
        digests: KeptDigests,
    }

    const MARK: &str = "00000000000000000000000000000000000000000000000000000000000000aa";
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    impl Marked {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("abc");
            fs::write(&file, "abc").unwrap();
            let digests = KeptDigests::new(dir.path().join("state/digests.json"));
            let marked = Self { dir, file, digests };
            assert_eq!(marked.digest(), ABC);
            marked.edit(|record| record.get_mut(&marked.file).unwrap().sha256 = MARK.into());
            marked
        }

        fn digest(&self) -> String {
            self.digests.sha256(&self.file).unwrap().to_string()
        }

        fn edit(&self, change: impl FnOnce(&mut Record)) {
            let text = fs::read_to_string(&self.digests.record).unwrap();
            let mut record: Record = serde_json::from_str(&text).unwrap();
            change(&mut record);
            fs::write(
                &self.digests.record,
                serde_json::to_string(&record).unwrap(),
            )
            .unwrap();
        }
    }

    #[test]
    fn a_file_that_did_not_change_is_not_read_again() {
        assert_eq!(Marked::new().digest(), MARK);
    }

    #[test]
    fn a_file_whose_stamp_differs_is_hashed_again_and_its_new_digest_kept() {
        let changes: [fn(&mut Stamp); 4] = [
            |stamp| stamp.inode += 1,
            |stamp| stamp.size += 1,
            |stamp| stamp.changed_s -= 1,
            |stamp| stamp.changed_ns -= 1,
        ];
        for change in changes {
            let marked = Marked::new();
            marked.edit(|record| change(&mut record.get_mut(&marked.file).unwrap().stamp));
            assert_eq!(marked.digest(), ABC);
            marked.edit(|record| assert_eq!(record[&marked.file].sha256, ABC));
        }
    }

    #[test]
    fn a_stamp_is_not_set_back_with_the_modification_time() {
        let file = tempfile::NamedTempFile::new().unwrap();
        file.as_file().set_modified(std::time::UNIX_EPOCH).unwrap();
        assert_ne!(Stamp::of(file.path()).unwrap().changed_s, 0);
    }

    #[test]
    fn a_file_reached_through_a_link_is_hashed_again_once_it_is_replaced() {
        let marked = Marked::new();
        let link = marked.dir.path().join("link");
        std::os::unix::fs::symlink(&marked.file, &link).unwrap();
        assert_eq!(marked.digests.sha256(&link).unwrap().to_string(), ABC);
        let other = marked.dir.path().join("other");
        fs::write(&other, "abd").unwrap();
        fs::rename(&other, &marked.file).unwrap();
        assert_eq!(
            marked.digests.sha256(&link).unwrap(),
            Sha256sum.sha256(&link).unwrap()
        );
    }

    #[test]
    fn a_file_replaced_by_another_of_its_size_is_hashed_again() {
        let marked = Marked::new();
        let other = marked.dir.path().join("other");
        fs::write(&other, "abd").unwrap();
        fs::rename(&other, &marked.file).unwrap();
        assert_eq!(
            marked.digest(),
            "a52d159f262b2c6ddb724a61840befc36eb30c88877a4030b65cbe86298449c9"
        );
    }

    #[test]
    fn a_file_replaced_while_it_is_read_is_hashed_again() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("model");
        let other = dir.path().join("other");
        fs::write(&other, "abd").unwrap();
        assert!(run("mkfifo", &[file.to_str().unwrap()]).unwrap().success);
        let digests = KeptDigests::new(dir.path().join("digests.json"));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                // Opens once `sha256sum` reads the file.
                let mut read = fs::File::options().write(true).open(&file).unwrap();
                fs::rename(&other, &file).unwrap();
                read.write_all(b"abc").unwrap();
            });
            assert_eq!(digests.sha256(&file).unwrap().to_string(), ABC);
        });
        assert_eq!(
            digests.sha256(&file).unwrap(),
            Sha256sum.sha256(&file).unwrap()
        );
    }

    #[test]
    fn a_digest_kept_leaves_the_others_kept() {
        let marked = Marked::new();
        let other = marked.dir.path().join("other");
        fs::write(&other, "abd").unwrap();
        marked.digests.sha256(&other).unwrap();
        assert_eq!(marked.digest(), MARK);
    }

    #[test]
    fn a_malformed_record_or_digest_is_written_again() {
        let marked = Marked::new();
        fs::write(&marked.digests.record, "{").unwrap();
        assert_eq!(marked.digest(), ABC);
        marked.edit(|record| record.get_mut(&marked.file).unwrap().sha256 = "aa".into());
        assert_eq!(marked.digest(), ABC);
        marked.edit(|record| assert_eq!(record[&marked.file].sha256, ABC));
    }

    #[test]
    fn a_digest_that_cannot_be_kept_is_given_all_the_same() {
        let marked = Marked::new();
        let digests = KeptDigests::new(marked.file.join("digests.json"));
        assert_eq!(digests.sha256(&marked.file).unwrap().to_string(), ABC);
    }

    #[test]
    fn a_file_removed_since_has_no_digest() {
        let marked = Marked::new();
        fs::remove_file(&marked.file).unwrap();
        let message = format!("{:#}", marked.digests.sha256(&marked.file).unwrap_err());
        assert!(message.contains("No such file or directory"), "{message}");
    }

    #[test]
    fn a_name_sha256sum_escapes_keeps_its_digest() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["back\\slash", "line\nbreak", "a space"] {
            let file = dir.path().join(name);
            fs::write(&file, "abc").unwrap();
            let digest = Sha256sum.sha256(&file).map(|digest| digest.to_string());
            assert!(
                digest
                    .as_ref()
                    .is_ok_and(|digest| digest.starts_with("ba7816bf")),
                "{name:?}: {digest:?}"
            );
        }
    }

    #[test]
    fn the_digest_is_the_one_sha256sum_computes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("abc");
        fs::write(&file, "abc").unwrap();
        assert_eq!(
            Sha256sum.sha256(&file).unwrap().to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let message = format!(
            "{:#}",
            Sha256sum.sha256(&dir.path().join("absent")).unwrap_err()
        );
        assert!(
            message.starts_with("sha256sum failed: sha256sum:"),
            "{message}"
        );
    }
}

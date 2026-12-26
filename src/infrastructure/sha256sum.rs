//! Files hashed by `sha256sum`.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::application::ports::FileDigests;
use crate::domain::gateway::Sha256;

use super::command::run_on_file;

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

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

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

//! ai-ctl's API key: one key, created by the first `up` and kept in a file of
//! the state directory that only the user can read. `up` passes it to
//! llama-swap in its environment, and ai-ctl's clients send it as
//! `Authorization: Bearer`.

use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};

use super::files;

/// The random bytes a key is made of, written in hexadecimal.
const KEY_BYTES: usize = 32;

/// The file that keeps the key.
#[derive(Debug, Clone)]
pub struct KeyFile {
    path: PathBuf,
}

impl KeyFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The key; `None` while no `up` has created it.
    pub fn read(&self) -> Result<Option<String>> {
        let Some(text) = files::read_if_present(&self.path)? else {
            return Ok(None);
        };
        // sd-server and Basalt read the same file: sd-server a key from each
        // line that is not blank, less the spaces and tabs around it and the
        // line's end, Basalt the first line's alone, less every white space
        // around it. The key is what all three read: the first line's, the
        // only one.
        let mut lines = text.split('\n').map(|line| {
            line.trim_end_matches([' ', '\t', '\r'])
                .trim_start_matches([' ', '\t'])
        });
        let key = lines.next().unwrap_or_default();
        // A header carries it, llama-server splits a list of keys at
        // commas and drops a double quote that opens one, and llama-swap
        // reads `${` as a macro.
        if !key.is_empty()
            && lines.all(str::is_empty)
            && key.chars().all(|c| c.is_ascii_graphic() && c != ',')
            && !key.starts_with('"')
            && !key.contains("${")
        {
            return Ok(Some(key.to_owned()));
        }
        Err(anyhow!(
            "{} holds no API key its servers read alike; write the key alone on its first \
             line, in printable ASCII without a space, a comma, a double quote at its start \
             or `${{`, or remove the file, and the next `ai-ctl up` that starts the gateway \
             creates a new one",
            self.path.display()
        ))
    }

    /// The key, created first when the file is missing: random bytes in
    /// hexadecimal, in a new file only the user can read. A key already
    /// there, even one written meanwhile by another ai-ctl, is kept.
    pub fn read_or_create(&self) -> Result<String> {
        if let Some(key) = self.read()? {
            return Ok(key);
        }
        let key = random_key()?;
        if let Some(dir) = self.path.parent() {
            files::create_private_dir(dir)?;
        }
        if files::write_new(&self.path, &format!("{key}\n"), 0o600)? {
            return Ok(key);
        }
        // Another ai-ctl wrote a key meanwhile, or something that is none,
        // such as a link to nothing, holds the place.
        self.read()?.ok_or_else(|| {
            anyhow!(
                "{} is in the way of a new API key but holds none; remove it, and the next \
                 `ai-ctl up` that starts the gateway creates a new one",
                self.path.display()
            )
        })
    }
}

#[cfg(test)]
impl KeyFile {
    /// The file `api-key` of `dir`, holding `key`.
    pub fn written(dir: &std::path::Path, key: &str) -> Self {
        let path = dir.join("api-key");
        std::fs::write(&path, format!("{key}\n")).unwrap();
        Self::new(path)
    }
}

/// [`KEY_BYTES`] bytes from the kernel's random source, in hexadecimal.
fn random_key() -> Result<String> {
    let mut bytes = [0; KEY_BYTES];
    File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .context("cannot read /dev/urandom")?;
    Ok(bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    }))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn key_file(dir: &tempfile::TempDir) -> KeyFile {
        KeyFile::new(dir.path().join("state").join("api-key"))
    }

    #[test]
    fn no_key_reads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(key_file(&dir).read().unwrap(), None);
    }

    #[test]
    fn a_key_is_created_once_readable_by_the_user_only() {
        let dir = tempfile::tempdir().unwrap();
        let keys = key_file(&dir);
        let key = keys.read_or_create().unwrap();
        assert_eq!(key.len(), 64, "{key}");
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()), "{key}");

        let path = dir.path().join("state").join("api-key");
        assert_eq!(fs::read_to_string(&path).unwrap(), format!("{key}\n"));
        assert_eq!(files::mode(&path), 0o600);
        assert_eq!(keys.read_or_create().unwrap(), key);
        assert_eq!(keys.read().unwrap(), Some(key));
        let names: Vec<_> = fs::read_dir(dir.path().join("state"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["api-key"]);
    }

    #[test]
    fn the_keys_directory_is_created_for_the_user_only() {
        let dir = tempfile::tempdir().unwrap();
        key_file(&dir).read_or_create().unwrap();
        assert_eq!(files::mode(&dir.path().join("state")), 0o700);
    }

    #[test]
    fn each_key_is_drawn_anew() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        assert_ne!(
            key_file(&one).read_or_create().unwrap(),
            key_file(&two).read_or_create().unwrap()
        );
    }

    #[test]
    fn a_key_written_by_hand_is_kept_and_read_without_its_newline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state").join("api-key");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "sk-mine\n").unwrap();
        let keys = key_file(&dir);
        assert_eq!(keys.read_or_create().unwrap(), "sk-mine");
        assert_eq!(keys.read().unwrap().as_deref(), Some("sk-mine"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "sk-mine\n");
    }

    #[test]
    fn a_key_file_holds_the_key_sd_server_and_basalt_both_read_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state").join("api-key");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // sd-server takes a key from each line that is not blank, less the
        // spaces and tabs around it and the line's end; Basalt takes the
        // first line's alone, less every white space around it.
        for text in [
            "sk-mine",
            "sk-mine\n",
            "sk-mine\r\n",
            "sk-mine\r",
            " \tsk-mine \t\n",
            "sk-mine \r \n",
            "sk-mine\n\n",
            "sk-mine\n \t\r\n",
            "sk-mine\r\n\r\n",
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(
                key_file(&dir).read().unwrap().as_deref(),
                Some("sk-mine"),
                "{text:?}"
            );
        }
        for text in [
            // A blank first line: sd-server passes it, Basalt finds no key.
            "\nsk-mine\n",
            "\n\nsk-mine\n\n",
            " \t\nsk-mine\n",
            "\r\nsk-mine\n",
            // A second line: a second key to sd-server, nothing to Basalt.
            "sk-mine\nsk-other\n",
            "sk-mine\n\nsk-other\n",
            "sk-mine\n\u{c}\n",
            // A carriage return ends Basalt's first line, not sd-server's.
            "\rsk-mine\n",
            "sk\r-mine\n",
            // What Basalt leaves out, white space or a byte order mark, is
            // part of the key to sd-server.
            "sk-mine\u{c}\n",
            "\u{b}sk-mine\n",
            "sk-mine\u{a0}\n",
            "\u{feff}sk-mine\n",
        ] {
            fs::write(&path, text).unwrap();
            let read = key_file(&dir).read();
            assert!(read.is_err(), "{text:?} read as {read:?}");
        }
    }

    #[test]
    fn a_key_llama_swap_would_read_as_a_macro_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        for key in ["sk-${x}", "${env.PATH}"] {
            let read = KeyFile::written(dir.path(), key).read();
            assert!(read.is_err(), "{key:?} read as {read:?}");
        }
        for key in ["sk-$x{y}", "sk-$", "sk-{x}$"] {
            let kept = KeyFile::written(dir.path(), key).read();
            assert_eq!(kept.unwrap().as_deref(), Some(key));
        }
    }

    #[test]
    fn a_key_llama_server_would_read_without_its_opening_quote_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        for key in ["\"sk-mine\"", "\"sk-mine", "\""] {
            let read = KeyFile::written(dir.path(), key).read();
            assert!(read.is_err(), "{key:?} read as {read:?}");
        }
        for key in ["sk\"mine", "sk-mine\""] {
            let kept = KeyFile::written(dir.path(), key).read();
            assert_eq!(kept.unwrap().as_deref(), Some(key));
        }
    }

    #[test]
    fn a_link_to_nothing_in_the_keys_place_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state").join("api-key");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(dir.path().join("gone"), &path).unwrap();
        assert_eq!(
            format!("{:#}", key_file(&dir).read_or_create().unwrap_err()),
            format!(
                "{} is in the way of a new API key but holds none; remove it, and the next \
                 `ai-ctl up` that starts the gateway creates a new one",
                path.display()
            )
        );
    }

    #[test]
    fn a_file_without_a_usable_key_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state").join("api-key");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // Empty, or what a header or llama-server's comma-separated list
        // would split.
        for text in ["", "\n", "two words", "one,two", "é"] {
            fs::write(&path, text).unwrap();
            for result in [
                key_file(&dir).read().map(|_| ()),
                key_file(&dir).read_or_create().map(|_| ()),
            ] {
                assert_eq!(
                    format!("{:#}", result.unwrap_err()),
                    format!(
                        "{} holds no API key its servers read alike; write the key alone on \
                         its first line, in printable ASCII without a space, a comma, a double \
                         quote at its start or `${{`, or remove the file, and the next `ai-ctl \
                         up` that starts the gateway creates a new one",
                        path.display()
                    ),
                    "{text:?}"
                );
            }
        }
    }
}

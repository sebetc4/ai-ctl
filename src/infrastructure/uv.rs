//! A build's own Python, with the packages its server imports, through the
//! `uv` command line.
//!
//! `uv` downloads the Python from the python-build-standalone releases and
//! the packages from PyPI, the first checked against the SHA-256 `uv` ships,
//! the others against those of the build's `uv.lock`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};

use crate::application::ports::PythonEnvironment;
use crate::domain::machine::{Tool, Version};
use crate::domain::recipe::{PYTHON, PYTHON_HOME};

use super::command;
use super::files::remove_dir_if_present;

/// Where `uv` puts the Python in the staged build, before it is moved to
/// its place.
const DOWNLOADS: &str = ".python";
/// The build's packages with their digests, as exported from its `uv.lock`.
const REQUIREMENTS: &str = "requirements.txt";
/// The caller's variables that would have `uv` (0.11.3, or a later one by
/// its reference) refuse the build's `uv.lock`, take other packages or
/// another Python than its recipe's, or work elsewhere: a user sets them for
/// projects of their own. Those of the network and its mirrors, of the
/// certificates and of the cache reach it, as does `UV_PYTHON_DOWNLOADS`,
/// the user's refusal of any download.
const SET_ASIDE: &[&str] = &[
    "UV_FROZEN",
    "UV_NO_GROUP",
    "UV_INDEX",
    "UV_DEFAULT_INDEX",
    "UV_INDEX_URL",
    "UV_EXTRA_INDEX_URL",
    "UV_FIND_LINKS",
    "UV_EXCLUDE",
    "UV_EXCLUDE_NEWER",
    "UV_PRERELEASE",
    "UV_RESOLUTION",
    "UV_FORK_STRATEGY",
    "UV_CONSTRAINT",
    "UV_OVERRIDE",
    "UV_LIBC",
    "UV_PYTHON_ARCH",
    "UV_PYTHON_CPYTHON_BUILD",
    // Another list of Pythons, with its own digests.
    "UV_PYTHON_DOWNLOADS_JSON_URL",
    "UV_PROJECT",
    "UV_WORKING_DIR",
    // Read despite `--no-config`.
    "UV_CONFIG_FILE",
];
/// Lines of a failed step's output that its error quotes.
const TAIL: usize = 20;

/// Installs each Python in the build it serves.
pub struct Uv {
    /// The `uv` program: `uv`, found on `PATH`.
    program: PathBuf,
}

impl Uv {
    pub fn new() -> Self {
        Self {
            program: "uv".into(),
        }
    }

    /// `uv` on `step`, such as `pip install`, without the settings of a
    /// `uv.toml` or a `pyproject.toml` around the working directory, nor the
    /// variables [`SET_ASIDE`].
    fn step(&self, step: &str) -> Command {
        let mut command = Command::new(&self.program);
        command.arg("--no-config").args(step.split(' '));
        for name in SET_ASIDE {
            command.env_remove(name);
        }
        command
    }
}

impl Default for Uv {
    fn default() -> Self {
        Self::new()
    }
}

impl PythonEnvironment for Uv {
    fn install(&self, dir: &Path, version: Version) -> Result<()> {
        let downloads = dir.join(DOWNLOADS);
        let interpreter = dir.join(PYTHON);
        let requirements = dir.join(REQUIREMENTS);

        // No link to it in the user's `~/.local/bin`.
        let mut python = self.step("python install");
        python
            .arg(version.to_string())
            .arg("--install-dir")
            .arg(&downloads)
            .arg("--no-bin");
        run("uv python install", python)?;
        take_python(&downloads, version, &dir.join(PYTHON_HOME))?;
        // `uv` marks each Python it installs as managed by it (PEP 668), and
        // Basalt's `doctor` then takes it for a distribution's, whose
        // packages need not be the lock's versions (#2850, v0.10.0): this
        // Python is the build's alone, its packages the lock's own.
        let marker = dir.join(PYTHON_HOME).join(format!(
            "lib/python{}.{}/EXTERNALLY-MANAGED",
            version.major, version.minor
        ));
        fs::remove_file(&marker).with_context(|| format!("cannot remove {}", marker.display()))?;

        // Read with the build's own Python: `uv` would look for another one,
        // or download it. `--locked` resolves a lock that disagrees with its
        // `pyproject.toml` again before it refuses it, and without
        // `--no-build` runs the code of a package that has no wheel to read
        // what it requires.
        let mut export = self.step("export");
        export
            .arg("--project")
            .arg(dir)
            .arg("--python")
            .arg(&interpreter)
            .args(["--locked", "--no-build"])
            .args(["--no-dev", "--no-emit-project"])
            .args(["--format", "requirements.txt", "--output-file"])
            .arg(&requirements);
        run("uv export", export)?;

        // Wheels only, so that no package runs code to install itself, and
        // copied, so that nothing in the build is shared with `uv`'s cache.
        let mut packages = self.step("pip install");
        packages
            .arg("--python")
            .arg(&interpreter)
            .arg("--require-hashes")
            .args(["--only-binary", ":all:", "--link-mode", "copy"])
            .arg("--requirements")
            .arg(&requirements);
        run("uv pip install", packages)
    }
}

/// Moves the Python `version` that `uv` left in `downloads` to `home`, and
/// removes the rest: `uv`'s own files, and a link to the Python by the path
/// it was installed at, which the build does not keep.
fn take_python(downloads: &Path, version: Version, home: &Path) -> Result<()> {
    let cannot_read = || format!("cannot read {}", downloads.display());
    let prefix = format!("cpython-{version}-");
    let mut installed = None;
    for entry in fs::read_dir(downloads).with_context(cannot_read)? {
        let entry = entry.with_context(cannot_read)?;
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            installed = Some(entry.path());
        }
    }
    let installed = installed
        .with_context(|| format!("uv left no Python {version} in {}", downloads.display()))?;
    fs::rename(&installed, home)
        .with_context(|| format!("cannot move {} to {}", installed.display(), home.display()))?;
    remove_dir_if_present(downloads)
}

/// Runs a step of the install; its error quotes the end of what `uv` printed.
fn run(step: &str, command: Command) -> Result<()> {
    let output = command::checked(
        command::execute(command, None),
        &command::not_found(Tool::Uv),
    )?;
    if output.success {
        return Ok(());
    }
    let lines: Vec<&str> = output.stderr.trim_end().lines().collect();
    if lines.is_empty() {
        bail!("`{step}` failed and printed nothing");
    }
    let tail = lines[lines.len().saturating_sub(TAIL)..].join("\n");
    Err(anyhow!("`{step}` failed:\n{tail}"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::domain::recipe::PYTHON;
    use crate::infrastructure::command::script;

    /// What `uv` 0.11.3 leaves in its `--install-dir`, `$6`: the Python, a
    /// link to it by its first path, and files of its own.
    const INSTALLS: &str = r#"if [ "$2 $3" = 'python install' ]; then
  python="$6/cpython-3.13.12-linux-x86_64-gnu"
  mkdir -p "$python/bin" "$python/lib/python3.13" "$6/.temp"
  touch "$python/bin/python3" "$python/lib/python3.13/EXTERNALLY-MANAGED" "$6/.lock"
  ln -s "$python" "$6/cpython-3.13-linux-x86_64-gnu"
fi
"#;

    struct Fixture {
        root: tempfile::TempDir,
        uv: Uv,
        /// The staged build.
        dir: PathBuf,
    }

    /// A staged build, and a `uv` that records its arguments then runs
    /// `body`.
    fn fixture(body: &str) -> Fixture {
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("uv");
        let calls = root.path().join("calls");
        script(
            &program,
            &format!("echo \"$*\" >> {}\n{body}", calls.display()),
        );
        let dir = root.path().join("staging");
        fs::create_dir(&dir).unwrap();
        Fixture {
            uv: Uv { program },
            dir,
            root,
        }
    }

    impl Fixture {
        fn install(&self) -> Result<()> {
            self.uv.install(&self.dir, Version::new(3, 13, 12))
        }

        /// The message of an install that fails, and the steps it ran.
        fn failure(&self) -> (String, usize) {
            let message = format!("{:#}", self.install().unwrap_err());
            (message, self.calls().len())
        }

        fn calls(&self) -> Vec<String> {
            let calls = fs::read_to_string(self.root.path().join("calls")).unwrap();
            calls.lines().map(str::to_owned).collect()
        }
    }

    #[test]
    fn a_build_gets_its_own_python_then_the_packages_of_its_lock() {
        let f = fixture(INSTALLS);
        f.install().unwrap();
        let dir = f.dir.display();
        assert_eq!(
            f.calls(),
            [
                format!("--no-config python install 3.13.12 --install-dir {dir}/.python --no-bin"),
                format!(
                    "--no-config export --project {dir} --python {dir}/{PYTHON} --locked --no-build \
                     --no-dev --no-emit-project --format requirements.txt --output-file \
                     {dir}/requirements.txt"
                ),
                format!(
                    "--no-config pip install --python {dir}/{PYTHON} --require-hashes \
                     --only-binary :all: --link-mode copy --requirements {dir}/requirements.txt"
                ),
            ]
        );
        assert!(f.dir.join(PYTHON).is_file());
        // Basalt's `doctor` checks the versions of the packages only on a
        // Python no package manager claims.
        assert!(
            !f.dir
                .join("python/lib/python3.13/EXTERNALLY-MANAGED")
                .exists()
        );
        // Neither uv's own files nor its link, which would dangle once the
        // build is renamed into place.
        let left: Vec<_> = fs::read_dir(&f.dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["python"]);
    }

    #[test]
    fn the_callers_variables_choose_no_package_of_a_build() {
        for step in ["python install", "export", "pip install"] {
            let command = Uv::new().step(step);
            let removed: Vec<_> = command
                .get_envs()
                .filter(|(_, value)| value.is_none())
                .map(|(name, _)| name.to_str().unwrap())
                .collect();
            // Seen to fail a step, or to change what it installs.
            for name in [
                "UV_FROZEN",
                "UV_NO_GROUP",
                "UV_DEFAULT_INDEX",
                "UV_INDEX_URL",
                "UV_EXCLUDE_NEWER",
                "UV_PRERELEASE",
                "UV_RESOLUTION",
                "UV_FORK_STRATEGY",
                "UV_CONSTRAINT",
                "UV_OVERRIDE",
                "UV_LIBC",
                "UV_PYTHON_CPYTHON_BUILD",
                "UV_PYTHON_DOWNLOADS_JSON_URL",
                "UV_CONFIG_FILE",
                "UV_WORKING_DIR",
                // Said by `uv`'s reference to choose an index, a package, a
                // Python or a project.
                "UV_INDEX",
                "UV_EXTRA_INDEX_URL",
                "UV_FIND_LINKS",
                "UV_EXCLUDE",
                "UV_PYTHON_ARCH",
                "UV_PROJECT",
            ] {
                assert!(removed.contains(&name), "{step}: {name} reaches uv");
            }
            // The network, its mirrors, the certificates, the cache and the
            // user's refusal of a download stay the user's.
            for name in [
                "UV_OFFLINE",
                "UV_HTTP_TIMEOUT",
                "UV_PYTHON_INSTALL_MIRROR",
                "UV_SYSTEM_CERTS",
                "UV_CACHE_DIR",
                "UV_PYTHON_DOWNLOADS",
            ] {
                assert!(!removed.contains(&name), "{step}: {name} is lost");
            }
        }
    }

    #[test]
    fn a_failed_step_stops_the_install_and_says_why() {
        // `uv python install` without a network.
        let f = fixture(
            "echo 'Downloading cpython' >&2\necho 'error: Failed to install' >&2\n\
             echo '  Caused by: Connection refused (os error 111)' >&2\nexit 1",
        );
        assert_eq!(
            f.failure(),
            (
                "`uv python install` failed:\nDownloading cpython\nerror: Failed to install\n  \
                 Caused by: Connection refused (os error 111)"
                    .to_owned(),
                1
            )
        );
        let f = fixture(&format!(
            "{INSTALLS}if [ $2 = export ]; then echo 'error: stale lock' >&2; exit 2; fi"
        ));
        let stale = "`uv export` failed:\nerror: stale lock".to_owned();
        assert_eq!(f.failure(), (stale, 2));
        let f = fixture(&format!("{INSTALLS}if [ $2 = pip ]; then exit 1; fi"));
        let silent = "`uv pip install` failed and printed nothing".to_owned();
        assert_eq!(f.failure(), (silent, 3));
    }

    #[test]
    fn a_long_failure_keeps_its_last_lines() {
        let f = fixture("for i in $(seq 1 30); do echo line $i >&2; done; exit 1");
        let (message, _) = f.failure();
        assert!(
            message.starts_with("`uv python install` failed:\nline 11\n"),
            "{message}"
        );
        assert!(message.ends_with("\nline 30"), "{message}");
    }

    #[test]
    fn a_uv_that_installs_no_such_python_is_told() {
        let f = fixture("mkdir -p \"$6/cpython-3.13.1-linux-x86_64-gnu\"");
        let downloads = f.dir.join(".python");
        let message = format!("uv left no Python 3.13.12 in {}", downloads.display());
        assert_eq!(f.failure(), (message, 1));
    }

    #[test]
    fn a_python_whose_mark_cannot_be_removed_installs_no_package() {
        let f = fixture("mkdir -p \"$6/cpython-3.13.12-linux-x86_64-gnu\"");
        let marker = f.dir.join("python/lib/python3.13/EXTERNALLY-MANAGED");
        let (message, steps) = f.failure();
        assert!(
            message.starts_with(&format!("cannot remove {}: ", marker.display())),
            "{message}"
        );
        assert_eq!(steps, 1);
    }

    #[test]
    fn a_machine_without_uv_is_told_how_to_install_it() {
        let uv = Uv {
            program: "/nonexistent/uv".into(),
        };
        let installed = uv.install(Path::new("/nonexistent"), Version::new(3, 13, 12));
        assert_eq!(
            format!("{:#}", installed.unwrap_err()),
            "uv not found; run `sudo dnf install uv`"
        );
    }
}

//! The gateway's configuration: what llama-swap runs, generated from the
//! inventory.
//!
//! Each model becomes one llama-swap entry whose command starts its backend
//! on the port llama-swap assigns, from a native build or in a container.
//! The file is written in the dialect
//! llama-swap reads: a command is split like a POSIX shell line once the
//! lines starting with `#` are dropped, and every `${…}` in any value is a
//! macro. Nothing escapes a `$`, so a value containing `${` is refused.
//! llama-swap and each backend but sd-server and Basalt take ai-ctl's API
//! key from their environment; sd-server and Basalt read the key file by
//! their own `--api-key-file`, whose path alone the file holds. llama-swap's `capacity` router runs models side
//! by side while their VRAM budgets fit in one pool, the GPU's memory.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::build::{Build, BuildId};
use super::gateway::Sha256;
use super::inventory::{
    BackendKind, Capabilities, Embedding, FlagValue, Flags, Inventory, Modality, Model,
};
use super::memory::FIRST_VICTIM;
use super::recipe::{LLAMA_CPP, PYTHON, PYTHON_ISOLATION};
use super::text::{is_control_or_separator, joined};

/// The macro llama-swap replaces with the port it assigns to a model.
pub const PORT: &str = "${PORT}";
/// The address a backend listens on: loopback, behind the gateway.
const HOST: &str = "127.0.0.1";
/// The readiness endpoint of every server but sd-server, which ai-ctl's
/// patches leave open to the gateway's check, sent without the key:
/// llama-server and Basalt answer 503 while the model loads, the others
/// answer once it is loaded.
const HEALTH: &str = "/health";
/// sd-server's readiness endpoint, its index, the one route but the
/// `OPTIONS` preflight it answers without the key. Under `--eager-load` it
/// listens only once every weight is read.
const SD_INDEX: &str = "/";
/// The route whisper-server transcribes on, OpenAI's, which the gateway
/// forwards under its own path.
const TRANSCRIPTIONS: &str = "/v1/audio/transcriptions";
/// The capacity router's pool every model takes its VRAM budget from.
const VRAM_POOL: &str = "vram";
/// The directory of the gateway's under which audiocpp_server's
/// configurations go, one per model.
const AUDIOCPP_DIR: &str = "audiocpp";
/// What a model's container is named after its ID, which the inventory
/// keeps to the characters a container name takes.
pub const CONTAINER_PREFIX: &str = "ai-ctl-";
/// The CDI device that gives a container every GPU.
pub const GPU_DEVICE: &str = "nvidia.com/gpu=all";
/// The variable of llama-swap's environment that holds ai-ctl's API key,
/// set by `up`; llama-swap refuses to start without it.
pub const API_KEY_VARIABLE: &str = "AI_CTL_API_KEY";
/// The variable llama-server reads its API key from, as `--api-key`, and
/// ai-ctl's patches make whisper-server and audiocpp_server read.
const KEY_VARIABLE: &str = "LLAMA_API_KEY";

/// What llama-swap writes to its standard output, which `up` sends to the
/// gateway's log.
const LOG_TO_STDOUT: &str = "# The gateway's log keeps the models' output too: llama-swap holds it in\n\
                             # memory only otherwise, and loses it when it stops.\n\
                             logToStdout: \"proxy,upstream\"\n\n";

/// The file of the gateway's directory that llama-swap keeps its activity in.
const ACTIVITY_STORE: &str = "activity.sqlite";
/// What the activity store holds, written beside its path.
const ACTIVITY_STORE_REASON: &[&str] = &[
    "llama-swap keeps a line a request here, for the language models as for the",
    "image and speech ones: its model, its duration and its tokens, and of a",
    "failed request the first 500 bytes of its error, which may quote the prompt;",
    "and a pause of the models, which a stop no longer ends. It holds the last",
    "1000 requests in memory only otherwise, and loses them when it stops.",
];

/// How long the web UI's session lasts unused, then in all, and why: since
/// v281 its cookie goes to every port of the host the UI was opened at, and
/// whoever takes it renews it past the first limit, a sign-out or not.
const UI_SESSION_TTL: &str = "30m";
const UI_SESSION_MAX_LIFETIME: &str = "8h";
const UI_SESSION_REASON: &[&str] = &[
    "A browser signed in to the web UI keeps the key's power in a cookie it also",
    "sends to the host's other ports: the session ends after 30 minutes unused,",
    "and 8 hours after the sign-in however often the cookie's holder renews it.",
];

/// Why llama-swap answers only a client that holds ai-ctl's API key,
/// written beside its `apiKeys`.
const API_KEYS_REASON: &[&str] = &[
    "Every request that reads data or runs a model needs ai-ctl's API key, which",
    "`ai-ctl up` passes to llama-swap in its environment, and llama-swap to each",
    "backend in its own; sd-server and Basalt read it from the file `up` keeps it in.",
];

/// The paths under `/upstream/<model>` that start no stopped model:
/// sd-server's jobs, then llama-swap's default, which the list replaces:
/// `DefaultUpstreamIgnorePathsPattern` of its `internal/config/upstream.go`,
/// read at v286, the pin's renewal reading it again.
const IGNORED_PATHS: &[&str] = &[
    "^/sdcpp/v1/jobs/",
    r".*\.(js|json|css|png|gif|jpg|jpeg|ico|txt)$",
];

/// Why a job's route starts no model, written beside `ignorePaths`.
const IGNORED_PATHS_REASON: &[&str] = &[
    "A job ends with its server: polling it once the server is stopped answers 409,",
    "where starting the model again would evict another to find no job.",
];

/// The key as the configuration reads it from llama-swap's environment.
fn key_macro() -> String {
    format!("${{env.{API_KEY_VARIABLE}}}")
}

/// Why a llama-server entry opens a new connection for every request,
/// written beside the setting. llama-server advertises keep-alive on a
/// streamed response, then closes the connection; llama-swap reuses it for
/// the next request, which fails.
const KEEP_ALIVE_REASON: &[&str] = &[
    "llama-server advertises keep-alive on a streamed response, then closes the",
    "connection: a request sent right after reuses it and fails with 502",
    "\"proxy error: EOF\" (llama-swap #1205), until llama.cpp v1.1.0 (#29680).",
];

/// llama.cpp's first release that keeps the connection of a streamed
/// response open as it advertises: #29680, fixed by #30492.
const KEEPS_ALIVE_FROM: [u64; 3] = [1, 1, 0];

/// Whether llama-swap must open a new connection for each request to a
/// llama-server run from `runtime`: all but a native build of a release
/// that holds the fix, the official images included.
fn opens_one_connection_per_request(runtime: &Runtime) -> bool {
    match runtime {
        Runtime::Native { build, .. } => LLAMA_CPP
            .tags
            .release(build.as_str())
            .is_none_or(|release| release[..] < KEEPS_ALIVE_FROM[..]),
        Runtime::Image(_) => true,
    }
}

/// Where a backend's program comes from on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runtime {
    /// The binary of an installed native build, and that build.
    Native { binary: PathBuf, build: BuildId },
    /// A container image whose entrypoint is the backend's server, run with
    /// podman.
    Image(String),
}

/// A command line, its words grouped by line: the program, then one option
/// with its value per line. The grouping only makes the file readable;
/// llama-swap joins the lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine(Vec<Vec<String>>);

impl CommandLine {
    pub fn lines(&self) -> &[Vec<String>] {
        &self.0
    }
}

/// One model as llama-swap serves it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEntry {
    /// The ID clients request.
    pub id: String,
    /// What stands before `cmd`: ai-ctl's `guard`, which gives its place to
    /// the server once the machine's RAM holds it.
    pub guard: Vec<String>,
    /// The command that starts the backend on `${PORT}`.
    pub cmd: CommandLine,
    /// The command that stops it; llama-swap sends the command SIGTERM when
    /// absent.
    pub cmd_stop: Option<Vec<String>>,
    /// Where llama-swap forwards the model's requests.
    pub proxy: String,
    /// The path that answers 200 once the backend is ready.
    pub check_endpoint: &'static str,
    /// Seconds without a request before llama-swap stops the backend; never
    /// when absent.
    pub ttl: Option<u32>,
    /// A new connection to the backend for every request; see
    /// [`KEEP_ALIVE_REASON`].
    pub disable_keep_alives: bool,
    /// The variables llama-swap adds to the backend's environment, each
    /// `NAME=value`.
    pub env: Vec<String>,
    /// The configuration file the backend's server reads its model from,
    /// which `up` writes before it starts the gateway.
    pub file: Option<ConfigFile>,
    /// What the model takes of the card; none for one that runs on the CPU,
    /// which the router then never evicts, nor another for it.
    pub vram: Option<VramShare>,
    /// What `/v1/models` tells clients the model can do, before any load;
    /// llama-swap's own discovery asks the backend without the key, which
    /// it refuses.
    pub capabilities: Option<Capabilities>,
    /// What `/v1/models` tells clients of the vectors of a model that
    /// embeds, beside its capabilities.
    pub vectors: Option<Vectors>,
    /// The requests llama-swap passes on at once, refusing the next.
    pub concurrency_limit: Option<u32>,
}

/// What a client needs to know of a model's vectors to build an index on
/// them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vectors {
    pub embedding: Embedding,
    /// What changes when the vectors may, as [`vectors_identity`] writes it;
    /// none when a file of the model could not be read.
    pub identity: Option<String>,
}

/// A model's part of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VramShare {
    /// Its VRAM budget, in MiB, which is also what evicting it costs:
    /// loading it again reads back about as many bytes.
    pub budget_mib: u32,
    /// What it takes of the pool, in MiB: its budget, or the pool's whole
    /// limit when its budget exceeds it, so that it runs alone.
    pub capacity_mib: u64,
}

/// The guard's flag for a server in a container, which podman puts in a
/// group of its own.
const IN_A_CONTAINER: &str = "--container";
/// The guard's flag for a server of a native build of llama.cpp, which no
/// configuration file of llama.cpp's own may change.
const ON_LLAMA_CPP: &str = "--llama-cpp";

impl ModelEntry {
    /// Whether the guard starts its server in a scope of the user's systemd.
    pub fn runs_in_a_scope(&self) -> bool {
        !self.guard.iter().any(|word| word == IN_A_CONTAINER)
    }
}

/// What the models' commands name of this machine beside their servers: the
/// files these read, and the guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerFiles<'a> {
    /// The gateway's directory, under which `up` writes those the
    /// configuration holds, and llama-swap its activity store.
    pub dir: &'a Path,
    /// The file that keeps ai-ctl's API key.
    pub api_key: &'a Path,
    /// ai-ctl's own program, whose `guard` stands at the head of each
    /// command.
    pub guard: &'a Path,
}

/// A file a model's server reads, written beside the gateway's
/// configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigFile {
    pub path: PathBuf,
    pub content: String,
}

/// The GPU's memory, which llama-swap's capacity router shares among the
/// models it runs together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pool {
    /// The GPU memory processes can allocate, in MiB.
    pub gpu_mib: u64,
    /// What models running together leave free of it, in MiB.
    pub margin_mib: u32,
}

impl Pool {
    /// What the models running together may take: the GPU's memory less
    /// the margin, in MiB.
    pub fn limit_mib(self) -> u64 {
        self.gpu_mib.saturating_sub(u64::from(self.margin_mib))
    }
}

/// The whole configuration, ready to be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayConfig {
    /// One entry per model, in the inventory's order.
    pub models: Vec<ModelEntry>,
    pub pool: Pool,
    /// The database llama-swap keeps its activity in.
    pub activity_store: String,
    /// The models loaded when the gateway starts.
    pub preload: Vec<String>,
    /// Whether a model's server runs jobs a client polls, as sd-server does.
    pub runs_jobs: bool,
}

/// Why the inventory cannot be written as a configuration.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("backend `{0}` has no program resolved for it")]
    Unresolved(String),
    #[error(
        "model `{model}`: `{text}` contains `${{`, which llama-swap reads as a macro and cannot escape"
    )]
    Macro { model: String, text: String },
    #[error(
        "model `{model}`: {text:?} contains a control character, a line separator, U+FFFE or U+FFFF"
    )]
    ControlCharacter { model: String, text: String },
    #[error("model `{model}`: path {path:?} is not valid UTF-8")]
    NonUtf8Path { model: String, path: PathBuf },
    #[error(
        "model `{model}` runs in a container, which cannot mount {path:?}: a volume path cannot contain `:`"
    )]
    VolumePath { model: String, path: PathBuf },
    #[error(
        "the inventory's margin of {margin_mib} MiB (vram_margin_mib) leaves the models nothing \
         of the GPU's {gpu_mib} usable MiB"
    )]
    NoPool { margin_mib: u32, gpu_mib: u64 },
    #[error(
        "model `{model}` needs {vram_mib} MiB (vram_mib), more than the GPU's {gpu_mib} usable MiB"
    )]
    PastTheCard {
        model: String,
        vram_mib: u32,
        gpu_mib: u64,
    },
    #[error(
        "llama-swap's configuration cannot hold {path:?}: {}",
        own_path_remedy(variable)
    )]
    OwnPath {
        /// The environment variable that moves ai-ctl's directory holding
        /// the path.
        variable: &'static str,
        path: PathBuf,
    },
    #[error("llama-swap's configuration cannot hold {0:?}, ai-ctl's own program: {PROGRAM_REMEDY}")]
    Program(PathBuf),
}

/// How to give ai-ctl's program, which heads each model's command, a path the
/// configuration can hold.
pub const PROGRAM_REMEDY: &str = "install ai-ctl at an absolute path that is UTF-8, with no `${`, \
                                  control character, line separator, U+FFFE or U+FFFF";

/// How to move ai-ctl's directory under `variable` to a path the
/// configuration can hold, with the variable: the variable alone would leave
/// ai-ctl's builds, releases and key behind it.
pub fn own_path_remedy(variable: &str) -> String {
    format!(
        "move the `ai-ctl` directory under {variable}, or under its default in the home directory \
         when it is unset, into a directory whose absolute path is UTF-8, with no `${{`, `?`, \
         control character, line separator, U+FFFE or U+FFFF, and set {variable} to that \
         directory"
    )
}

/// Every reason the inventory cannot be written as a configuration, in the
/// inventory's order.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}", joined(.0))]
pub struct InvalidConfig(pub Vec<ConfigError>);

/// The models of `inventory` that need more than the `gpu_mib` usable MiB of
/// the GPU, whatever they run on.
pub fn past_the_card(inventory: &Inventory, gpu_mib: u64) -> Vec<ConfigError> {
    inventory
        .models()
        .iter()
        .filter_map(|model| Some((model, model.vram_mib?)))
        .filter(|&(_, vram_mib)| u64::from(vram_mib) > gpu_mib)
        .map(|(model, vram_mib)| ConfigError::PastTheCard {
            model: model.id.clone(),
            vram_mib,
            gpu_mib,
        })
        .collect()
}

/// What changes when the vectors a model computes may: `build`, which runs
/// it, the device, and `files`, the digests of its files in the order of
/// their keys.
pub fn vectors_identity(build: &Build, files: &[Sha256]) -> String {
    let Build {
        project,
        id,
        built_at,
        ..
    } = build;
    let mut identity = format!("{project} {id} {built_at} cpu");
    for digest in files {
        let _ = write!(identity, " sha256:{digest}");
    }
    identity
}

/// Generates the configuration of `inventory` for a GPU of `gpu_mib` usable
/// MiB, each backend running the program `runtimes` gives for its ID. Only
/// the backends a model uses need one. The files a server reads are where
/// `server_files` says, and `identities` gives the identity of the vectors of
/// each model that embeds, by model. Every value the configuration cannot hold is listed
/// in one error.
pub fn generate(
    inventory: &Inventory,
    runtimes: &BTreeMap<String, Runtime>,
    gpu_mib: u64,
    server_files: ServerFiles,
    identities: &BTreeMap<String, String>,
) -> Result<GatewayConfig, InvalidConfig> {
    let pool = Pool {
        gpu_mib,
        margin_mib: inventory.gateway().vram_margin_mib,
    };
    let errors = RefCell::new(past_the_card(inventory, gpu_mib));
    let models = inventory
        .models()
        .iter()
        .filter_map(|model| {
            let identity = identities.get(&model.id).cloned();
            entry(
                inventory,
                model,
                identity,
                runtimes,
                server_files,
                pool,
                &errors,
            )
        })
        .collect();
    let mut errors = errors.into_inner();
    if pool.limit_mib() == 0 {
        errors.push(ConfigError::NoPool {
            margin_mib: pool.margin_mib,
            gpu_mib,
        });
    }
    let refused_program = runtimes
        .values()
        .filter_map(|runtime| match runtime {
            Runtime::Native { binary, .. } => Some(binary.as_path()),
            Runtime::Image(_) => None,
        })
        .find(|path| !fits_the_configuration(path));
    let store_path = server_files.dir.join(ACTIVITY_STORE);
    let activity_store = lossy(&store_path);
    // One path speaks for its directory, whose every path breaks the same
    // rules; `?` ends the store's path alone, for llama-swap's SQLite driver.
    let refused_in_state = [store_path.as_path(), server_files.api_key]
        .into_iter()
        .find(|path| !fits_the_configuration(path))
        .or_else(|| activity_store.contains('?').then_some(&store_path));
    for (variable, refused) in [
        ("XDG_DATA_HOME", refused_program),
        ("XDG_STATE_HOME", refused_in_state),
    ] {
        errors.extend(refused.map(|path| ConfigError::OwnPath {
            variable,
            path: path.to_owned(),
        }));
    }
    if !fits_the_configuration(server_files.guard) {
        errors.push(ConfigError::Program(server_files.guard.to_owned()));
    }
    if !errors.is_empty() {
        return Err(InvalidConfig(errors));
    }
    let preload = inventory
        .models()
        .iter()
        .filter(|model| model.preload)
        .map(|model| model.id.clone())
        .collect();
    let runs_jobs = inventory.models().iter().any(|model| {
        inventory
            .backend(&model.backend)
            .is_some_and(|backend| backend.kind == BackendKind::SdServer)
    });
    Ok(GatewayConfig {
        models,
        pool,
        activity_store,
        preload,
        runs_jobs,
    })
}

/// Whether the configuration can hold `path`, one of ai-ctl's own
/// directories'.
fn fits_the_configuration(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|text| !text.contains("${") && !text.chars().any(is_control_or_separator))
}

/// One of ai-ctl's own paths as the configuration writes it, [`generate`]
/// refusing one that is not UTF-8.
fn lossy(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The entry of `model`, taking its budget from `pool`, each error found
/// in it added to `errors`; `None` when its backend has no program, which
/// leaves nothing to check.
fn entry(
    inventory: &Inventory,
    model: &Model,
    identity: Option<String>,
    runtimes: &BTreeMap<String, Runtime>,
    server_files: ServerFiles,
    pool: Pool,
    errors: &RefCell<Vec<ConfigError>>,
) -> Option<ModelEntry> {
    let Some((backend, runtime)) = inventory
        .backend(&model.backend)
        .and_then(|backend| Some((backend, runtimes.get(&backend.id)?)))
    else {
        errors
            .borrow_mut()
            .push(ConfigError::Unresolved(model.backend.clone()));
        return None;
    };
    let text = Text {
        model: &model.id,
        errors,
    };
    let id = model.id.clone();
    let kind = backend.kind;
    let (arguments, file) = match kind {
        BackendKind::LlamaServer => (llama_server(inventory, model, text), None),
        BackendKind::WhisperServer => (whisper_server(inventory, model, text), None),
        BackendKind::SdServer => {
            let arguments = sd_server(inventory, model, text, server_files.api_key);
            (arguments, None)
        }
        BackendKind::AudiocppServer => {
            let (arguments, file) = audiocpp_server(inventory, model, text, server_files.dir);
            (arguments, Some(file))
        }
        BackendKind::Basalt => (basalt(inventory, model, text, server_files.api_key), None),
    };
    let in_a_container = matches!(runtime, Runtime::Image(_));
    let guard = guard(inventory, model, server_files.guard, in_a_container);
    let (mut lines, cmd_stop) = match runtime {
        Runtime::Native { binary, .. } => (vec![vec![lossy(binary)]], None),
        Runtime::Image(image) => {
            let name = format!("{CONTAINER_PREFIX}{}", model.id);
            let lines = container(inventory.models_dir(), image, &name, text);
            (
                lines,
                Some(vec!["podman".to_owned(), "stop".to_owned(), name]),
            )
        }
    };
    lines.extend(arguments);
    Some(ModelEntry {
        id,
        guard,
        cmd: CommandLine(lines),
        cmd_stop,
        proxy: format!("http://{HOST}:{PORT}"),
        check_endpoint: match kind {
            BackendKind::SdServer => SD_INDEX,
            _ => HEALTH,
        },
        ttl: model.ttl,
        disable_keep_alives: kind == BackendKind::LlamaServer
            && opens_one_connection_per_request(runtime),
        // sd-server and Basalt read the gateway's key from its file, the
        // others from their environment.
        env: match kind {
            BackendKind::SdServer => Vec::new(),
            // Basalt runs on its build's own Python, as its smoke test does.
            BackendKind::Basalt => PYTHON_ISOLATION
                .iter()
                .map(|(name, value)| format!("{name}={value}"))
                .collect(),
            _ => vec![format!("{KEY_VARIABLE}={}", key_macro())],
        },
        file,
        vram: model.vram_mib.map(|budget_mib| VramShare {
            budget_mib,
            capacity_mib: u64::from(budget_mib).min(pool.limit_mib()),
        }),
        capabilities: inventory.capabilities(kind, model),
        vectors: model.embedding.as_ref().map(|embedding| Vectors {
            embedding: Embedding {
                dimension: embedding.dimension,
                document: text.checked_lines(&embedding.document),
                query: text.checked_lines(&embedding.query),
            },
            identity,
        }),
        concurrency_limit: model.concurrency_limit,
    })
}

/// Why no server of a native build of llama.cpp starts while `files`, the
/// configuration files of llama.cpp's own that exist where it looks for
/// them, are there, and what to do about it; `None` without one.
/// llama-server v1.2.0 applies such a file before its variables and its
/// command, and has no flag that turns it off.
pub fn llama_cpp_config_fault(files: &[PathBuf]) -> Option<(String, String)> {
    if files.is_empty() {
        return None;
    }
    let files: Vec<String> = files.iter().map(|file| lossy(file)).collect();
    let files = files.join(" and ");
    Some((
        format!(
            "llama-server applies {files} before its command: an `api-key` there is a second \
             key, and an option the inventory does not give a model is taken from there"
        ),
        format!("remove or rename {files}"),
    ))
}

/// What each command starts with: ai-ctl's `guard`, which gives its place to
/// the server that follows it, so that llama-swap holds the server's own
/// process. It checks the machine's RAM when the model declares what it
/// needs and the inventory what it keeps free, and that no configuration
/// file of llama.cpp's own exists when the server is a native build of it.
fn guard(
    inventory: &Inventory,
    model: &Model,
    program: &Path,
    in_a_container: bool,
) -> Vec<String> {
    let mut words = vec![
        lossy(program),
        "guard".to_owned(),
        "--model".to_owned(),
        model.id.clone(),
    ];
    if let Some((ram_mib, reserve_mib)) = model.ram_mib.zip(inventory.gateway().ram_reserve_mib) {
        words.extend(["--ram-mib".to_owned(), ram_mib.to_string()]);
        words.extend(["--reserve-mib".to_owned(), reserve_mib.to_string()]);
    }
    if in_a_container {
        words.push(IN_A_CONTAINER.to_owned());
    }
    if inventory.runs_on(model, LLAMA_CPP.project) {
        words.push(ON_LLAMA_CPP.to_owned());
    }
    words.push("--".to_owned());
    words
}

/// `podman run` of `image`, whose entrypoint is the server, in the
/// foreground so that llama-swap holds its process.
///
/// The container is removed when it stops, and replaces one of the same name
/// a crash left behind. It never pulls: a pull of several GB would outlast
/// llama-swap's health check, so `up` pulls a missing image first. It shares
/// the host's network, so the server binds loopback as a native build does,
/// with no forwarder on the path the bench measures; the image's own health
/// check, on port 8080, would probe the gateway, and is turned off. It runs
/// outside SELinux separation, so the models directory needs no relabelling;
/// it is mounted read-only at its host path, which keeps the models' paths.
/// The key's variable passes from llama-swap's environment into the
/// container's. Podman marks the server as the first program stopped when
/// the RAM runs out, as the guard marks a native one.
fn container(models_dir: &Path, image: &str, name: &str, text: Text) -> Vec<Vec<String>> {
    let dir = text.path(models_dir);
    if dir.contains(':') {
        text.refuse(ConfigError::VolumePath {
            model: text.model.to_owned(),
            path: models_dir.to_owned(),
        });
    }
    let words = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect();
    vec![
        words(&["podman", "run"]),
        words(&["--rm"]),
        words(&["--replace"]),
        words(&["--name", name]),
        words(&["--pull=never"]),
        words(&["--no-healthcheck"]),
        words(&["--network", "host"]),
        words(&["--security-opt", "label=disable"]),
        words(&["--device", GPU_DEVICE]),
        words(&["--oom-score-adj", FIRST_VICTIM]),
        words(&["--env", KEY_VARIABLE]),
        words(&["--volume", &format!("{dir}:{dir}:ro")]),
        vec![text.checked(image)],
    ]
}

/// llama-server's arguments: loopback and `${PORT}`, named after the model,
/// with `/metrics`, the model's files, its context size, and the kind's
/// default flags overlaid with its own.
fn llama_server(inventory: &Inventory, model: &Model, text: Text) -> Vec<Vec<String>> {
    let mut lines = vec![
        vec!["--host".to_owned(), HOST.to_owned()],
        vec!["--port".to_owned(), PORT.to_owned()],
        vec!["--alias".to_owned(), model.id.clone()],
        vec!["--metrics".to_owned()],
    ];
    lines.extend(files(inventory, BackendKind::LlamaServer, model, text));
    if let Some(ctx_size) = model.ctx_size.map(|size| size.to_string()) {
        lines.push(vec!["--ctx-size".to_owned(), ctx_size.clone()]);
        if model.embedding.is_some() {
            lines.extend(embedding_options(&ctx_size));
        }
    }
    lines.extend(flags(inventory, BackendKind::LlamaServer, model, text));
    lines
}

/// What makes a llama-server embed on the CPU. `--device none` is what keeps
/// it off the GPU, of which it holds about 1 GiB under `--n-gpu-layers 0`
/// alone. The ubatch holds the whole window: a model whose attention is not
/// causal refuses a text longer than it.
fn embedding_options(ctx_size: &str) -> Vec<Vec<String>> {
    [
        &["--embeddings"][..],
        &["--device", "none"],
        &["--n-gpu-layers", "0"],
        &["--batch-size", ctx_size],
        &["--ubatch-size", ctx_size],
        &["--parallel", "1"],
    ]
    .iter()
    .map(|words| words.iter().map(|&word| word.to_owned()).collect())
    .collect()
}

/// whisper-server's arguments: loopback and `${PORT}`, transcribing on
/// OpenAI's route, with the model's files and the kind's default flags
/// overlaid with its own.
fn whisper_server(inventory: &Inventory, model: &Model, text: Text) -> Vec<Vec<String>> {
    let mut lines = vec![
        vec!["--host".to_owned(), HOST.to_owned()],
        vec!["--port".to_owned(), PORT.to_owned()],
        vec!["--inference-path".to_owned(), TRANSCRIPTIONS.to_owned()],
    ];
    lines.extend(files(inventory, BackendKind::WhisperServer, model, text));
    lines.extend(flags(inventory, BackendKind::WhisperServer, model, text));
    lines
}

/// sd-server's arguments: loopback and `${PORT}`, its weights read whole
/// before it listens, the key from the
/// file `api_key`, without which the server does not start; then the
/// model's files and the kind's default flags overlaid with its own.
fn sd_server(inventory: &Inventory, model: &Model, text: Text, api_key: &Path) -> Vec<Vec<String>> {
    let mut lines = vec![
        vec!["--listen-ip".to_owned(), HOST.to_owned()],
        vec!["--listen-port".to_owned(), PORT.to_owned()],
        vec!["--eager-load".to_owned()],
        vec!["--api-key-file".to_owned(), lossy(api_key)],
    ];
    lines.extend(files(inventory, BackendKind::SdServer, model, text));
    lines.extend(flags(inventory, BackendKind::SdServer, model, text));
    lines
}

/// Basalt's arguments: its server, on the build's own Python, read from the
/// build's directory, which `basalt serve` enters before it starts the
/// server, as the build's smoke test does; loopback and `${PORT}`, named
/// after the model, the key from the file `api_key`; the model's pack and its
/// context; a 503 from `/health` until the model is loaded, where Basalt
/// answers 200 by default; no local file a request may name, a request
/// through the gateway coming from this machine; then the kind's default
/// flags overlaid with the model's own.
fn basalt(inventory: &Inventory, model: &Model, text: Text, api_key: &Path) -> Vec<Vec<String>> {
    let mut lines = vec![
        vec!["serve".to_owned()],
        vec!["--python".to_owned(), PYTHON.to_owned()],
        vec!["--host".to_owned(), HOST.to_owned()],
        vec!["--port".to_owned(), PORT.to_owned()],
        vec!["--alias".to_owned(), model.id.clone()],
        vec!["--api-key-file".to_owned(), lossy(api_key)],
    ];
    lines.extend(files(inventory, BackendKind::Basalt, model, text));
    if let Some(ctx_size) = model.ctx_size {
        lines.push(vec!["--max-context".to_owned(), ctx_size.to_string()]);
    }
    lines.push(vec!["--health-loading".to_owned(), "503".to_owned()]);
    lines.push(vec!["--image-remote-only".to_owned()]);
    lines.extend(flags(inventory, BackendKind::Basalt, model, text));
    lines
}

/// audiocpp_server's arguments: the configuration ai-ctl writes for the
/// model under `files_dir`, the UI off, loopback and `${PORT}`, then the
/// kind's default flags overlaid with the model's own; and that
/// configuration.
fn audiocpp_server(
    inventory: &Inventory,
    model: &Model,
    text: Text,
    files_dir: &Path,
) -> (Vec<Vec<String>>, ConfigFile) {
    let path = files_dir
        .join(AUDIOCPP_DIR)
        .join(format!("{}.json", model.id));
    let mut lines = vec![
        vec!["--config".to_owned(), lossy(&path)],
        vec!["--no-ui".to_owned()],
        vec!["--host".to_owned(), HOST.to_owned()],
        vec!["--port".to_owned(), PORT.to_owned()],
    ];
    lines.extend(flags(inventory, BackendKind::AudiocppServer, model, text));
    let content = audiocpp_config(inventory, model, text);
    (lines, ConfigFile { path, content })
}

/// The configuration audiocpp_server reads: the model alone, its weights
/// its `model` file or its directory, loaded before the server answers so
/// that ready means loaded; the UI off; and its voices when it has some.
/// The command line gives the address. The YAML carries this file as a
/// comment, so each text the inventory leaves free is checked as the YAML's
/// are; the model's ID, which the inventory limits to ASCII letters,
/// digits, `.`, `_` and `-`, needs no check.
fn audiocpp_config(inventory: &Inventory, model: &Model, text: Text) -> String {
    use serde_json::{Map, Value};

    let fields = &model.audiocpp;
    let dir = inventory.model_dir(model);
    let weights = match model.files.get("model") {
        Some(file) => dir.join(file),
        None => dir,
    };
    let mut entry = Map::new();
    entry.insert("id".into(), Value::from(model.id.clone()));
    let family = fields.family.as_deref().unwrap_or_default();
    entry.insert("family".into(), Value::from(text.checked(family)));
    entry.insert("path".into(), Value::from(text.path(&weights)));
    for (key, field) in [("task", &fields.task), ("mode", &fields.mode)] {
        if let Some(field) = field {
            entry.insert(key.into(), Value::from(text.checked(field)));
        }
    }
    if !fields.session_options.is_empty() {
        let mut options = Map::new();
        for (option, value) in &fields.session_options {
            let value = match value {
                FlagValue::Bool(value) => Value::from(*value),
                FlagValue::Int(number) => Value::from(*number),
                FlagValue::Float(number) => Value::from(*number),
                FlagValue::Text(value) => Value::from(text.checked(value)),
            };
            options.insert(text.checked(option), value);
        }
        entry.insert("session_options".into(), Value::Object(options));
    }

    let mut config = Map::new();
    config.insert("lazy_load".into(), Value::from(false));
    config.insert("ui".into(), Value::from(false));
    if let Some(voices) = &fields.voices {
        let voices = inventory.models_dir().join(voices);
        config.insert("voice_dir".into(), Value::from(text.path(&voices)));
    }
    config.insert("models".into(), Value::Array(vec![Value::Object(entry)]));
    format!("{:#}\n", Value::Object(config))
}

/// The model's files, each its flag and its path, its weights first.
fn files(inventory: &Inventory, kind: BackendKind, model: &Model, text: Text) -> Vec<Vec<String>> {
    let dir = inventory.model_dir(model);
    let (first, others): (Vec<_>, Vec<_>) = model
        .files
        .iter()
        .partition(|(flag, _)| kind.model_files().contains(&flag.as_str()));
    first
        .into_iter()
        .chain(others)
        .map(|(flag, file)| vec![text.option(flag), text.path(&dir.join(file))])
        .collect()
}

/// ai-ctl's own defaults for a kind, which the inventory's override.
/// whisper-server decodes a request that names no language as English
/// otherwise, as docs/audio/whisper-cpp.md §2 records under "Language".
fn builtin_flags(kind: BackendKind) -> Flags {
    match kind {
        BackendKind::WhisperServer => {
            Flags::from([("language".to_owned(), FlagValue::Text("auto".to_owned()))])
        }
        _ => Flags::new(),
    }
}

/// The kind's flags: ai-ctl's defaults, overlaid with the inventory's, then
/// with the model's own; `false` leaves a flag out.
fn flags(inventory: &Inventory, kind: BackendKind, model: &Model, text: Text) -> Vec<Vec<String>> {
    let mut flags = builtin_flags(kind);
    flags.extend(inventory.flags(kind, model));
    let mut lines = Vec::new();
    for (flag, value) in &flags {
        let value = match value {
            FlagValue::Bool(false) => continue,
            FlagValue::Bool(true) => None,
            FlagValue::Int(number) => Some(number.to_string()),
            FlagValue::Float(number) => Some(number.to_string()),
            FlagValue::Text(value) => Some(text.checked(value)),
        };
        lines.push(std::iter::once(text.option(flag)).chain(value).collect());
    }
    lines
}

/// Checks the text an inventory puts in the configuration, on behalf of one
/// model: each text comes back as it is, and each rule it breaks goes to
/// `errors`, so that one generation lists them all.
#[derive(Clone, Copy)]
struct Text<'a> {
    model: &'a str,
    errors: &'a RefCell<Vec<ConfigError>>,
}

impl Text<'_> {
    fn refuse(self, error: ConfigError) {
        self.errors.borrow_mut().push(error);
    }

    fn checked(self, text: &str) -> String {
        if text.contains("${") {
            self.refuse(ConfigError::Macro {
                model: self.model.to_owned(),
                text: text.to_owned(),
            });
        }
        // llama-swap's YAML parser also ends a line at U+2028 and U+2029,
        // which would end the `cmd` block.
        if text.chars().any(is_control_or_separator) {
            self.refuse(ConfigError::ControlCharacter {
                model: self.model.to_owned(),
                text: text.to_owned(),
            });
        }
        text.to_owned()
    }

    /// A text whose line breaks the configuration escapes.
    fn checked_lines(self, text: &str) -> String {
        for line in text.split('\n') {
            self.checked(line);
        }
        text.to_owned()
    }

    fn option(self, flag: &str) -> String {
        self.checked(&format!("--{flag}"))
    }

    fn path(self, path: &Path) -> String {
        match path.to_str() {
            Some(text) => self.checked(text),
            None => {
                self.refuse(ConfigError::NonUtf8Path {
                    model: self.model.to_owned(),
                    path: path.to_owned(),
                });
                path.to_string_lossy().into_owned()
            }
        }
    }
}

impl GatewayConfig {
    /// The files its models' servers read, which must be written before
    /// the gateway starts.
    pub fn files(&self) -> Vec<ConfigFile> {
        self.models
            .iter()
            .filter_map(|model| model.file.clone())
            .collect()
    }

    /// The configuration as llama-swap reads it.
    pub fn to_yaml(&self) -> String {
        let mut out = String::from(
            "# llama-swap's configuration, generated by ai-ctl from its inventory.\n\
             # `ai-ctl up` writes it again: change the inventory instead.\n\n",
        );
        out.push_str(LOG_TO_STDOUT);
        write_comment(&mut out, "", API_KEYS_REASON);
        let _ = writeln!(out, "apiKeys: [{}]\n", quoted(&key_macro()));
        write_comment(&mut out, "", ACTIVITY_STORE_REASON);
        let _ = writeln!(out, "store:\n  path: {}\n", quoted(&self.activity_store));
        write_comment(&mut out, "", UI_SESSION_REASON);
        let _ = writeln!(
            out,
            "ui:\n  session:\n    ttl: {UI_SESSION_TTL}\n    maxLifetime: {UI_SESSION_MAX_LIFETIME}\n"
        );
        if self.models.is_empty() {
            out.push_str("models: {}\n");
        } else {
            out.push_str("models:\n");
        }
        for model in &self.models {
            write_model(&mut out, model);
        }
        if !self.models.is_empty() {
            write_routing(&mut out, self.pool);
        }
        if self.runs_jobs {
            out.push('\n');
            write_comment(&mut out, "", IGNORED_PATHS_REASON);
            out.push_str("upstream:\n  ignorePaths:\n");
            for path in IGNORED_PATHS {
                let _ = writeln!(out, "    - {}", quoted(path));
            }
        }
        if !self.preload.is_empty() {
            out.push_str("\nhooks:\n  on_startup:\n    preload:\n");
            for id in &self.preload {
                let _ = writeln!(out, "      - {}", quoted(id));
            }
        }
        out
    }
}

/// Whether `config`, a configuration [`GatewayConfig::to_yaml`] wrote,
/// starts `program` for one of its models: a native model's command holds
/// its program alone on a line, the one after the guard's.
pub fn starts_program(config: &str, program: &Path) -> bool {
    let Some(program) = program.to_str() else {
        return false;
    };
    let word = shell_word(program);
    config.lines().any(|line| line.trim() == word)
}

fn write_model(out: &mut String, model: &ModelEntry) {
    let _ = writeln!(out, "  {}:", quoted(&model.id));
    if let Some(file) = &model.file {
        let path = file.path.display();
        let _ = writeln!(
            out,
            "    # The server reads {path}, which `ai-ctl up` writes:"
        );
        for line in file.content.lines() {
            let _ = writeln!(out, "    #   {line}");
        }
    }
    out.push_str("    cmd: |\n");
    for line in std::iter::once(&model.guard).chain(model.cmd.lines()) {
        let words: Vec<String> = line.iter().map(|word| shell_word(word)).collect();
        let _ = writeln!(out, "      {}", words.join(" "));
    }
    if let Some(cmd_stop) = &model.cmd_stop {
        let words: Vec<String> = cmd_stop.iter().map(|word| shell_word(word)).collect();
        let _ = writeln!(out, "    cmdStop: {}", quoted(&words.join(" ")));
    }
    let _ = writeln!(out, "    proxy: {}", quoted(&model.proxy));
    let _ = writeln!(out, "    checkEndpoint: {}", quoted(model.check_endpoint));
    if !model.env.is_empty() {
        out.push_str("    env:\n");
        for variable in &model.env {
            let _ = writeln!(out, "      - {}", quoted(variable));
        }
    }
    if let Some(ttl) = model.ttl {
        let _ = writeln!(out, "    ttl: {ttl}");
    }
    if model.disable_keep_alives {
        write_comment(out, "    ", KEEP_ALIVE_REASON);
        out.push_str("    disableKeepAlives: true\n");
    }
    if let Some(capabilities) = &model.capabilities {
        write_capabilities(out, capabilities);
    }
    if let Some(vectors) = &model.vectors {
        write_vectors(out, vectors);
    }
    if let Some(limit) = model.concurrency_limit {
        let _ = writeln!(out, "    concurrencyLimit: {limit}");
    }
    if let Some(vram) = model.vram {
        write_vram(out, vram);
    }
}

fn write_vram(out: &mut String, vram: VramShare) {
    let VramShare {
        budget_mib,
        capacity_mib,
    } = vram;
    if capacity_mib < u64::from(budget_mib) {
        let _ = writeln!(
            out,
            "    # Its budget of {budget_mib} MiB exceeds the pool's {capacity_mib}: it takes all of it,"
        );
        out.push_str("    # and runs alone.\n");
    }
    let _ = writeln!(out, "    capacities:\n      {VRAM_POOL}: {capacity_mib}");
    let _ = writeln!(out, "    evict_cost: {budget_mib}");
}

/// The model's `capabilities`, each modality by llama-swap's name; a field
/// llama-swap reads as unset when zero is left out.
fn write_capabilities(out: &mut String, capabilities: &Capabilities) {
    let modalities = |modalities: &[Modality]| {
        let names: Vec<String> = modalities
            .iter()
            .map(|modality| quoted(modality.name()))
            .collect();
        format!("[{}]", names.join(", "))
    };
    out.push_str("    capabilities:\n");
    let _ = writeln!(out, "      in: {}", modalities(capabilities.input));
    if !capabilities.output.is_empty() {
        let _ = writeln!(out, "      out: {}", modalities(capabilities.output));
    }
    if capabilities.tools {
        out.push_str("      tools: true\n");
    }
    if capabilities.embeddings {
        out.push_str("      embeddings: true\n");
    }
    if let Some(context) = capabilities.context {
        let _ = writeln!(out, "      context: {context}");
    }
}

/// The `metadata` llama-swap hands on whole in `/v1/models`. llama-server
/// normalizes its vectors unless told otherwise, which the inventory refuses.
fn write_vectors(out: &mut String, vectors: &Vectors) {
    let Embedding {
        dimension,
        document,
        query,
    } = &vectors.embedding;
    let _ = writeln!(
        out,
        "    metadata:\n      embedding:\n        dimension: {dimension}\n        normalized: true"
    );
    let _ = writeln!(out, "        document: {}", quoted(document));
    let _ = writeln!(out, "        query: {}", quoted(query));
    if let Some(identity) = &vectors.identity {
        let _ = writeln!(out, "        identity: {}", quoted(identity));
    }
}

/// The `capacity` router, with the one pool the models share: the GPU's
/// memory less the margin.
fn write_routing(out: &mut String, pool: Pool) {
    let (gpu, margin, limit) = (pool.gpu_mib, pool.margin_mib, pool.limit_mib());
    out.push_str("\nrouting:\n  router:\n    use: \"capacity\"\n    settings:\n");
    let _ = writeln!(
        out,
        "      # Models run side by side only when their VRAM budgets fit in {limit} MiB,"
    );
    let _ = writeln!(
        out,
        "      # the GPU's {gpu} usable MiB less the inventory's margin of {margin} MiB."
    );
    out.push_str("      # Evicting a model costs its budget, which loading it again reads back.\n");
    let _ = writeln!(
        out,
        "      capacity:\n        pools:\n          {VRAM_POOL}: {limit}"
    );
}

/// Writes `lines` as YAML comments, each after `indent`.
fn write_comment(out: &mut String, indent: &str, lines: &[&str]) {
    for line in lines {
        let _ = writeln!(out, "{indent}# {line}");
    }
}

/// A YAML double-quoted scalar. The text holds no line separator, and no
/// control character but the line break.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A word as llama-swap's POSIX splitter reads it back: bare when made of
/// characters it treats as plain, single-quoted otherwise. `#` is always
/// quoted, since a line starting with it is dropped as a comment.
fn shell_word(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-${}".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::build::CommitId;
    use crate::domain::inventory::{
        AudiocppFields, Backend, BackendSource, Gateway, InventoryParts, SdOutput,
    };
    use crate::domain::machine::{HostCompiler, Version};
    use crate::domain::timestamp::Timestamp;

    fn native() -> Backend {
        Backend {
            id: "llama-native".into(),
            kind: BackendKind::LlamaServer,
            source: BackendSource::Build("llama.cpp".into()),
        }
    }

    fn cuda13() -> Backend {
        Backend {
            id: "llama-cuda13".into(),
            kind: BackendKind::LlamaServer,
            source: BackendSource::Image(CUDA13.into()),
        }
    }

    const CUDA13: &str = "ghcr.io/ggml-org/llama.cpp:server-cuda13";

    fn model(id: &str) -> Model {
        Model {
            id: id.into(),
            backend: "llama-native".into(),
            repo: None,
            dir: "llm/qwen".into(),
            files: BTreeMap::from([
                ("mmproj".into(), "mmproj-F16.gguf".into()),
                ("model".into(), "Qwen-Q4_K_M.gguf".into()),
            ]),
            flags: Flags::from([
                ("temp".into(), FlagValue::Float(0.7)),
                ("no-mmproj-offload".into(), FlagValue::Bool(false)),
                ("cache-type-k".into(), FlagValue::Text("q8_0".into())),
            ]),
            ctx_size: Some(98304),
            vram_mib: Some(22733),
            ram_mib: None,
            ttl: Some(1800),
            preload: false,
            audiocpp: Default::default(),
            sd: Default::default(),
            concurrency_limit: None,
            embedding: None,
        }
    }

    fn parts() -> InventoryParts {
        InventoryParts {
            models_dir: "/ai/models".into(),
            gateway: Gateway::default(),
            defaults: BTreeMap::from([(
                BackendKind::LlamaServer,
                Flags::from([
                    ("flash-attn".into(), FlagValue::Text("on".into())),
                    ("parallel".into(), FlagValue::Int(1)),
                    ("no-mmproj-offload".into(), FlagValue::Bool(true)),
                    ("temp".into(), FlagValue::Float(0.6)),
                ]),
            )]),
            backends: vec![native()],
            models: vec![model("qwen")],
        }
    }

    fn runtimes() -> BTreeMap<String, Runtime> {
        BTreeMap::from([
            (
                "llama-native".into(),
                native_build("/data/builds/llama.cpp/b11538/llama-server"),
            ),
            ("llama-cuda13".into(), Runtime::Image(CUDA13.into())),
        ])
    }

    /// The runtime of the native build that `binary`'s path names, as
    /// `<builds>/<project>/<build>/<binary>`.
    fn native_build(binary: &str) -> Runtime {
        let build = binary.split('/').rev().nth(1).unwrap();
        Runtime::Native {
            binary: binary.into(),
            build: BuildId::parse(build).unwrap(),
        }
    }

    /// The inventory of [`parts`], its model running in the CUDA 13 image.
    fn in_a_container() -> InventoryParts {
        let mut parts = parts();
        parts.backends.push(cuda13());
        parts.models[0].backend = "llama-cuda13".into();
        parts
    }

    /// The usable memory of the RTX 5090 Laptop GPU: 24463 MiB less 388
    /// reserved by the driver.
    const GPU_MIB: u64 = 24075;

    const NO_IDENTITY: BTreeMap<String, String> = BTreeMap::new();

    /// The inventory of [`parts`], whose defaults are a chat model's, serving
    /// `embed` alone, a model that embeds.
    fn embedding_alone() -> InventoryParts {
        let mut parts = parts();
        parts.models = vec![Model {
            dir: "embedding/embed".into(),
            files: BTreeMap::from([("model".into(), "embed-Q8_0.gguf".into())]),
            flags: Flags::from([("threads".into(), FlagValue::Int(16))]),
            ctx_size: Some(8192),
            vram_mib: None,
            ttl: None,
            embedding: Some(Embedding {
                dimension: 768,
                document: "title: none | text: ".into(),
                query: "task: search result | query: ".into(),
            }),
            ..model("embed")
        }];
        parts
    }

    /// The text of `embed`'s entry in the configuration of `parts`, its
    /// vectors identified by `identity`.
    fn embedding_block(parts: InventoryParts, identity: Option<&str>) -> String {
        let identities = identity
            .map(|identity| ("embed".to_owned(), identity.to_owned()))
            .into_iter()
            .collect();
        let inventory = Inventory::new(parts).unwrap();
        let config = generate(
            &inventory,
            &runtimes(),
            GPU_MIB,
            server_files(),
            &identities,
        )
        .unwrap();
        block(&config.to_yaml(), "embed")
    }

    /// Where the files the servers read go.
    const FILES: &str = "/state/gateway/files";

    fn server_files() -> ServerFiles<'static> {
        ServerFiles {
            dir: Path::new(FILES),
            api_key: Path::new("/state/api-key"),
            guard: Path::new("/bin/ai-ctl"),
        }
    }

    fn generated(parts: InventoryParts) -> Result<GatewayConfig, Vec<ConfigError>> {
        generate(
            &Inventory::new(parts).unwrap(),
            &runtimes(),
            GPU_MIB,
            server_files(),
            &NO_IDENTITY,
        )
        .map_err(|invalid| invalid.0)
    }

    /// The inventory of [`parts`] with one model per `(id, vram_mib)`.
    fn sized(models: &[(&str, u32)]) -> InventoryParts {
        let mut parts = parts();
        parts.models = models
            .iter()
            .map(|&(id, vram_mib)| Model {
                vram_mib: Some(vram_mib),
                ..model(id)
            })
            .collect();
        parts
    }

    /// The lines of `id`'s entry in `yaml`, from its key to its last field.
    fn block(yaml: &str, id: &str) -> String {
        let key = format!("  {}:", quoted(id));
        yaml.lines()
            .skip_while(|line| *line != key)
            .enumerate()
            .take_while(|(n, line)| *n == 0 || line.starts_with("    "))
            .map(|(_, line)| format!("{line}\n"))
            .collect()
    }

    fn lines(entry: &ModelEntry) -> Vec<String> {
        entry
            .cmd
            .lines()
            .iter()
            .map(|line| line.join(" "))
            .collect()
    }

    #[test]
    fn a_llama_server_model_runs_the_build_on_the_assigned_port() {
        let config = generated(parts()).unwrap();
        let entry = &config.models[0];
        assert_eq!(entry.id, "qwen");
        assert_eq!(
            lines(entry),
            [
                "/data/builds/llama.cpp/b11538/llama-server",
                "--host 127.0.0.1",
                "--port ${PORT}",
                "--alias qwen",
                "--metrics",
                "--model /ai/models/llm/qwen/Qwen-Q4_K_M.gguf",
                "--mmproj /ai/models/llm/qwen/mmproj-F16.gguf",
                "--ctx-size 98304",
                "--cache-type-k q8_0",
                "--flash-attn on",
                "--parallel 1",
                "--temp 0.7",
            ]
        );
        assert_eq!(entry.cmd_stop, None);
        assert_eq!(entry.proxy, "http://127.0.0.1:${PORT}");
        assert_eq!(entry.check_endpoint, "/health");
        assert_eq!(entry.ttl, Some(1800));
        assert!(entry.disable_keep_alives);
        assert_eq!(entry.env, ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]);
    }

    #[test]
    fn a_model_that_embeds_runs_on_the_cpu_and_takes_its_whole_window_at_once() {
        let config = generated(embedding_alone()).unwrap();
        assert_eq!(
            lines(&config.models[0]),
            [
                "/data/builds/llama.cpp/b11538/llama-server",
                "--host 127.0.0.1",
                "--port ${PORT}",
                "--alias embed",
                "--metrics",
                "--model /ai/models/embedding/embed/embed-Q8_0.gguf",
                "--ctx-size 8192",
                "--embeddings",
                "--device none",
                "--n-gpu-layers 0",
                "--batch-size 8192",
                "--ubatch-size 8192",
                "--parallel 1",
                "--threads 16",
            ]
        );
    }

    #[test]
    fn a_model_that_embeds_stays_outside_the_pool_and_says_what_its_vectors_are() {
        let mut parts = embedding_alone();
        parts.models[0].concurrency_limit = Some(1);
        let block = embedding_block(parts, Some("llama.cpp v1.2.0"));
        let (_, told) = block.split_once("    capabilities:\n").unwrap();
        assert_eq!(
            told,
            r#"      in: ["text"]
      embeddings: true
      context: 8192
    metadata:
      embedding:
        dimension: 768
        normalized: true
        document: "title: none | text: "
        query: "task: search result | query: "
        identity: "llama.cpp v1.2.0"
    concurrencyLimit: 1
"#
        );
    }

    #[test]
    fn a_model_whose_files_were_not_read_gives_its_vectors_no_identity() {
        let block = embedding_block(embedding_alone(), None);
        assert!(
            block.contains("      embedding:\n        dimension: 768\n"),
            "{block}"
        );
        assert!(!block.contains("identity"), "{block}");
    }

    #[test]
    fn vectors_are_identified_by_their_build_their_device_and_their_files() {
        let build = Build {
            project: "llama.cpp".into(),
            id: BuildId::parse("v1.2.0").unwrap(),
            commit: CommitId::parse(&"7b923e60af".repeat(4)).unwrap(),
            toolkit: Version::new(13, 5, 79),
            host_compiler: HostCompiler {
                command: "g++".into(),
                path: "/usr/bin/g++".into(),
                version: Version::new(16, 2, 1),
            },
            cmake_flags: BTreeMap::new(),
            patches: Vec::new(),
            python: None,
            built_at: Timestamp::parse("2026-12-19T16:45:49Z").unwrap(),
        };
        let [weights, projector] = ["ab", "cd"].map(|byte| byte.repeat(32));
        assert_eq!(
            vectors_identity(
                &build,
                &[&weights, &projector].map(|digest| Sha256::parse(digest).unwrap())
            ),
            format!(
                "llama.cpp v1.2.0 2026-12-19T16:45:49Z cpu sha256:{weights} sha256:{projector}"
            )
        );
    }

    #[test]
    fn a_line_break_in_the_text_before_a_search_reaches_the_client() {
        let mut parts = embedding_alone();
        let embedding = parts.models[0].embedding.as_mut().unwrap();
        embedding.document = String::new();
        embedding.query = "Instruct: find the passage\nQuery:".into();
        let block = embedding_block(parts, None);
        assert!(
            block.contains(
                "        document: \"\"\n        query: \"Instruct: find the passage\\nQuery:\"\n"
            ),
            "{block}"
        );
    }

    #[test]
    fn the_text_before_a_document_or_a_search_is_checked_as_any_text() {
        let refused = |document: &str, query: &str| {
            let mut parts = embedding_alone();
            let embedding = parts.models[0].embedding.as_mut().unwrap();
            embedding.document = document.into();
            embedding.query = query.into();
            generated(parts).unwrap_err()
        };
        assert_eq!(
            refused("${PORT}", "a\n\u{1b}[2K"),
            [
                ConfigError::Macro {
                    model: "embed".into(),
                    text: "${PORT}".into()
                },
                ConfigError::ControlCharacter {
                    model: "embed".into(),
                    text: "\u{1b}[2K".into()
                },
            ]
        );
    }

    #[test]
    fn a_chat_model_takes_a_concurrency_limit_too() {
        let mut parts = parts();
        parts.models[0].concurrency_limit = Some(3);
        let block = block(&generated(parts).unwrap().to_yaml(), "qwen");
        assert!(block.contains("    concurrencyLimit: 3\n"), "{block}");
    }

    #[test]
    fn llama_server_keeps_the_connections_it_advertises_from_llama_cpp_v1_1_0() {
        let opens_one_per_request = |runtime: Runtime| {
            let mut runtimes = runtimes();
            runtimes.insert("llama-native".into(), runtime);
            let inventory = Inventory::new(parts()).unwrap();
            let config =
                generate(&inventory, &runtimes, GPU_MIB, server_files(), &NO_IDENTITY).unwrap();
            config.models[0].disable_keep_alives
        };
        let build = |id: &str| native_build(&format!("/data/builds/llama.cpp/{id}/llama-server"));
        for release in ["v1.1.0", "v1.2.0", "v2.0.0"] {
            assert!(!opens_one_per_request(build(release)), "{release}");
        }
        // An earlier release, a nightly tag, a candidate and a commit: none
        // is known to hold the fix.
        for other in ["v1.0.0", "b12404", "v1.1.0-rc1", "d628a98f09"] {
            assert!(opens_one_per_request(build(other)), "{other}");
        }
        assert!(opens_one_per_request(Runtime::Image(CUDA13.into())));
    }

    #[test]
    fn an_image_model_runs_the_same_server_in_a_named_container() {
        let config = generated(in_a_container()).unwrap();
        let entry = &config.models[0];
        assert_eq!(
            lines(entry),
            [
                "podman run",
                "--rm",
                "--replace",
                "--name ai-ctl-qwen",
                "--pull=never",
                "--no-healthcheck",
                "--network host",
                "--security-opt label=disable",
                "--device nvidia.com/gpu=all",
                "--oom-score-adj 1000",
                "--env LLAMA_API_KEY",
                "--volume /ai/models:/ai/models:ro",
                "ghcr.io/ggml-org/llama.cpp:server-cuda13",
                "--host 127.0.0.1",
                "--port ${PORT}",
                "--alias qwen",
                "--metrics",
                "--model /ai/models/llm/qwen/Qwen-Q4_K_M.gguf",
                "--mmproj /ai/models/llm/qwen/mmproj-F16.gguf",
                "--ctx-size 98304",
                "--cache-type-k q8_0",
                "--flash-attn on",
                "--parallel 1",
                "--temp 0.7",
            ]
        );
        assert_eq!(
            entry.cmd_stop.as_deref(),
            Some(
                ["podman", "stop", "ai-ctl-qwen"]
                    .map(String::from)
                    .as_slice()
            )
        );
        assert_eq!(entry.proxy, "http://127.0.0.1:${PORT}");
        assert_eq!(entry.check_endpoint, "/health");
        assert!(entry.disable_keep_alives);
        assert_eq!(entry.env, ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]);
    }

    #[test]
    fn a_pinned_image_is_written_as_it_is() {
        let pinned = "ghcr.io/ggml-org/llama.cpp:server-cuda13-b11541@sha256:42e80867b03cc22e8cf744c07e0b3194f078838ab6c476095ecdc1621271ec95";
        let mut parts = in_a_container();
        parts.backends[1].source = BackendSource::Image(pinned.into());
        let mut runtimes = runtimes();
        runtimes.insert("llama-cuda13".into(), Runtime::Image(pinned.into()));
        let config = generate(
            &Inventory::new(parts).unwrap(),
            &runtimes,
            GPU_MIB,
            server_files(),
            &NO_IDENTITY,
        )
        .unwrap();
        assert!(lines(&config.models[0]).contains(&pinned.to_owned()));
        assert!(config.to_yaml().contains(&format!("\n      {pinned}\n")));
    }

    #[test]
    fn a_container_needs_a_directory_a_volume_can_mount() {
        let mut colon = in_a_container();
        colon.models_dir = "/ai/a:b".into();
        let message = InvalidConfig(generated(colon).unwrap_err()).to_string();
        assert_eq!(
            message,
            "model `qwen` runs in a container, which cannot mount \"/ai/a:b\": a volume path cannot contain `:`"
        );

        let mut native = parts();
        native.models_dir = "/ai/a:b".into();
        assert!(generated(native).is_ok());
    }

    #[test]
    fn a_model_flag_overrides_the_default_and_false_leaves_it_out() {
        let config = generated(parts()).unwrap();
        let words: Vec<&str> = config.models[0]
            .cmd
            .lines()
            .iter()
            .flatten()
            .map(String::as_str)
            .collect();
        assert!(!words.contains(&"--no-mmproj-offload"));
        assert!(!words.contains(&"0.6"));

        let mut parts = parts();
        parts.models[0].flags.clear();
        let config = generated(parts).unwrap();
        let lines = lines(&config.models[0]);
        assert!(
            lines.contains(&"--no-mmproj-offload".to_owned()),
            "{lines:?}"
        );
        assert!(lines.contains(&"--temp 0.6".to_owned()), "{lines:?}");
    }

    #[test]
    fn models_keep_their_order_and_preloaded_ones_are_listed() {
        let mut parts = parts();
        parts.models[0].preload = true;
        let mut second = model("fast");
        second.ttl = None;
        parts.models.push(second);
        let config = generated(parts).unwrap();
        let ids: Vec<&str> = config.models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["qwen", "fast"]);
        assert_eq!(config.preload, ["qwen"]);
        assert_eq!(config.models[1].ttl, None);
    }

    #[test]
    fn a_value_llama_swap_would_read_as_a_macro_is_refused() {
        let mut in_a_flag = parts();
        in_a_flag.models[0].flags.insert(
            "chat-template-file".into(),
            FlagValue::Text("${HOME}/t.jinja".into()),
        );
        assert_eq!(
            generated(in_a_flag),
            Err(vec![ConfigError::Macro {
                model: "qwen".into(),
                text: "${HOME}/t.jinja".into()
            }])
        );

        let mut in_a_path = parts();
        in_a_path.models_dir = "/ai/${env.USER}".into();
        let message = InvalidConfig(generated(in_a_path).unwrap_err()).to_string();
        assert!(message.contains("/ai/${env.USER}/llm/qwen"), "{message}");
        assert!(message.contains("cannot escape"), "{message}");
    }

    #[test]
    fn a_control_character_is_refused() {
        let mut parts = parts();
        parts.models[0]
            .flags
            .insert("system-prompt".into(), FlagValue::Text("one\ntwo".into()));
        assert!(matches!(
            generated(parts).unwrap_err()[..],
            [ConfigError::ControlCharacter { .. }]
        ));
    }

    #[test]
    fn a_unicode_line_separator_is_refused() {
        // Finding 3's flag: llama-swap's YAML parser ends the `cmd` block at
        // U+2028, and reads what follows as a model of its own.
        let injected = "x\u{2028}  evil:\u{2028}    cmd: \"/usr/bin/touch MARKER \\x24{PORT}\" #";
        for separator in ["\u{2028}", "\u{2029}"] {
            let mut parts = parts();
            let value = injected.replace('\u{2028}', separator);
            parts.models[0]
                .flags
                .insert("zzz".into(), FlagValue::Text(value.clone()));
            assert_eq!(
                generated(parts),
                Err(vec![ConfigError::ControlCharacter {
                    model: "qwen".into(),
                    text: value
                }])
            );
        }
        let mut in_a_path = parts();
        in_a_path.models[0]
            .files
            .insert("model".into(), "a\u{2028}b.gguf".into());
        assert!(matches!(
            generated(in_a_path).unwrap_err()[..],
            [ConfigError::ControlCharacter { .. }]
        ));
    }

    #[test]
    fn the_refusal_of_a_character_the_yaml_parser_refuses_names_it() {
        for (character, name) in [("\u{fffe}", "U+FFFE"), ("\u{ffff}", "U+FFFF")] {
            let mut parts = parts();
            parts.models[0]
                .flags
                .insert("zzz".into(), FlagValue::Text(character.into()));
            let in_a_flag = InvalidConfig(generated(parts).unwrap_err()).to_string();
            assert!(in_a_flag.contains(name), "{in_a_flag}");
        }
    }

    /// A model of `backend` in `dir`, with `files` and `flags` and no other
    /// field set.
    fn served(id: &str, backend: &str, dir: &str, files: &[(&str, &str)], flags: Flags) -> Model {
        Model {
            id: id.into(),
            backend: backend.into(),
            repo: None,
            dir: dir.into(),
            files: files
                .iter()
                .map(|&(flag, file)| (flag.into(), file.into()))
                .collect(),
            flags,
            ctx_size: None,
            vram_mib: Some(2213),
            ram_mib: None,
            ttl: Some(600),
            preload: false,
            audiocpp: Default::default(),
            sd: Default::default(),
            concurrency_limit: None,
            embedding: None,
        }
    }

    /// The inventory of [`parts`] with a whisper-server and a sd-server
    /// model, and the runtimes of their builds.
    fn audio_and_image() -> (InventoryParts, BTreeMap<String, Runtime>) {
        let mut parts = parts();
        for (id, kind) in [
            ("whisper-native", BackendKind::WhisperServer),
            ("sd-native", BackendKind::SdServer),
            ("audio-native", BackendKind::AudiocppServer),
        ] {
            parts.backends.push(Backend {
                id: id.into(),
                kind,
                source: BackendSource::Build(kind.project().into()),
            });
        }
        parts.models = vec![
            served(
                "whisper-large-v3-turbo",
                "whisper-native",
                "stt/whisper-large-v3-turbo",
                &[("model", "ggml-large-v3-turbo.bin")],
                Flags::new(),
            ),
            served(
                "flux-3-image-klein",
                "sd-native",
                "image/flux-3-image-klein",
                &[
                    ("vae", "ae.safetensors"),
                    ("llm", "Qwen3VL-4B-Instruct-Q8_0.gguf"),
                    ("diffusion-model", "model.safetensors"),
                ],
                Flags::from([
                    ("cfg-scale".into(), FlagValue::Float(1.0)),
                    ("sampling-method".into(), FlagValue::Text("euler".into())),
                    ("steps".into(), FlagValue::Int(16)),
                ]),
            ),
            // A directory of safetensors, quantized at load, with voices.
            Model {
                audiocpp: AudiocppFields {
                    family: Some("qwen3_tts".into()),
                    task: Some("tts".into()),
                    mode: Some("offline".into()),
                    session_options: Flags::from([(
                        "qwen3_tts.weight_type".into(),
                        FlagValue::Text("q8_0".into()),
                    )]),
                    voices: Some("voices".into()),
                },
                ..served(
                    "qwen3-tts-q8",
                    "audio-native",
                    "tts/qwen3-tts-1.7b-base",
                    &[],
                    Flags::new(),
                )
            },
            // One GGUF of a directory, with typed options and no voices.
            Model {
                audiocpp: AudiocppFields {
                    family: Some("fish_audio".into()),
                    session_options: Flags::from([
                        ("fish_audio.seed".into(), FlagValue::Int(7)),
                        ("fish_audio.stream".into(), FlagValue::Bool(true)),
                        ("fish_audio.temperature".into(), FlagValue::Float(0.7)),
                    ]),
                    ..AudiocppFields::default()
                },
                ..served(
                    "fish-s2-pro-q8",
                    "audio-native",
                    "tts/fish-audio-s2-pro",
                    &[("model", "GGUF/fish-audio-s2-pro-q8_0.gguf")],
                    Flags::new(),
                )
            },
        ];
        parts.defaults.insert(
            BackendKind::WhisperServer,
            Flags::from([("threads".into(), FlagValue::Int(8))]),
        );
        parts.defaults.insert(
            BackendKind::AudiocppServer,
            Flags::from([("threads".into(), FlagValue::Int(4))]),
        );
        let mut runtimes = runtimes();
        runtimes.extend([
            (
                "whisper-native".into(),
                native_build("/data/builds/whisper.cpp/v1.9.5/whisper-server"),
            ),
            (
                "sd-native".into(),
                native_build("/data/builds/stable-diffusion.cpp/master-1024-77b72a2/sd-server"),
            ),
            (
                "audio-native".into(),
                native_build("/data/builds/audio.cpp/v0.9.3/audiocpp_server"),
            ),
        ]);
        (parts, runtimes)
    }

    fn generated_with(
        inventory: (InventoryParts, BTreeMap<String, Runtime>),
    ) -> Result<GatewayConfig, Vec<ConfigError>> {
        generated_in(inventory, server_files())
    }

    fn generated_in(
        (parts, runtimes): (InventoryParts, BTreeMap<String, Runtime>),
        files: ServerFiles,
    ) -> Result<GatewayConfig, Vec<ConfigError>> {
        generate(
            &Inventory::new(parts).unwrap(),
            &runtimes,
            GPU_MIB,
            files,
            &NO_IDENTITY,
        )
        .map_err(|invalid| invalid.0)
    }

    #[test]
    fn a_whisper_server_model_transcribes_on_the_assigned_port() {
        let config = generated_with(audio_and_image()).unwrap();
        let entry = &config.models[0];
        assert_eq!(entry.id, "whisper-large-v3-turbo");
        assert_eq!(
            lines(entry),
            [
                "/data/builds/whisper.cpp/v1.9.5/whisper-server",
                "--host 127.0.0.1",
                "--port ${PORT}",
                "--inference-path /v1/audio/transcriptions",
                "--model /ai/models/stt/whisper-large-v3-turbo/ggml-large-v3-turbo.bin",
                "--language auto",
                "--threads 8",
            ]
        );
        assert_eq!(entry.cmd_stop, None);
        assert_eq!(entry.proxy, "http://127.0.0.1:${PORT}");
        assert_eq!(entry.check_endpoint, "/health");
        assert_eq!(entry.ttl, Some(600));
        assert!(!entry.disable_keep_alives);
        assert_eq!(entry.env, ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]);
        assert!(!config.to_yaml().contains("disableKeepAlives"));
    }

    #[test]
    fn a_whisper_model_or_its_defaults_set_its_language() {
        let language = |config: &GatewayConfig| -> Vec<String> {
            lines(&config.models[0])
                .into_iter()
                .filter(|line| line.starts_with("--language"))
                .collect()
        };
        let (mut parts, runtimes) = audio_and_image();
        parts
            .defaults
            .get_mut(&BackendKind::WhisperServer)
            .unwrap()
            .insert("language".into(), FlagValue::Text("en".into()));
        let config = generated_with((parts.clone(), runtimes.clone())).unwrap();
        assert_eq!(language(&config), ["--language en"]);

        parts.models[0]
            .flags
            .insert("language".into(), FlagValue::Text("fr".into()));
        let config = generated_with((parts, runtimes)).unwrap();
        assert_eq!(language(&config), ["--language fr"]);
    }

    #[test]
    fn an_sd_server_model_takes_the_key_from_its_file() {
        let config = generated_with(audio_and_image()).unwrap();
        let entry = &config.models[1];
        assert_eq!(entry.id, "flux-3-image-klein");
        assert_eq!(
            lines(entry),
            [
                "/data/builds/stable-diffusion.cpp/master-1024-77b72a2/sd-server",
                "--listen-ip 127.0.0.1",
                "--listen-port ${PORT}",
                "--eager-load",
                "--api-key-file /state/api-key",
                "--diffusion-model /ai/models/image/flux-3-image-klein/model.safetensors",
                "--llm /ai/models/image/flux-3-image-klein/Qwen3VL-4B-Instruct-Q8_0.gguf",
                "--vae /ai/models/image/flux-3-image-klein/ae.safetensors",
                "--cfg-scale 1",
                "--sampling-method euler",
                "--steps 16",
            ]
        );
        // The one route it answers without the key; it has no `/health`.
        assert_eq!(entry.check_endpoint, "/");
        assert!(!entry.disable_keep_alives);
        assert!(entry.env.is_empty());
        // A whole checkpoint comes first too, and the defaults of llama-server
        // reach no other kind.
        let (mut parts, runtimes) = audio_and_image();
        parts.models[1].files.remove("diffusion-model");
        parts.models[1]
            .files
            .insert("model".into(), "sd.safetensors".into());
        let config = generated_with((parts, runtimes)).unwrap();
        let lines = lines(&config.models[1]);
        assert_eq!(
            lines[5],
            "--model /ai/models/image/flux-3-image-klein/sd.safetensors"
        );
        assert!(!lines.iter().any(|line| line.starts_with("--flash-attn")));
    }

    /// The inventory of [`parts`] with Qwen4-35B-A3B on Basalt, and the
    /// runtimes of its builds.
    fn on_basalt() -> (InventoryParts, BTreeMap<String, Runtime>) {
        let mut parts = parts();
        parts.backends.push(Backend {
            id: "basalt-native".into(),
            kind: BackendKind::Basalt,
            source: BackendSource::Build("basalt".into()),
        });
        let mut qwen4 = served(
            "qwen4-35b-a3b-basalt",
            "basalt-native",
            "llm/qwen4-35b-a3b",
            &[("model", "Qwen4-35B-A3B-NVFP4.basalt")],
            Flags::from([("mmap-experts".into(), FlagValue::Bool(true))]),
        );
        qwen4.ctx_size = Some(524288);
        parts.models.push(qwen4);
        parts.defaults.insert(
            BackendKind::Basalt,
            Flags::from([
                ("fit-max-tokens".into(), FlagValue::Bool(true)),
                ("kv".into(), FlagValue::Text("nvfp4".into())),
                ("max-running".into(), FlagValue::Int(1)),
                ("vision".into(), FlagValue::Text("dynamic".into())),
            ]),
        );
        let mut runtimes = runtimes();
        runtimes.insert(
            "basalt-native".into(),
            Runtime::Native {
                binary: "/data/builds/basalt/v0.8.0/bin/basalt".into(),
                build: BuildId::parse("v0.8.0").unwrap(),
            },
        );
        (parts, runtimes)
    }

    #[test]
    fn a_basalt_model_runs_its_build_with_the_key_by_file_and_local_files_closed() {
        let config = generated_with(on_basalt()).unwrap();
        let entry = &config.models[1];
        assert_eq!(entry.id, "qwen4-35b-a3b-basalt");
        assert_eq!(
            lines(entry),
            [
                "/data/builds/basalt/v0.8.0/bin/basalt",
                "serve",
                // Read from the build's directory, which `basalt serve` enters
                // before it starts the server, as the build's smoke test.
                "--python python/bin/python3",
                "--host 127.0.0.1",
                "--port ${PORT}",
                "--alias qwen4-35b-a3b-basalt",
                "--api-key-file /state/api-key",
                "--model /ai/models/llm/qwen4-35b-a3b/Qwen4-35B-A3B-NVFP4.basalt",
                "--max-context 524288",
                "--health-loading 503",
                "--image-remote-only",
                "--fit-max-tokens",
                "--kv nvfp4",
                "--max-running 1",
                "--mmap-experts",
                "--vision dynamic",
            ]
        );
        // 503 until the model is loaded.
        assert_eq!(entry.check_endpoint, "/health");
        // Each answer of its HTTP/1.0 server closes the connection.
        assert!(!entry.disable_keep_alives);
        // The key comes from its file alone, and the build's Python imports
        // none of the packages the user installed for another.
        assert_eq!(
            entry.env,
            ["PYTHONNOUSERSITE=1", "PYTHONPATH=", "PYTHONHOME="]
        );
    }

    #[test]
    fn a_video_model_is_declared_as_one() {
        let (mut parts, runtimes) = audio_and_image();
        parts.models[1].sd.output = Some(SdOutput::Video);
        let yaml = generated_with((parts, runtimes)).unwrap().to_yaml();
        assert!(
            yaml.contains("      in: [\"text\", \"image\"]\n      out: [\"video\"]\n"),
            "{yaml}"
        );
    }

    #[test]
    fn a_poll_of_a_lost_job_starts_no_model() {
        let yaml = generated_with(audio_and_image()).unwrap().to_yaml();
        // llama-swap's own pattern stays: the list replaces its default.
        assert!(
            yaml.contains(
                "\nupstream:\n  ignorePaths:\n    - \"^/sdcpp/v1/jobs/\"\n    \
                 - \".*\\\\.(js|json|css|png|gif|jpg|jpeg|ico|txt)$\"\n"
            ),
            "{yaml}"
        );
        // None of these paths is another server's.
        let chat = generated(parts()).unwrap().to_yaml();
        assert!(!chat.contains("ignorePaths"), "{chat}");
    }

    #[test]
    fn a_control_character_is_refused_for_every_server() {
        let (mut parts, runtimes) = audio_and_image();
        parts.models[0]
            .flags
            .insert("prompt".into(), FlagValue::Text("one\ntwo".into()));
        assert!(matches!(
            &generated_with((parts, runtimes)).unwrap_err()[..],
            [ConfigError::ControlCharacter { model, .. }] if model == "whisper-large-v3-turbo"
        ));
        let (mut parts, runtimes) = audio_and_image();
        parts.models[1]
            .files
            .insert("vae".into(), "ae\u{2028}.safetensors".into());
        assert!(matches!(
            &generated_with((parts, runtimes)).unwrap_err()[..],
            [ConfigError::ControlCharacter { model, .. }] if model == "flux-3-image-klein"
        ));
    }

    /// The configuration file of an entry, read as JSON.
    fn json(entry: &ModelEntry) -> serde_json::Value {
        let file = entry.file.as_ref().expect("the entry has a file");
        serde_json::from_str(&file.content).unwrap()
    }

    #[test]
    fn an_audiocpp_server_model_reads_the_configuration_ai_ctl_writes() {
        let config = generated_with(audio_and_image()).unwrap();
        let entry = &config.models[2];
        let path = "/state/gateway/files/audiocpp/qwen3-tts-q8.json";
        assert_eq!(
            lines(entry),
            [
                "/data/builds/audio.cpp/v0.9.3/audiocpp_server".to_owned(),
                format!("--config {path}"),
                "--no-ui".to_owned(),
                "--host 127.0.0.1".to_owned(),
                "--port ${PORT}".to_owned(),
                "--threads 4".to_owned(),
            ]
        );
        assert_eq!(entry.check_endpoint, "/health");
        assert!(!entry.disable_keep_alives);
        assert_eq!(entry.env, ["LLAMA_API_KEY=${env.AI_CTL_API_KEY}"]);
        assert_eq!(
            entry.file.as_ref().map(|file| file.path.clone()),
            Some(PathBuf::from(path))
        );
        assert_eq!(
            json(entry),
            serde_json::json!({
                "lazy_load": false,
                "ui": false,
                "voice_dir": "/ai/models/voices",
                "models": [{
                    "id": "qwen3-tts-q8",
                    "family": "qwen3_tts",
                    "path": "/ai/models/tts/qwen3-tts-1.7b-base",
                    "task": "tts",
                    "mode": "offline",
                    "session_options": {"qwen3_tts.weight_type": "q8_0"},
                }],
            })
        );
        // The other kinds read no file.
        let files: Vec<PathBuf> = config.files().into_iter().map(|file| file.path).collect();
        assert_eq!(
            files,
            [
                PathBuf::from(path),
                PathBuf::from("/state/gateway/files/audiocpp/fish-s2-pro-q8.json")
            ]
        );
    }

    #[test]
    fn each_model_declares_what_the_inventory_tells_it_can_do() {
        let yaml = generated_with(audio_and_image()).unwrap().to_yaml();
        let speech = block(&yaml, "qwen3-tts-q8");
        let declared =
            "    capabilities:\n      in: [\"text\"]\n      out: [\"audio\"]\n    capacities:";
        assert!(speech.contains(declared), "{speech}");
        // An audiocpp_server model that names no task declares nothing.
        let untold = block(&yaml, "fish-s2-pro-q8");
        assert!(!untold.contains("capabilities"), "{untold}");
    }

    #[test]
    fn an_audiocpp_server_model_is_its_file_and_its_options_keep_their_type() {
        let config = generated_with(audio_and_image()).unwrap();
        assert_eq!(
            json(&config.models[3]),
            serde_json::json!({
                "lazy_load": false,
                "ui": false,
                "models": [{
                    "id": "fish-s2-pro-q8",
                    "family": "fish_audio",
                    "path": "/ai/models/tts/fish-audio-s2-pro/GGUF/fish-audio-s2-pro-q8_0.gguf",
                    "session_options": {
                        "fish_audio.seed": 7,
                        "fish_audio.stream": true,
                        "fish_audio.temperature": 0.7,
                    },
                }],
            })
        );
    }

    #[test]
    fn the_yaml_carries_each_configuration_file_above_its_model() {
        let config = generated_with(audio_and_image()).unwrap();
        let file = config.models[2].file.clone().unwrap();
        let comment: String = file
            .content
            .lines()
            .map(|line| format!("    #   {line}\n"))
            .collect();
        let expected = format!(
            "  \"qwen3-tts-q8\":\n    # The server reads {}, which `ai-ctl up` writes:\n{comment}    cmd: |\n",
            file.path.display()
        );
        let yaml = config.to_yaml();
        assert!(yaml.contains(&expected), "{yaml}");
        assert!(file.content.ends_with("}\n"), "{}", file.content);
    }

    #[test]
    fn an_audiocpp_value_the_yaml_cannot_hold_is_refused() {
        let refused = |change: fn(&mut Model)| {
            let (mut parts, runtimes) = audio_and_image();
            change(&mut parts.models[2]);
            generated_with((parts, runtimes)).unwrap_err()
        };
        // Each change breaks one rule, which is the only one listed.
        assert!(matches!(
            refused(|model| model.audiocpp.family = Some("qwen3_tts${x}".into()))[..],
            [ConfigError::Macro { .. }]
        ));
        assert!(matches!(
            refused(|model| model.audiocpp.mode = Some("off\nline".into()))[..],
            [ConfigError::ControlCharacter { .. }]
        ));
        assert!(matches!(
            refused(|model| {
                model.audiocpp.session_options.insert(
                    "qwen3_tts.style".into(),
                    FlagValue::Text("a\u{2028}b".into()),
                );
            })[..],
            [ConfigError::ControlCharacter { .. }]
        ));
        assert!(matches!(
            refused(|model| model.audiocpp.task = Some("t\u{7}".into()))[..],
            [ConfigError::ControlCharacter { .. }]
        ));
        assert!(matches!(
            refused(|model| model.audiocpp.voices = Some("voices${y}".into()))[..],
            [ConfigError::Macro { .. }]
        ));
        assert!(matches!(
            refused(|model| {
                model
                    .audiocpp
                    .session_options
                    .insert("qwen3_tts.${z}".into(), FlagValue::Bool(true));
            })[..],
            [ConfigError::Macro { .. }]
        ));
    }

    #[test]
    fn an_audiocpp_path_the_yaml_cannot_hold_is_refused() {
        // Its directory reaches the configuration through its `path` alone.
        let (mut parts, runtimes) = audio_and_image();
        parts.models[2].dir = "tts/a\u{2028}  evil:".into();
        assert!(matches!(
            &generated_with((parts, runtimes)).unwrap_err()[..],
            [ConfigError::ControlCharacter { model, .. }] if model == "qwen3-tts-q8"
        ));
        // And the gateway's directory through `--config`, refused once for
        // the models and the activity store.
        let refused = generated_in(
            audio_and_image(),
            ServerFiles {
                dir: Path::new("/state/${x}"),
                ..server_files()
            },
        )
        .unwrap_err();
        assert!(
            matches!(
                &refused[..],
                [ConfigError::OwnPath {
                    variable: "XDG_STATE_HOME",
                    ..
                }]
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn a_gateway_directory_the_yaml_cannot_hold_is_refused_for_the_activity_store() {
        use std::os::unix::ffi::OsStrExt;
        let refusals = |dir: &Path| -> Vec<String> {
            generated_in(
                (parts(), runtimes()),
                ServerFiles {
                    dir,
                    ..server_files()
                },
            )
            .map_or_else(
                |errors| errors.iter().map(ToString::to_string).collect(),
                |_| Vec::new(),
            )
        };
        for (dir, shown) in [
            ("/state/${x}".as_ref(), "\"/state/${x}/activity.sqlite\""),
            ("/state/a?b".as_ref(), "\"/state/a?b/activity.sqlite\""),
            ("/state/a\nb".as_ref(), "\"/state/a\\nb/activity.sqlite\""),
            (
                "/state/a\u{2028}  evil:".as_ref(),
                "\"/state/a\\u{2028}  evil:/activity.sqlite\"",
            ),
            (
                "/state/a\u{fffe}b".as_ref(),
                "\"/state/a\\u{fffe}b/activity.sqlite\"",
            ),
            (
                "/state/a\u{ffff}b".as_ref(),
                "\"/state/a\\u{ffff}b/activity.sqlite\"",
            ),
            (
                Path::new(std::ffi::OsStr::from_bytes(b"/home/s\xe9b")),
                "\"/home/s\\xE9b/activity.sqlite\"",
            ),
        ] {
            assert_eq!(
                refusals(dir),
                [format!(
                    "llama-swap's configuration cannot hold {shown}: move the `ai-ctl` directory \
                     under XDG_STATE_HOME, or under its default in the home directory when it is \
                     unset, into a directory whose absolute path is UTF-8, with no `${{`, `?`, \
                     control character, line separator, U+FFFE or U+FFFF, and set XDG_STATE_HOME \
                     to that directory"
                )]
            );
        }
        assert_eq!(refusals(Path::new("/home/me/AI \"state\"")), [""; 0]);
    }

    #[test]
    fn a_gateway_directory_holding_a_dollar_braces_a_hash_or_a_percent_is_kept_for_the_activity_store()
     {
        let yaml = generated_in(
            (parts(), runtimes()),
            ServerFiles {
                dir: Path::new("/home/a$b{c}#d%3F"),
                ..server_files()
            },
        )
        .unwrap()
        .to_yaml();
        assert!(
            yaml.contains("store:\n  path: \"/home/a$b{c}#d%3F/activity.sqlite\"\n"),
            "{yaml}"
        );
    }

    #[test]
    fn the_activity_store_of_a_gateway_directory_holding_quotes_is_escaped() {
        let yaml = generated_in(
            (parts(), runtimes()),
            ServerFiles {
                dir: Path::new(r#"/home/me/AI "state" \x"#),
                ..server_files()
            },
        )
        .unwrap()
        .to_yaml();
        assert!(
            yaml.contains("store:\n  path: \"/home/me/AI \\\"state\\\" \\\\x/activity.sqlite\"\n"),
            "{yaml}"
        );
    }

    #[test]
    fn a_key_file_path_the_yaml_cannot_hold_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        // The key file reaches the configuration through `--api-key-file`.
        let generated = |api_key: &Path| {
            generated_in(
                audio_and_image(),
                ServerFiles {
                    api_key,
                    ..server_files()
                },
            )
        };
        let refused = |path: &Path| {
            Err(vec![ConfigError::OwnPath {
                variable: "XDG_STATE_HOME",
                path: path.to_owned(),
            }])
        };
        assert_eq!(
            generated(Path::new("/state/${x}/api-key")),
            refused("/state/${x}/api-key".as_ref())
        );
        assert_eq!(
            generated(Path::new("/state/a\u{2028}  evil:/api-key")),
            refused("/state/a\u{2028}  evil:/api-key".as_ref())
        );
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/home/s\xe9b/state/api-key"));
        assert_eq!(generated(&odd), refused(&odd));
        // A space is quoted for llama-swap's splitter, as a model's file is.
        let yaml = generated(Path::new("/home/me/AI state/api-key"))
            .unwrap()
            .to_yaml();
        assert!(
            yaml.contains("\n      --api-key-file '/home/me/AI state/api-key'\n"),
            "{yaml}"
        );
    }

    #[test]
    fn a_program_path_the_yaml_cannot_hold_is_refused_once_as_ai_ctls() {
        use std::os::unix::ffi::OsStrExt;
        // ai-ctl's program heads every model's command, through its guard.
        let generated = |guard: &Path| {
            generated_in(
                audio_and_image(),
                ServerFiles {
                    guard,
                    ..server_files()
                },
            )
        };
        let refused = |path: &Path| Err(vec![ConfigError::Program(path.to_owned())]);
        for path in ["/opt/${x}/ai-ctl", "/opt/a\u{2028}  evil:/ai-ctl"] {
            assert_eq!(generated(Path::new(path)), refused(Path::new(path)));
        }
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(b"/home/s\xe9b/bin/ai-ctl"));
        assert_eq!(generated(&odd), refused(&odd));
    }

    #[test]
    fn the_message_of_several_errors_sets_them_apart() {
        let error = |text: &str| ConfigError::Macro {
            model: "m".into(),
            text: text.into(),
        };
        assert_eq!(
            InvalidConfig(vec![error("a"), error("b")]).to_string(),
            format!("{}; {}", error("a"), error("b"))
        );
    }

    #[test]
    fn every_value_the_configuration_cannot_hold_is_listed() {
        let (mut parts, runtimes) = audio_and_image();
        let flags = &mut parts.models[0].flags;
        flags.insert("prompt".into(), FlagValue::Text("${HOME}".into()));
        flags.insert("suppress-regex".into(), FlagValue::Text("${a}\nb".into()));
        parts.models[1]
            .files
            .insert("vae".into(), "ae\u{2028}.safetensors".into());
        parts.models[2].audiocpp.family = Some("qwen3_tts${x}".into());
        let macro_in = |model: &str, text: &str| ConfigError::Macro {
            model: model.into(),
            text: text.into(),
        };
        let control_in = |model: &str, text: &str| ConfigError::ControlCharacter {
            model: model.into(),
            text: text.into(),
        };
        assert_eq!(
            generated_with((parts, runtimes)),
            Err(vec![
                macro_in("whisper-large-v3-turbo", "${HOME}"),
                macro_in("whisper-large-v3-turbo", "${a}\nb"),
                control_in("whisper-large-v3-turbo", "${a}\nb"),
                control_in(
                    "flux-3-image-klein",
                    "/ai/models/image/flux-3-image-klein/ae\u{2028}.safetensors"
                ),
                macro_in("qwen3-tts-q8", "qwen3_tts${x}"),
            ])
        );
    }

    #[test]
    fn a_backend_without_a_runtime_is_an_error() {
        let inventory = Inventory::new(parts()).unwrap();
        assert_eq!(
            generate(
                &inventory,
                &BTreeMap::new(),
                GPU_MIB,
                server_files(),
                &NO_IDENTITY
            ),
            Err(InvalidConfig(vec![ConfigError::Unresolved(
                "llama-native".into()
            )]))
        );
    }

    #[test]
    fn the_yaml_writes_each_option_on_its_own_line() {
        let mut parts = parts();
        parts.models[0].preload = true;
        parts.defaults.clear();
        parts.models[0].flags = Flags::from([
            (
                "chat-template-kwargs".into(),
                FlagValue::Text(r#"{"a":"b c"}"#.into()),
            ),
            ("jinja".into(), FlagValue::Bool(true)),
        ]);
        let mut second = model("fast-1.0");
        second.vram_mib = Some(21094);
        second.ttl = None;
        second.flags.clear();
        second.files = BTreeMap::from([("model".into(), "My Model #1.gguf".into())]);
        second.ctx_size = Some(4096);
        parts.models.push(second);
        let yaml = generated(parts).unwrap().to_yaml();
        assert_eq!(
            yaml,
            r#"# llama-swap's configuration, generated by ai-ctl from its inventory.
# `ai-ctl up` writes it again: change the inventory instead.

# The gateway's log keeps the models' output too: llama-swap holds it in
# memory only otherwise, and loses it when it stops.
logToStdout: "proxy,upstream"

# Every request that reads data or runs a model needs ai-ctl's API key, which
# `ai-ctl up` passes to llama-swap in its environment, and llama-swap to each
# backend in its own; sd-server and Basalt read it from the file `up` keeps it in.
apiKeys: ["${env.AI_CTL_API_KEY}"]

# llama-swap keeps a line a request here, for the language models as for the
# image and speech ones: its model, its duration and its tokens, and of a
# failed request the first 500 bytes of its error, which may quote the prompt;
# and a pause of the models, which a stop no longer ends. It holds the last
# 1000 requests in memory only otherwise, and loses them when it stops.
store:
  path: "/state/gateway/files/activity.sqlite"

# A browser signed in to the web UI keeps the key's power in a cookie it also
# sends to the host's other ports: the session ends after 30 minutes unused,
# and 8 hours after the sign-in however often the cookie's holder renews it.
ui:
  session:
    ttl: 30m
    maxLifetime: 8h

models:
  "qwen":
    cmd: |
      /bin/ai-ctl guard --model qwen --llama-cpp --
      /data/builds/llama.cpp/b11538/llama-server
      --host 127.0.0.1
      --port ${PORT}
      --alias qwen
      --metrics
      --model /ai/models/llm/qwen/Qwen-Q4_K_M.gguf
      --mmproj /ai/models/llm/qwen/mmproj-F16.gguf
      --ctx-size 98304
      --chat-template-kwargs '{"a":"b c"}'
      --jinja
    proxy: "http://127.0.0.1:${PORT}"
    checkEndpoint: "/health"
    env:
      - "LLAMA_API_KEY=${env.AI_CTL_API_KEY}"
    ttl: 1800
    # llama-server advertises keep-alive on a streamed response, then closes the
    # connection: a request sent right after reuses it and fails with 502
    # "proxy error: EOF" (llama-swap #1205), until llama.cpp v1.1.0 (#29680).
    disableKeepAlives: true
    capabilities:
      in: ["text", "image"]
      out: ["text"]
      tools: true
      context: 98304
    capacities:
      vram: 22733
    evict_cost: 22733
  "fast-1.0":
    cmd: |
      /bin/ai-ctl guard --model fast-1.0 --llama-cpp --
      /data/builds/llama.cpp/b11538/llama-server
      --host 127.0.0.1
      --port ${PORT}
      --alias fast-1.0
      --metrics
      --model '/ai/models/llm/qwen/My Model #1.gguf'
      --ctx-size 4096
    proxy: "http://127.0.0.1:${PORT}"
    checkEndpoint: "/health"
    env:
      - "LLAMA_API_KEY=${env.AI_CTL_API_KEY}"
    # llama-server advertises keep-alive on a streamed response, then closes the
    # connection: a request sent right after reuses it and fails with 502
    # "proxy error: EOF" (llama-swap #1205), until llama.cpp v1.1.0 (#29680).
    disableKeepAlives: true
    capabilities:
      in: ["text"]
      out: ["text"]
      tools: true
      context: 4096
    capacities:
      vram: 21094
    evict_cost: 21094

routing:
  router:
    use: "capacity"
    settings:
      # Models run side by side only when their VRAM budgets fit in 23051 MiB,
      # the GPU's 24075 usable MiB less the inventory's margin of 1024 MiB.
      # Evicting a model costs its budget, which loading it again reads back.
      capacity:
        pools:
          vram: 23051

hooks:
  on_startup:
    preload:
      - "qwen"
"#
        );
    }

    #[test]
    fn the_yaml_stops_a_container_by_its_name() {
        let yaml = generated(in_a_container()).unwrap().to_yaml();
        assert!(
            yaml.contains(
                "      ghcr.io/ggml-org/llama.cpp:server-cuda13\n      --host 127.0.0.1\n"
            ),
            "{yaml}"
        );
        assert!(
            yaml.contains(
                "      --temp 0.7\n    cmdStop: \"podman stop ai-ctl-qwen\"\n    proxy: "
            ),
            "{yaml}"
        );
    }

    /// What `id`'s entry ends with when it takes `vram_mib` of the pool and
    /// costs `evict_cost` to evict.
    fn takes(vram_mib: u64, evict_cost: u32) -> String {
        format!("    capacities:\n      vram: {vram_mib}\n    evict_cost: {evict_cost}\n")
    }

    #[test]
    fn every_model_takes_its_vram_budget_from_the_pool() {
        // The capacity router counts a model without `capacities` as taking
        // nothing, and starts it beside any other.
        let (mut parts, runtimes) = audio_and_image();
        for (model, vram_mib) in parts.models.iter_mut().zip([2213, 18591, 4759, 7953]) {
            model.vram_mib = Some(vram_mib);
        }
        parts.models.push(model("qwen"));
        let yaml = generated_with((parts, runtimes)).unwrap().to_yaml();
        for (id, vram_mib) in [
            ("whisper-large-v3-turbo", 2213),
            ("flux-3-image-klein", 18591),
            ("qwen3-tts-q8", 4759),
            ("fish-s2-pro-q8", 7953),
            ("qwen", 22733),
        ] {
            let block = block(&yaml, id);
            assert!(
                block.ends_with(&takes(vram_mib, vram_mib as u32)),
                "{block}"
            );
        }
    }

    /// The routing section of the configuration of `parts`.
    fn routing(parts: InventoryParts) -> String {
        let yaml = generated(parts).unwrap().to_yaml();
        let start = yaml.find("\nrouting:\n").unwrap();
        yaml[start..].to_owned()
    }

    #[test]
    fn the_pool_is_the_gpus_usable_memory_less_the_margin() {
        assert_eq!(
            routing(parts()),
            r#"
routing:
  router:
    use: "capacity"
    settings:
      # Models run side by side only when their VRAM budgets fit in 23051 MiB,
      # the GPU's 24075 usable MiB less the inventory's margin of 1024 MiB.
      # Evicting a model costs its budget, which loading it again reads back.
      capacity:
        pools:
          vram: 23051
"#
        );
        let mut no_margin = parts();
        no_margin.gateway.vram_margin_mib = 0;
        assert!(routing(no_margin).ends_with("          vram: 24075\n"));
        let mut one_left = parts();
        one_left.gateway.vram_margin_mib = 24074;
        assert!(routing(one_left).ends_with("          vram: 1\n"));
    }

    #[test]
    fn a_model_larger_than_the_pool_takes_all_of_it_and_runs_alone() {
        let models = [("small", 1000), ("huge", 24075), ("full", 23051)];
        let yaml = generated(sized(&models)).unwrap().to_yaml();
        assert!(block(&yaml, "small").ends_with(&takes(1000, 1000)));
        assert!(block(&yaml, "full").ends_with(&takes(23051, 23051)));
        let huge = block(&yaml, "huge");
        assert!(
            huge.ends_with(&format!(
                "    # Its budget of 24075 MiB exceeds the pool's 23051: it takes all of it,\n    \
                 # and runs alone.\n{}",
                takes(23051, 24075)
            )),
            "{huge}"
        );
    }

    #[test]
    fn the_models_past_the_cards_memory_are_refused_together() {
        let models = [
            ("fits", 24075),
            ("over", 24076),
            ("small", 1000),
            ("huge", 40000),
        ];
        let past = |model: &str, vram_mib| ConfigError::PastTheCard {
            model: model.into(),
            vram_mib,
            gpu_mib: 24075,
        };
        let errors = generated(sized(&models)).unwrap_err();
        assert_eq!(errors, [past("over", 24076), past("huge", 40000)]);
        assert_eq!(
            errors[0].to_string(),
            "model `over` needs 24076 MiB (vram_mib), more than the GPU's 24075 usable MiB"
        );
    }

    #[test]
    fn a_margin_that_leaves_the_models_nothing_is_refused() {
        let nothing = |margin: u32| {
            format!(
                "the inventory's margin of {margin} MiB (vram_margin_mib) leaves the models \
                 nothing of the GPU's 24075 usable MiB"
            )
        };
        for margin in [24075, 30000] {
            let mut parts = parts();
            parts.gateway.vram_margin_mib = margin;
            let errors = generated(parts).unwrap_err();
            assert_eq!(InvalidConfig(errors).to_string(), nothing(margin));
        }

        // Listed after the models' own refusals.
        let mut templated = parts();
        templated.gateway.vram_margin_mib = 24075;
        templated.models[0].flags.insert(
            "chat-template-file".into(),
            FlagValue::Text("${HOME}/t.jinja".into()),
        );
        let errors: Vec<String> = generated(templated)
            .unwrap_err()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            errors,
            [
                "model `qwen`: `${HOME}/t.jinja` contains `${`, which llama-swap reads as a macro \
                 and cannot escape"
                    .to_owned(),
                nothing(24075),
            ]
        );
    }

    #[test]
    fn any_number_of_models_is_written() {
        // Any two of these fit together and no three: 45150 sets of
        // llama-swap's `matrix`, past the 20000 ai-ctl wrote at most.
        let ids: Vec<String> = (0..301).map(|i| format!("m{i}")).collect();
        let models: Vec<(&str, u32)> = ids.iter().map(|id| (id.as_str(), 10000)).collect();
        let yaml = generated(sized(&models)).unwrap().to_yaml();
        assert!(block(&yaml, "m300").ends_with(&takes(10000, 10000)));
    }

    #[test]
    fn each_models_command_starts_with_the_guard() {
        let guard = |parts: InventoryParts| generated(parts).unwrap().models[0].guard.join(" ");
        let with = |mut parts: InventoryParts, ram_mib, ram_reserve_mib| {
            parts.models[0].ram_mib = ram_mib;
            parts.gateway.ram_reserve_mib = ram_reserve_mib;
            parts
        };
        let unchecked = "/bin/ai-ctl guard --model qwen --llama-cpp --";
        assert_eq!(guard(with(parts(), None, None)), unchecked);
        assert_eq!(guard(with(parts(), Some(11801), None)), unchecked);
        assert_eq!(guard(with(parts(), None, Some(8192))), unchecked);
        assert_eq!(
            guard(with(parts(), Some(11801), Some(8192))),
            "/bin/ai-ctl guard --model qwen --ram-mib 11801 --reserve-mib 8192 --llama-cpp --"
        );

        assert_eq!(
            guard(with(in_a_container(), Some(11801), Some(8192))),
            "/bin/ai-ctl guard --model qwen --ram-mib 11801 --reserve-mib 8192 --container --"
        );
    }

    #[test]
    fn the_guard_is_told_which_servers_are_native_builds_of_llama_cpp() {
        // The models whose guard is told, then the others.
        let told = |parts: InventoryParts, runtimes: &BTreeMap<String, Runtime>| {
            let inventory = Inventory::new(parts).unwrap();
            let config =
                generate(&inventory, runtimes, GPU_MIB, server_files(), &NO_IDENTITY).unwrap();
            let (told, untold): (Vec<ModelEntry>, Vec<ModelEntry>) = config
                .models
                .into_iter()
                .partition(|model| model.guard.iter().any(|word| word == "--llama-cpp"));
            let ids = |models: Vec<ModelEntry>| -> Vec<String> {
                models.into_iter().map(|model| model.id).collect()
            };
            (ids(told), ids(untold))
        };
        assert_eq!(told(parts(), &runtimes()), (vec!["qwen".into()], vec![]));
        // An image has its own `/etc` and home.
        assert_eq!(
            told(in_a_container(), &runtimes()),
            (vec![], vec!["qwen".into()])
        );
        let (parts, runtimes) = on_basalt();
        assert_eq!(
            told(parts, &runtimes),
            (vec!["qwen".into()], vec!["qwen4-35b-a3b-basalt".into()])
        );
        let (parts, runtimes) = audio_and_image();
        assert_eq!(told(parts, &runtimes).0, Vec::<String>::new());
    }

    #[test]
    fn a_configuration_starts_the_program_of_each_native_model() {
        let yaml = generated(parts()).unwrap().to_yaml();
        let starts = |program: &str| starts_program(&yaml, Path::new(program));
        assert!(starts("/data/builds/llama.cpp/b11538/llama-server"));
        assert!(!starts("/data/builds/llama.cpp/b1153/llama-server"));
        assert!(!starts("/data/builds/llama.cpp/b11538"));
        assert!(!starts("/ai/models/llm/qwen/Qwen-Q4_K_M.gguf"));

        let spaced = "/home/me/AI data/builds/llama.cpp/b11538/llama-server";
        let mut runtimes = runtimes();
        runtimes.insert("llama-native".into(), native_build(spaced));
        let config = generate(
            &Inventory::new(parts()).unwrap(),
            &runtimes,
            GPU_MIB,
            server_files(),
            &NO_IDENTITY,
        )
        .unwrap();
        assert!(starts_program(&config.to_yaml(), Path::new(spaced)));
    }

    #[test]
    fn an_inventory_without_models_gives_an_empty_map() {
        let mut parts = parts();
        parts.models.clear();
        assert_eq!(
            generated(parts).unwrap().to_yaml().lines().last(),
            Some("models: {}")
        );
    }

    #[test]
    fn words_are_quoted_only_when_the_splitter_needs_it() {
        assert_eq!(shell_word("--port"), "--port");
        assert_eq!(shell_word("${PORT}"), "${PORT}");
        assert_eq!(
            shell_word("127.0.0.1:${PORT}:8080"),
            "127.0.0.1:${PORT}:8080"
        );
        assert_eq!(shell_word("nvidia.com/gpu=all"), "nvidia.com/gpu=all");
        assert_eq!(shell_word(""), "''");
        assert_eq!(shell_word("a b"), "'a b'");
        assert_eq!(shell_word("#1"), "'#1'");
        assert_eq!(shell_word("it's"), r"'it'\''s'");
        assert_eq!(shell_word(r"C:\x"), r"'C:\x'");
        assert_eq!(shell_word("é"), "'é'");
    }

    #[test]
    fn a_double_quoted_scalar_escapes_quotes_and_backslashes() {
        assert_eq!(quoted("qwen"), r#""qwen""#);
        assert_eq!(quoted(r#"a"b\c"#), r#""a\"b\\c""#);
    }

    #[test]
    fn a_program_path_that_is_not_utf8_is_refused() {
        use std::os::unix::ffi::OsStrExt;
        let odd = PathBuf::from(std::ffi::OsStr::from_bytes(
            b"/home/s\xe9b/.local/share/ai-ctl/builds/llama.cpp/b11538/llama-server",
        ));
        let mut runtimes = runtimes();
        let build = BuildId::parse("b11538").unwrap();
        let runtime = Runtime::Native {
            binary: odd.clone(),
            build,
        };
        runtimes.insert("llama-native".into(), runtime);
        assert_eq!(
            generate(
                &Inventory::new(parts()).unwrap(),
                &runtimes,
                GPU_MIB,
                server_files(),
                &NO_IDENTITY
            ),
            Err(InvalidConfig(vec![ConfigError::OwnPath {
                variable: "XDG_DATA_HOME",
                path: odd
            }]))
        );
    }
}

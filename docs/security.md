# Security

Who can reach the gateway and the backends ai-ctl runs, what guards them and what does not, and
what ai-ctl runs on the user's behalf. What it says of the other projects is read in their sources
at llama-swap v287, the release ai-ctl pins, llama.cpp v1.2.0, whisper.cpp v1.9.6,
stable-diffusion.cpp `master-1307-0a45f1e`, audio.cpp v0.9.9 and Basalt v0.11.0, with ai-ctl's
patches applied, and of the tools around them at `uv` 0.11.3, podman 5.8.11 and Fedora 44's
firewalld 2.4.4. How llama-swap and llama-server handle a key is in
[stack.md §4](stack.md#4-client-configuration); this document says what follows from it.

The boundary is the user's account. ai-ctl guards the gateway and the backends against other
users, web pages, containers and the network. It does not guard them against code that runs as
the user, which can read everything ai-ctl reads.

---

## 1. At a Glance

| Who | Reaches | What stops them |
|---|---|---|
| Another user of the machine | The gateway's port and every backend's port, on loopback | The API key, in a file and in process environments only the user can read; not on a backend's port taken before the backend binds it (§2), nor on the gateway's port taken while the gateway is down (§3), nor on a port of the host the web UI was opened at, to which the browser sends the UI's session (§3) |
| A web page open in the user's browser | The same ports, through the requests the browser sends for it | The API key. CORS does not (§5) |
| A container | The host's loopback, when its network leads there | The API key |
| The network: the LAN, and over IPv6 whoever routes to the machine's global address | Nothing while `listen` is a loopback address. With `expose = true`, the gateway on `listen`'s addresses, every IPv4 and IPv6 address of the machine for `0.0.0.0` (§4) | Loopback. With `expose = true`, the key alone, sent in clear, wherever the firewall lets the port in, as Fedora Workstation's does by default (§4) |
| Code that runs as the user | Everything | Nothing: it can read the key (§3) |
| Whoever writes the inventory, a release, a source tree, a model or an image ai-ctl runs, or pushes a tag of ai-ctl | Code run as the user | The checks of §7, which narrow who can change what runs, not what it does |

---

## 2. What Listens

- **The gateway**, llama-swap, on `gateway.listen`: `127.0.0.1:8080` by default. Every route that
  reads data or runs a model answers 401 without the key, everything under `/api/`, `/v1/`,
  `/upstream/<model>/`, `/running` and the logs included. What answers without it tells only that a
  gateway runs: `/health` and `/wol-health`, the same handler; `/favicon.ico`; the redirects of
  `GET /` and `/ui` to `/ui/` and of `GET /upstream` to the UI's list of models; the files of the
  web UI under `/ui/`, its sign-in form among them, which hold no data, all the UI shows coming
  from `/api/` and the model routes; an `OPTIONS` on any route, the CORS preflight, answered 204
  before the key is asked; and the UI's session route, `/api/ui/session`, whose sign-out, `DELETE`,
  answers 204 to the gateway's own origin and 403 otherwise, and whose sign-in, `POST`, answers 403
  before the key is asked when the request is not of the gateway's origin or carries no Bearer key,
  429 once its attempts run over their limit. A path llama-swap has no route for gets its 404.
- **The backends**, llama-server, on `127.0.0.1:${PORT}`, at ports llama-swap assigns from 5800.
  Every route answers 401 without the key except `/health`, `/v1/health`, `/`, the files of the web
  UI a llama-server embeds, which ai-ctl's build leaves out (§7), and an `OPTIONS`, answered before
  the key. ai-ctl passes `--host 127.0.0.1` and reserves the flags `host` and `port`, so no
  inventory moves a backend off loopback, `expose` or not, and those that in llama-server v1.2.0
  move its routes or its listener, give it another model, unload it or give a key holder more
  than the model, a shell among it, each named with what it does in
  [llm/llama-cpp.md §3](llm/llama-cpp.md#3-arguments-behind-the-gateway).
  An image backend runs with `--network host` and binds the same address
  ([llm/llama-cpp.md §2](llm/llama-cpp.md#2-native-build-or-official-image)).
- **The audio and image backends**, `whisper-server`, `sd-server` and `audiocpp_server`, on the
  same address and ports, from ai-ctl's builds only: an inventory cannot run them from an image.
  `whisper-server` and `audiocpp_server` require the key by ai-ctl's patches (§7), every route
  but `/health` answering 401 without it; `sd-server` requires it by an option of its own, which
  ai-ctl gives the key file (§3), every route but `GET /` and the `OPTIONS` preflight, answered
  204 before the key is asked. ai-ctl passes the loopback address and
  reserves the flags that move it or the routes:
  `host`, `port`, `inference-path` and `request-path` for `whisper-server`; `listen-ip` and
  `listen-port` for `sd-server`; `host`, `port`, `config` and the UI's flags for
  `audiocpp_server`, whose configuration ai-ctl writes under
  `~/.local/state/ai-ctl/gateway/audiocpp/`, in a directory only the user can read.
- **Basalt**, `basalt serve`, on the same address and ports, from ai-ctl's build only: it requires
  the key by an option of its own, which ai-ctl gives the key file (§3). ai-ctl passes the loopback
  address and `--image-remote-only`, so that a request, which through the gateway comes from this
  machine, names no file of it nor a host to fetch from, but under the folders and hosts the
  inventory opens with `image-dir` and `image-url-host`. It reserves the flags that would move the
  server or open it: `host`, `port` and `listen-fd`, a socket passed in that replaces both;
  `web-host` and `web-port`, a second listener; `config`, a file that could carry any of them;
  `image-remote-only`; Basalt's own loading and unloading of models,
  which llama-swap does, `lazy`, `idle-unload`, `idle-sleep`, `model-cache-mib` and
  `max-loaded-models`; `mock-engine`; and `engine-bin`, the engine `basalt serve` gives its server,
  the build's. A flag written with `=` is refused, Basalt's parser reading `--api-key=k` as
  `--api-key k`. Without the key it serves its page `/`, its monitor's page `/api-monitor`,
  `/docs`, `/redoc` and `/openapi.json`, its page's files under `/web/` and `/fonts/`, static files
  that hold no data; `/health` and `/api/health`, which give the model's name, its context size,
  whether it reads images, whether a key is set, whether the model is loaded or how far its load
  is, whether the server is paused, a swap of models under way and, when the inventory sets
  `max-queue` or `queue-timeout`, how many requests wait and how many were refused; and
  `/api/extra/version`, a constant. An `OPTIONS` on any path answers 204, a preflight that grants
  nothing without the key, its CORS headers given on `/v1/*` to a listed origin alone. Every other
  route answers 401: the APIs of OpenAI, Anthropic
  and KoboldCpp, `/metrics`, its logs, its monitor's data, the loading, unloading, pause and sleep
  of its model, and the six `POST` routes under `/api/salty/` and `/api/config/` by which its page
  reads and edits the file `config` names, which write nothing on a server started without one, as
  ai-ctl's are. A `GET` that reads nothing asks no key: it gets 405 on the ten routes of the
  model's APIs that take a `POST` alone, `/v1/chat/completions` and `/tokenize` among them, and
  404 on the other paths without a `GET` handler, the model's controls and `/api/config/`
  included, but those of an OpenAI API it does not serve, such as `/v1/embeddings`, which get the
  401.

The flags ai-ctl reserves are among the long options it read in each server at one release of its
project, which the [README](../README.md#the-inventory) names. A flag of the inventory that is none
of those options is not refused: misspelled, or newer than that release, it could move the server
or replace its model, and `doctor` and `up` warn of each such flag, naming its table and the
release ([commands.md](commands.md#doctor)).

Loopback keeps the network out, not the machine's other users: every local process reaches it.

**A backend's port taken first.** Each model has a port from 5800, fixed when the gateway starts
([gpu/llama-swap.md](gpu/llama-swap.md#what-llama-swap-offers)); its backend binds it when the
model starts on demand, and frees it when its `ttl` unloads it. llama-swap takes the first 200 on
the entry's `checkEndpoint`, `/health`, or `/` for `sd-server`, for the backend, from 250 ms after
the start, and reaches its backends over TCP only
([stack.md §3.3](stack.md#33-server-and-gateway-arguments)). A process that binds that port before
the backend answers that check in its place: llama-swap forwards it every request for the model,
the client's `Authorization` header included, so that the squatter gets the key and the prompts,
and writes the answers, tool calls for a coding agent among them. Each server ends on a taken
port, but too late: llama-server exits when it fails to bind, before it loads its model, where
the first check, 250 ms after the start, may come sooner, and `whisper-server`, `audiocpp_server`
and `sd-server`, under the `--eager-load` ai-ctl gives it, bind only once their model is loaded,
which gives a
squatter the whole load; Basalt refuses a taken port at its start, with 2. There is no race to
win. ai-ctl does not close this: llama-swap takes any 200 for the backend, and a model's port is
found by reading the configuration or by scanning loopback. What protects the backends is who else
can run a process on the machine.

---

## 3. The API Key

### Where It Lives

The first `ai-ctl up` that starts the gateway creates the key: 32 random bytes in hexadecimal, in
`~/.local/state/ai-ctl/api-key` (under `$XDG_STATE_HOME` when that is set), mode 0600, written
whole or not at all. Later runs keep it. `up` passes it to llama-swap in the variable
`AI_CTL_API_KEY`. The configuration reads it as `apiKeys: ["${env.AI_CTL_API_KEY}"]` and gives it
to each backend as `LLAMA_API_KEY`, with `--env LLAMA_API_KEY` for a container; `sd-server` and
Basalt, which read no key from their environment, get the file's path by their own
`--api-key-file`. A key written by hand in its place is the file's first line, printable ASCII
without a space, a comma, a double quote at its start, which llama-server v1.2.0 drops as the
quoting of its list of keys, or `${`, which llama-swap would read as a macro; the spaces and tabs
around it and the line's end, `\n` or `\r\n`, are left out, the last line needs no end, and only
blank lines may follow the key. It is the one key the three readers of the file all take from it:
`sd-server` master-1307-0a45f1e takes a key from each line that is not blank
(`examples/server/server_access.cpp`), and Basalt v0.11.0 the first line's alone, none when that
line is blank (`serve/security.py`). A file that holds no such key, an empty one or one with a
blank first line or a second key, is refused with what to write in it: `up` starts no gateway on
it, and no command sends a request with it. Write it at mode 0600: ai-ctl narrows the mode of no
file it did not create. Therefore:

- no configuration, command line or log holds the key: `gateway config` prints the configuration
  as `up` writes it, and `ps` shows no key;
- a process's environment, `/proc/<pid>/environ`, is readable by its owner only (mode 0400);
- llama-swap refuses to start without the variable, so a gateway never runs open by mistake;
- the gateway and its backends keep the key `up` started them with, whatever happens to the file
  afterwards, but a model of `sd-server` or Basalt, which read the file each time they start:
  started after the file changed, it holds the new key while the gateway holds the old one, until
  `ai-ctl down` and `ai-ctl up`
  ([stable-diffusion-cpp.md §3](image/stable-diffusion-cpp.md#3-the-key)).

To change the key, remove the file, then run `ai-ctl down` and `ai-ctl up`; with the gateway down,
remove the file before `ai-ctl up`. Clients that read the file get the new key the next time they
read it; OpenWebUI needs it pasted again in its five settings (§6).

**One key guards the gateway and every backend.** llama-swap forwards the client's
`Authorization` or `x-api-key` header to the backend unchanged, so a backend started with the
gateway's key accepts every request that passed the gateway on it, `/upstream/<model>/…` included,
but `sd-server`, which also refuses a `Host` or an `Origin` it does not know (§4). A request that
passed on the web UI's session, or on the key as Basic credentials, reaches the backend without a
key it reads, and gets the backend's 401, `Invalid API Key`, or
`missing or wrong API key` from Basalt: llama-swap keeps the session's key from its upstreams. So
the web UI lists the models, loads and unloads them and shows the logs and
the activity, but a chat typed in it is refused by the model: a chat goes by a client that sends
the key. Each
loaded backend asks the key on its own port too, where llama-server's CORS allows every origin,
and all ask the same one: llama-swap forwards the client's header as it is, and a client holds
one key. The flags `api-key` and `api-key-file` are
reserved: a second key would open a backend to it, and `--api-key` shows on the command line to
every user.

**No variable of the environment `up` runs in gives a backend its address, its port, its key, its
routes or its model, nor an option of its command but `HF_TOKEN`, llama-server's `--hf-token`.**
llama-swap passes its own environment on to each backend, so `up` starts it without the variables a
backend would read for one:

| Variable | Read by | As |
|---|---|---|
| `LLAMA_ARG_*` | llama-server v1.2.0 | Its options, `LLAMA_ARG_API_KEY_FILE`, a second key, and `LLAMA_ARG_TOOLS` and `LLAMA_ARG_AGENT`, its built-in tools, a shell among them (`common/arg.cpp`) |
| `MTMD_BACKEND_DEVICE` | llama-server v1.2.0 | Its `--mmproj-device` (`common/arg.cpp`) |
| `LLAMA_API_KEY` | llama-server v1.2.0, and `whisper-server` and `audiocpp_server` as ai-ctl patches them | The key, which the configuration sets for each model that reads it there |
| `AIP_*` | llama-server v1.2.0 | `AIP_MODE=PREDICTION` moves it to the port `AIP_HTTP_PORT` names, 8080 by default, where llama-swap does not look for it, and adds the routes `AIP_HEALTH_ROUTE` and `AIP_PREDICT_ROUTE` name (`tools/server/server-http.cpp`) |
| `LLAMA_SERVER_ROUTER_PORT` | llama-server v1.2.0 | Its place under a router of llama-server's own: it answers 403 to a request that carries `Origin`, `Sec-Fetch-Site` or `Sec-Fetch-Mode` (`tools/server/server-http.cpp`), and ends when its standard input does (`tools/server/server-common.cpp`) |
| `WHISPER_ARG_DEVICE` | `whisper-server` v1.9.6 | Its `--device` (`examples/server/server.cpp`) |
| `ANEFORGE_ENCODER` | `whisper-server` v1.9.6 | An encoder for Apple's Neural Engine in place of the model's: off Apple's hardware none loads, and neither does the model (`src/whisper.cpp`, `src/aneforge/whisper-aneforge.cpp`) |

`sd-server` master-1307-0a45f1e and Basalt v0.11.0 read none of these from a variable, and
`audiocpp_server` v0.9.9 the key alone. Every other variable passes to a native server, which
inherits llama-swap's environment whole: a cache folder, a proxy, `HF_TOKEN`, which llama-server
v1.2.0 sends only with the download of the repository `hf-repo` or a preset names, both refused
(§2), a draft's alone, `spec-draft-hf` or `hf-repo-draft`, downloading nothing,
`CUDA_VISIBLE_DEVICES`, a setting of a log or of ggml's CUDA code. A container gets less of it:
`LLAMA_API_KEY`, which `podman run --env` names and llama-swap sets for it, and the proxy
variables podman passes on by default, `http_proxy`, `https_proxy`, `ftp_proxy`, `no_proxy` and
their upper-case forms (podman-run(1), `--env` and `--http-proxy`), which may carry a proxy's
credentials.

llama-server v1.2.0 reads its options from two files as well, before its variables and its
command, and no option of its own turns that off: `/etc/llama.cpp/config.ini`, then
`llama.cpp/config.ini` under `$XDG_CONFIG_HOME`, or under `~/.config` when that variable is unset
or empty (`common/arg.cpp`). An `api-key` there is a second key, and an option the model's command
does not give is the file's. So while either file exists and a model runs on a native build of
llama.cpp, `up` starts no gateway and `doctor` fails, each naming the file to remove or rename.
The guard at the head of such a model's command looks again each time llama-swap starts its
server: a file written while the gateway runs stops that start, the reason in the gateway's log,
and the client's request fails as on a start the RAM does not hold, the next one trying again
([gpu/ram.md](gpu/ram.md#when-a-start-is-refused)). A directory at the path counts as the file,
and a link to nothing does not, as for llama-server. A model in a container is not concerned: its
server reads the image's files, not the machine's. ai-ctl looks for the user's file where
llama-server does, which takes `$XDG_CONFIG_HOME` as it is (`common/common.cpp`): the guard, in
the environment and the directory its server takes after it, leaves a relative path there to
count from that directory; `up` and `doctor`, in the environment they run in, which `up` passes
on to llama-swap, count it from the gateway's directory, `~/.local/state/ai-ctl/gateway`, where
`up` starts llama-swap.

### What It Guards

Every request to the gateway or to a backend except the health checks, the `OPTIONS` preflights,
the gateway's redirects, its `/favicon.ico` and what its UI's session route answers before the key
(§2), `sd-server`'s and llama-server's `GET /`, Basalt's `/api/extra/version`, and the static
files of §2: chat and completion requests,
the audio and image requests, `/upstream/<model>/…`, `/running`, the logs, `/api/models/unload`,
the pause and resume of every model, the event stream, the Help agent's `/api/mcp`, the realtime
websockets, the web UI's data, each backend's `/metrics`, `/slots` and `/props`, and the audio and
image servers' own routes, `sd-server`'s `/sdcpp/v1/…` among them, whatever the request's `Origin`.

Without the key, any local process or web page could load a model, evict the one in use, read the
log stream and use the GPU.

### What It Does Not Guard

- **Code that runs as the user.** It can read the key file, llama-swap's environment and
  OpenWebUI's volume, and needs none of them to stop the gateway or kill a backend. An agent's
  shell tool, a build script and a package's install hook all run as the user. ai-ctl has no
  defence there.
- **A browser that stored the key from llama-swap's login prompt, on a request the browser does
  not mark as another site's.** llama-swap also takes the key as HTTP Basic credentials, and asks
  for them with `WWW-Authenticate: Basic` on a 401 to a request that carries no `Sec-Fetch-Mode`,
  as a browser without Fetch Metadata sends; a browser that sends one, and the UI's own requests,
  are answered `Bearer`, which opens no prompt, the UI's pages signing in by a form
  (`internal/server/auth.go`). A browser that keeps them attaches them to the requests a page
  sends to the gateway. llama-swap answers 403 to a request carrying Basic credentials whose
  `Sec-Fetch-Site` is `cross-site` or `same-site`, but for a navigation to `/ui/`; a browser that
  sends no `Sec-Fetch-Site` is refused only on a request other than `GET` and `HEAD` whose `Origin`
  is not the gateway's host. A `GET` from such a browser still runs on those credentials, and so
  does every request from a page the gateway itself serves. Bearer credentials, which a page
  cannot attach without the key, are not concerned. The UI's sign-in, `POST /api/ui/session`,
  takes the key only as a Bearer token from a page of the gateway's own origin, and keeps it in a
  cookie, `HttpOnly` and `SameSite=Strict`, sealed by a key llama-swap draws at each start, so that
  each `up` signs the browser out; llama-swap honours that cookie only on a request a browser marks
  by `Sec-Fetch-Site` as the gateway's own origin, `same-origin`, or as started by the user,
  `none`, an address typed or a bookmark, or that carries no `Sec-Fetch-Site` and the gateway's
  `Origin` or `Referer`, which any client but a browser sets at will
  (`internal/server/ui_auth.go`). A page on another port of the same host is `same-site`, and
  refused.
- **A program on a port of the host the web UI was opened at, while the browser holds the UI's
  session.** A cookie is bound to a host, not to a port: the browser sends the session to every
  port of that host, on a navigation and on a resource any page of the host asks, such as an
  image. Another account that binds such a port, that of a local service stopped for a while, takes
  the session and replays it with the gateway's `Origin`: it gets the key's power without the key,
  the requests llama-swap captures in memory included, prompts and answers, 5 MB of them. The
  generated configuration ends a session after 30 minutes unused (`ui.session.ttl`, llama-swap's
  default being 7 days) and 8 hours after its sign-in (`ui.session.maxLifetime`, 30 days by
  default). The first limit does not bind whoever took the cookie, who renews it, and signing out
  drops the browser's copy alone: a copy taken before stays valid. `ai-ctl down`, then `ai-ctl up`,
  ends every session. Open the UI at `http://localhost:8080/ui/`, a host name the browser opens
  nothing else at, and sign out after use. **Never type the key into the Basic prompt in a browser
  used for browsing.** ai-ctl and the clients of §6 never need it.
- **The gateway's port while the gateway is down.** Between `ai-ctl down` and `ai-ctl up`,
  `127.0.0.1:8080` is free, and any account can bind it, the port being above 1024. The clients
  keep sending the key there, as a bearer token: OpenCode, which reads it in the file, and
  OpenWebUI, which holds it in its settings (§6); a program can hold it back until
  `ai-ctl status --json` says the
  gateway runs at a loopback address and it has itself checked that the PID `status` gives,
  `gateway.pid`, holds the listening socket, which `status` does not look at. A process
  that holds the port gets the key, which
  stays valid after the next `up`, and the prompts sent while it holds it, and writes their
  answers. It needs no race: the gateway is down in normal use. `up` refuses a taken address, and
  its error says to change the key when the program that holds it is unknown. A program that
  takes the address between that check and llama-swap's bind is not taken for the gateway
  either: `up` counts an answer only from the socket of the llama-swap it started, found in
  `/proc/net/tcp` or `tcp6` and the process's descriptors; on `0.0.0.0`, that socket is the
  dual-stack `[::]` Go opens in its place, and `up` checks that the port is free on both. `up`
  keeps the key from one start to the next: a key a program may have taken is changed by hand
  (Where It Lives).
- **The network.** With `expose = true`, the key and every prompt and answer cross the network in
  plain HTTP: ai-ctl configures no TLS. Whoever can watch the traffic takes the key.
- **What a key holder does.** There is one key and no roles: every client that holds it can load
  and evict models and read the log stream. It can pause the gateway, `POST /api/models/pause`:
  every model unloaded and every inference request refused with 503 until a resume, which the
  gateway's activity store keeps across `ai-ctl down` and `ai-ctl up`. It can read the running
  configuration through `/api/mcp`, each model's command and paths, with the variables named like a
  key redacted. On a llama-server model it reaches the folders the inventory names by `path`,
  `media-path` or `slot-save-path`; on one in an official image, with a projector, also the videos
  of `models_dir` and any `http` address the machine reaches, which it has the image's `ffmpeg`
  read ([llm/llama-cpp.md §3](llm/llama-cpp.md#3-arguments-behind-the-gateway)). On a
  `whisper-server` model whose flags set `convert`, it has the host's `ffmpeg` read a sound of the
  user's by its path (§7).
  It can empty an `audiocpp_server` of its model through
  `/upstream/<model>/v1/tasks/unload_all_models`, the next request loading it again. It can have
  the speech servers read files of the host by their path, as the user: `audiocpp_server` reads
  the audio a JSON transcription request or a `voice_ref` names, and answers its transcription or
  the speech in that voice ([audio-cpp.md §3](audio/audio-cpp.md#3-serving)); `whisper-server`'s
  `POST /load` loads a model from a path, says when nothing is there, and ends when the file fails
  to load ([whisper-cpp.md §2](audio/whisper-cpp.md#2-serving)); a script sent to `sd-server` as a
  job, `POST /upstream/<model>/sdcpp/v1/dgl/jobs`, reads the images, sounds, videos, tensors and
  media metadata the user can read, the sounds and videos the server's own readers do not take
  through `ffmpeg` (§7), and writes under `output` in the gateway's directory alone;
  `POST /upstream/<model>/sdcpp/v1/dgl/script` writes a
  script of any text under `dgl/` in the gateway's directory, named `<name>.dgl` in folders it
  creates there, and replaces one whose text the request gives as `previous_source`, and `GET`
  reads it back; `POST /upstream/<model>/sdcpp/v1/media/upload` saves an image, a video or a sound
  of up to 256 MiB, its header matching its extension, under `input/web-uploads/` in the gateway's
  directory; neither bounds the files' number, and ai-ctl removes none
  ([stable-diffusion-cpp.md §2](image/stable-diffusion-cpp.md#2-serving)).
  OpenWebUI's container holds the key (§6): what runs in it can send these requests.

---

## 4. Loopback and `expose`

- A non-loopback `gateway.listen` is refused unless `[gateway]` sets `expose = true`.
  `listen = "0.0.0.0:8080"` alone fails with "gateway.listen `0.0.0.0:8080` is not a loopback
  address, so the gateway would serve the network; set `expose = true` under [gateway] …". Any
  address of `127.0.0.0/8` and `[::1]` count as loopback.
- `expose` opens the gateway only; the backends stay on loopback (§2).
- `0.0.0.0` and `[::]` open the same: llama-swap, a Go program, listens on either through one
  dual-stack socket, `*:8080` in `ss -ltn`, which serves every IPv4 and every IPv6 address of the
  machine, its global IPv6 addresses included. A global IPv6 address may be reached from beyond
  the LAN where the router lets IPv6 in. To serve one network only, give that
  interface's own address, such as `192.168.1.20:8080`, which nothing else answers on.
- An exposed gateway still needs the key on each request, sent in clear (§3).
- An `sd-server` model answers 403 to a client that names the gateway by a host name, such as
  `http://<name>:8080`: llama-swap forwards the client's `Host`, and the server accepts only
  `localhost`, its own address and IP addresses
  ([stable-diffusion-cpp.md §2](image/stable-diffusion-cpp.md#2-serving)). Such a client needs
  `cors-origins = "http://<name>:<port>"` under `[defaults.sd-server]` of the inventory, which has
  the server accept that `Host`, and with it a request whose `Origin` it is: a page served there
  that holds the key reaches the image models as it does the others. The CORS headers `sd-server`
  sets for that origin stop at llama-swap, which strips an upstream's and sends its own (§5).
- ai-ctl does not touch the firewall. Fedora Workstation's default zone lets in every port above
  1024 (`/usr/lib/firewalld/zones/FedoraWorkstation.xml`, Fedora 44's firewalld 2.4.4), over IPv4
  and IPv6 alike: unless that zone was narrowed, an exposed gateway is on the network at once, the
  key its one guard.
- A client that holds the key and listens on the network opens the gateway to whoever reaches the
  client, whatever `listen` says: see OpenWebUI in §6.

---

## 5. CORS

llama-swap answers every origin with `Access-Control-Allow-Origin: *`, and its preflight allows
the `Authorization` header. llama-server allows every origin too, and warns about it at start only
when it has no key. ai-ctl leaves both as they are: CORS guards nothing here.

- **`allowedOrigins` is not access control**, as llama-swap's own guide *CORS and browser access*
  puts it. A request from an origin it does not list "is still handled
  normally", only without CORS headers. A list of origins stops, of another page's requests, those
  the browser preflights, such as a `POST` with a JSON body: "the browser stops at the failed
  `OPTIONS` and never sends the real request, so no model is loaded". One without a preflight, a
  plain cross-origin `GET`, is sent all the same, "so the work happens and the result is thrown
  away", and a client that is no browser ignores the list.
- llama-swap strips the CORS headers an upstream sets on proxied responses, so a backend's own
  CORS headers never reach a page through the gateway. An empty `allowedOrigins` is refused at
  startup.
- **The key is what refuses a page's request**: without it, a page gets 401, whatever its origin.
  DNS rebinding changes nothing either. llama-swap checks no `Host` header, but a rebound page
  still lacks the key.

---

## 6. Clients That Hold the Key

| Client | Gets the key | Where the key sits |
|---|---|---|
| ai-ctl | Reads the file at each request; its health checks send none | ai-ctl's file |
| OpenCode | `"apiKey": "{file:~/.local/state/ai-ctl/api-key}"` in `opencode.json` ([stack.md §4.2](stack.md#42-opencode)) | ai-ctl's file; OpenCode's configuration holds no key |
| A program of your own | As you write it: it can read the file at each request, and hold the key back until `ai-ctl status --json` says the gateway runs at a loopback address and it has itself checked that the PID `status` gives holds the listening socket ([stack.md §4.1](stack.md#41-a-program-of-your-own)) | ai-ctl's file |
| OpenWebUI | Pasted into five settings: its OpenAI connection, speech to text, text to speech, image generation and image editing ([openwebui.md §3](openwebui.md#3-the-key)) | Its volume, `open-webui` |

A client that holds the key passes the gateway on to whoever uses the client. OpenCode's tools
and a program of the user's run as the user already (§3). OpenWebUI serves a web page: anyone
who reaches it and logs in uses the gateway through it.

### OpenWebUI on Loopback

Publish OpenWebUI's container on loopback only, `-p 127.0.0.1:18000:8080`, as
[openwebui.md §1](openwebui.md#1-the-container) gives it. podman's `-p 18000:8080`, which names no
address of the host, binds the port on all of them, under `slirp4netns` as under `pasta`
(podman-run(1), 5.8.11): that gives the network a door to the gateway past `listen` and `expose`,
with OpenWebUI's own accounts as the only guard. `ss -ltn` shows the address port 18000 listens on.

The container reaches the gateway at `http://10.0.2.2:8080/v1` through slirp4netns's
`allow_host_loopback`, which opens the host's whole loopback to it: the gateway, the backends and
every other local service. The key guards the first two.

### The `unauthorized` Lines in the Log

Right after a backend's health check, llama-swap sends it a `GET /v1/models` of its own, which
carries no key, to learn what the server is. It goes on whatever the answer, and the model shows
`ready`. Every backend answers it 401, and llama-server alone writes it, a warning in the
gateway's log at each of its loads:

```
W srv    operator(): unauthorized: Invalid API Key
```

At another moment, that line is a request that reached a llama-server without the key: one sent
straight to its port, or one that passed the gateway on the web UI's session or on Basic
credentials, by `/upstream/<model>/…`. `whisper-server`, `audiocpp_server`, `sd-server` and Basalt
answer such a request 401 and write nothing of it. A request the gateway itself refuses for its
key leaves llama-swap's line, with the client's address:

```
[INFO] unauthorized: GET /v1/models from 127.0.0.1:53412
```

---

## 7. What ai-ctl Runs

Everything below runs as the user, on the host or in a rootless container. Each check narrows who
can change what runs; none makes untrusted content safe to run.

### The Inventory

The inventory decides what llama-swap runs: each model becomes a `cmd` that llama-swap runs on the
host when a request or a preload starts the model, through ai-ctl's own `guard`, which runs the words after its
`--` as they are, with no shell. ai-ctl writes each word of that command quoted for llama-swap's
shell-like split, inside a YAML literal block, and refuses a value that contains:

- `${`, which opens a macro for llama-swap, with no escape;
- a control character;
- U+2028 or U+2029, which llama-swap's YAML parser reads as line ends: such a character in a flag
  value, invisible or written as a TOML `\u2028` escape, would end the `cmd` block and add a model
  of the value's own, whose command llama-swap would run on the host;
- U+FFFE or U+FFFF, which llama-swap's YAML parser refuses anywhere in a file.

With these refused, a value cannot leave its word. The same holds for every text an
`audiocpp_server` model's configuration carries, which the YAML holds too, and for the two texts of a
model that embeds, `document` and `query`, whose line breaks alone are taken, written escaped. What the inventory
decides by design stays: the flags each server gets, among them flags that name files it reads,
such as `chat-template-file`, and the images the models run. Read an inventory someone else wrote as a
script before running it. `ai-ctl init` never overwrites the installed one.

### llama-swap Releases

`ai-ctl gateway install` installs the release ai-ctl pins, v287, and no other: llama-swap is
updated only through ai-ctl's pin. It downloads the release's archive from llama-swap's GitHub
releases, over HTTPS only, redirects included, and checks its SHA-256 against the digest ai-ctl
carries for that release, the only source of trust. That digest was read in the release's
published checksums when it was pinned, and found on the archive downloaded: trusted on first use,
then frozen. A mismatch says the archive is "corrupt or was tampered with". The release's
directory records the digest its archive was checked against, `archive.sha256`: the pinned
release installed already against the pinned digest becomes current again without a download;
one with no record or another digest is downloaded and checked again, and `up` refuses to run it
until then. A gateway started from it before keeps
running the binary replaced: `status` shows its configuration outdated, and `doctor` and `up` name
`ai-ctl down`, then `ai-ctl up`. `up` refuses as well, and `doctor` fails on,
a release behind the pin or ahead of it whose directory records no check: only an ai-ctl that pins
a release records its check, so a llama-swap put there by other means is refused, and one ahead of
the pin runs once the ai-ctl that pins it installed it. A release behind the pin whose check is
recorded, as the one an earlier ai-ctl pinned and installed, runs too, until `ai-ctl gateway
install` makes the pinned one current, then `ai-ctl down` and `ai-ctl up` restart the gateway on
it: what this document says of llama-swap is until then not read in the release that runs, a fix
the pinned one brings being absent from it. `up` warns of either each time it starts one, with the
three commands, and `doctor` warns of it too, with the first. The binary runs at once
(`-version`), then as the gateway.

### Build Sources

`ai-ctl build` clones a project's repository, `https://github.com/ggml-org/llama.cpp.git`,
`https://github.com/ggml-org/whisper.cpp.git`, `https://github.com/leejet/stable-diffusion.cpp.git`,
`https://github.com/0xShug0/audio.cpp.git` or `https://github.com/jesdga95/basalt.git`, fetches its tags with `--force`, drops those the
repository no longer holds, such as a release its project withdrew, resolves `latest` to the
newest release tag and compiles that commit. stable-diffusion.cpp's `ggml`
submodule comes from the repository its `.gitmodules` names at that commit,
`https://github.com/leejet/ggml.git`, at the commit its tree records, and so does NVIDIA's
CUTLASS, `https://github.com/NVIDIA/cutlass.git` (`v3.9.2`), whose headers are compiled into
`sd-server`'s CUDA kernels, a submodule of the project itself, `thirdparty/cutlass`.
No signature is checked; the build's `build.json` records the commit. A tag names whatever the
repository's owners make it name, and `--ref <commit>` builds exactly the commit given. The build
runs CMake and the compilers as the user, and its server serves every model.

A server ai-ctl builds loads its libraries from the toolkit and the system alone: with CMake's
default, the `RUNPATH` of a target that has an install rule, as the servers of llama.cpp,
whisper.cpp and stable-diffusion.cpp have, ends in an empty element that glibc reads as the
working directory, so that a library another account leaves in the directory the server runs in,
such as `/tmp`, runs in it as the user; ai-ctl builds with the options that end it
without one ([toolchain.md §3](toolchain.md#3-changing-the-cuda-version)).

`ai-ctl build outdated` reads each repository's tags with `git ls-remote`, and runs and writes
nothing. `ai-ctl build update` builds each project behind at the newest release tag, by the steps
above, one project after the other with no question between them: whoever can move a project's
newest tag chooses what it compiles, as with `build`, and it adds no check of its own. The user
runs it; no timer or unit does. llama-swap is not among what it builds.

Before the compile, the recipe's patches change the sources: `build.json` names them, and the
build keeps a copy of each in its `patches/`. A release one of them does not apply to is
refused, so that no server is built without what its patch adds ([builds.md](builds.md#build)).
A build made before its recipe gained a patch, set one of its CMake options or changed its value,
such as llama.cpp's `LLAMA_USE_PREBUILT_UI=OFF`, or installed another Python, and one made for
another card, is not what its recipe builds: `doctor` reports such a current build, and `up` and
`gateway config` refuse it when a model runs on it, naming `ai-ctl build use` for a suitable build
installed already, then the commands that build it again
([commands.md](commands.md#gateway-config)). The check does not see everything: of the options
ai-ctl sets for every project, it compares the card's architecture alone, not the others, such as
the compilers' paths, nor an option a recipe no longer sets, nor those it sets for a release
alone, llama.cpp's `LLAMA_BUILD_IS_DEV=OFF`, which change what the server says of itself, not what
it does. A patch is matched by its name: one rebased onto a newer release keeps its name and its
change, and one whose change differs takes a new name.

llama.cpp is built with `LLAMA_USE_PREBUILT_UI=OFF`, so `llama-server` has no web UI. Left on,
its build downloads the UI from the Hugging Face bucket `ggml-org/llama-ui`, falling back to the
bucket's mutable `latest` when the release's files are missing, checks it only against a digest
from the same place, and compiles each file's name into the server's code and each file's
content, a symbolic link followed, into the binary: content outside the commit `build.json`
records.
stable-diffusion.cpp's frontend is off, and the builds of whisper.cpp and audio.cpp fetch nothing.

Basalt's build is the one that downloads, its server being written in Python. `uv`, the one on the
`PATH`, read here at 0.11.3, fetches two things into the build. ai-ctl runs it with `--no-config`,
which has it read no configuration file, the user's or one around the working directory, and without
the caller's variables that choose its indexes, versions, Python or configuration file, such as
`UV_INDEX_URL`, `UV_EXCLUDE_NEWER`, `UV_FROZEN` or `UV_CONFIG_FILE`: none of them changes what is
fetched, and a mirror of PyPI set that way does not serve this build. The variables of the
network, `UV_OFFLINE`, of a mirror of the Python's releases, `UV_PYTHON_INSTALL_MIRROR`, of the
certificates and of the cache reach it, the digests checked all the same, and
`UV_PYTHON_DOWNLOADS=never` refuses the build:

- **Python 3.13.12**, from the releases of `astral-sh/python-build-standalone` on GitHub, checked
  against the SHA-256 that `uv` itself ships in its list of Pythons: what is trusted is the `uv`
  installed.
- **The server's packages**, from PyPI, at the versions the commit's `uv.lock` pins and checked
  against the digests it records (`--locked`, `--require-hashes`): what is trusted is Basalt's
  commit, as for its code. Wheels alone are taken, in reading the lock (`--no-build`) as in the
  install (`--only-binary :all:`), so that no package runs code of its own to install itself, nor to
  say what it requires when a release's lock is stale; the server runs their code as the user.

Nothing of it is updated between two builds: a package's fix reaches a machine with the Basalt
release that pins it, and `basalt serve` refuses to start on a version other than the pinned one.

**What decodes the files a client sends Basalt**, v0.11.0, which pins Pillow 13.0.0 and pypdf 7.0.1.
An image in JPEG, PNG, BMP or GIF goes to the engine's own decoder; Pillow first converts one in
WebP, TIFF, AVIF, HEIF, TGA, PPM or QOI, and a JPEG stored turned, and the server accepts no other
format, JPEG 2000 left out. A PDF is another path: `pypdf` reads it and, of a page the server reads
as a scan, has Pillow decode the images, JPEG 2000 among them. A `.docx`, a `.pptx` or an `.xlsx`
is opened by Python's own `zipfile` and `xml.etree.ElementTree`, held to 64 MiB a file, 64 MiB of
XML unpacked, 10,000 entries and 1,000 XML parts, with no bound of the server's on what an XML
entity expands to. A video is decoded by the machine's
FFmpeg libraries, releases 6 to 9, which the engine loads when it finds them. Each takes a client
that holds the key and sends a file made for it, such as one an agent was given to read; the
decoders run in the server's processes, as the user.

- whisper.cpp's `api-key.patch` makes `whisper-server` require the gateway's key, which it cannot
  do on its own ([whisper-cpp.md §3](audio/whisper-cpp.md#3-the-key)). The server refuses to
  start without `LLAMA_API_KEY`. It answers 401 to every request but its health check that sends
  neither `Authorization: Bearer <key>` nor `X-Api-Key: <key>`, and sends no
  `Access-Control-Allow-Origin: *`, the header by which whisper.cpp's own server lets any page
  read its answers.
- stable-diffusion.cpp needs no patch for the key: `sd-server` requires it by its own
  `--api-key-file`, and answers 403 to a foreign origin; it leaves `GET /` and the `OPTIONS`
  preflight open, the preflight answered 204 before the key is asked
  ([stable-diffusion-cpp.md §3](image/stable-diffusion-cpp.md#3-the-key)), and ends with 1 and a
  message when it cannot bind its port, so that llama-swap sees the failure. Its
  `wait-for-job.patch`
  lets a submission answer once its job has ended, `?wait=true` on a route the key already
  guards, so that the gateway sees the model busy for the whole of a video; the held request
  takes one of the server's threads, and its client's leaving cancels the job. Its
  `z-image-parts.patch` changes how one model's weights are loaded, and nothing a request reaches
  ([stable-diffusion-cpp.md §1](image/stable-diffusion-cpp.md#1-build)). Its recipe builds it with
  `SD_OPENSSL` off:
  a request holding the key can make `sd-server` download over HTTPS the model files a DGL script
  names, and without OpenSSL it answers 501, "this server was
  built without HTTPS download support" (`examples/server/routes_dgl.cpp`), so that ai-ctl's
  gateway fetches no model, as it neither downloads nor verifies one (below).
- audio.cpp's `api-key.patch` does the same for `audiocpp_server`
  ([audio-cpp.md §4](audio/audio-cpp.md#4-the-key)), at the top of the dispatch both its runtimes
  share, `GET /health` exempt. audio.cpp's own server runs a `text/plain` `POST`, which a page
  sends without a preflight; the patched one answers it 401 without the key.
- whisper.cpp's and stable-diffusion.cpp's `reuse-address.patch` make their server bind with
  `SO_REUSEADDR` alone, as llama-server does, in place of their cpp-httplib's `SO_REUSEPORT`
  ([whisper-cpp.md §2](audio/whisper-cpp.md#2-serving),
  [stable-diffusion-cpp.md §2](image/stable-diffusion-cpp.md#2-serving)). Under `SO_REUSEPORT`, a
  second server of the user binds a port the first still listens on and takes a share of its
  connections, the key with them, without a word. With the patch, a port another process listens
  on stops the server with 1, by its own code, and a port in TIME-WAIT does not.

Two servers run `ffmpeg`, a program of the host, to serve a request, as the user and with
llama-swap's environment, `AI_CTL_API_KEY` in it. llama-server is none of them: ai-ctl builds it
without the video input that would ([llm/llama-cpp.md §3](llm/llama-cpp.md#3-arguments-behind-the-gateway)).
`whisper-server`, under its flag `convert`, off by default, writes each upload to a file and runs
the first `ffmpeg` on the gateway's `PATH` on it, with no input format named and no whitelist, so
that an upload may name another file ([whisper-cpp.md §2](audio/whisper-cpp.md#2-serving)).
`sd-server` runs the one `SD_FFMPEG_PATH` names or else the first on the gateway's `PATH`. It
encodes a clip asked as `mp4` or `webm` and the `.flac`, `.mp3` and `.m4a` sounds a DGL script
saves, and reads the sounds and videos a script loads by their path
that the server's own readers, of WAV and AVI, do not take, any such file the user can read given
to its demuxers. A run that reads is held to ffmpeg's format and protocol whitelists, a file or a
pipe; one that encodes takes the server's own samples or frames from a pipe, under no whitelist
([stable-diffusion-cpp.md §2](image/stable-diffusion-cpp.md#2-serving)).

### Models

ai-ctl neither downloads nor verifies models
([models.md](models.md)). A GGUF carries the chat template llama-server
applies to every request, and a poisoned template changes the answers while the weights stay
untouched. Doctor's remedy for a missing model file is
`hf download <repo> <files> --revision <commit> --local-dir <dir>`. `<commit>` stays a placeholder
for a commit the user pins: a shell refuses the line as it stands. The remedy points to
[models.md §3](models.md#3-check-its-files) for the SHA-256 and template checks. The template check
runs llama.cpp's reader of a GGUF through `uvx`, which fetches its build backend and its packages
from PyPI at the newest version of each, with no lock and no digest, and runs them in the user's
account: unlike Basalt's build above, nothing ai-ctl holds pins that code. The same section compares
the template a Basalt pack carries, or the encoder Basalt renders the prompts of a pack of Qwen4's
chat protocol with, with the publisher's.

### Container Images

An image backend runs under rootless `podman run` with `--network host`,
`--security-opt label=disable`, the GPU, the models directory mounted read-only, and
`LLAMA_API_KEY` in its environment ([llm/llama-cpp.md §2](llm/llama-cpp.md#2-native-build-or-official-image)).
An image is therefore code that holds the key and reaches every service on the host's loopback.

- An image reference may carry a digest, `<image>:<tag>@sha256:<digest>`. podman then runs the
  digest's content, whatever the tag names now. Pin an image so, by the digest of its linux/amd64
  manifest, which `podman image inspect --format '{{.Digest}}' <image>` prints once it is pulled.
- `ai-ctl up` warns of each image a model runs that is named by its tag only.
- `up` pulls a missing image before it starts the gateway, which runs the image with
  `--pull=never`: a tag is resolved once, at the first pull.

ai-ctl checks no digest itself: podman does, on a reference that carries one, and an image named
by its tag alone gets `up`'s warning and runs. The
examples of the inventory `init` installs run native builds: `up` pulls nothing until an image is declared.

OpenWebUI's container, which ai-ctl does not run, holds the key too (§6):
[openwebui.md §1](openwebui.md#1-the-container) gives its command with the image pinned the same
way, by the digest of its linux/amd64 manifest.

### ai-ctl Itself

Production runs the binary of a release, which the workflow
`.github/workflows/release.yml` built and checked at its tag, installed by `gh release download`
with its `SHA256SUMS` checked ([release.md §5](release.md#5-installing-a-release)). Whoever can
push to the public repository `sebetc4/ai-ctl` a tag the release's guard accepts publishes a
binary that runs as the user: the guard checks that the tag names `Cargo.toml`'s version and a
dated entry, not who pushed it. The `SHA256SUMS` comes from the same release: it detects a
corrupt download, not a replaced release.

The CI runs the repository's code and its tests on a GitHub-hosted runner, in Fedora 44's
image pinned by digest, with a token that reads the repository alone. The job that publishes
runs no code of the repository, only `gh` on the build's artifact, its sum checked again
([release.md §4](release.md#4-what-it-trusts)).

---

## 8. Files ai-ctl Keeps

| File | Mode | Holds |
|---|---|---|
| `~/.local/state/ai-ctl/` | 0700 | The state: every file below but the inventory |
| `~/.local/state/ai-ctl/api-key` | 0600 | The key |
| `~/.local/state/ai-ctl/digests.json` | 0644 | The SHA-256 of each file of a model that embeds, with the file's path and what tells that it changed, no secret |
| `~/.local/state/ai-ctl/gateway/gateway.json` | 0644 | The running gateway's record: PID, binary, address, no secret; removed when it stops |
| `~/.local/state/ai-ctl/gateway/hold.json` | 0644 | The hold `down --hold` sets: the reason given, and its date; removed by `up --lift-hold` |
| `~/.local/state/ai-ctl/gateway/.lock` | 0644 | The lock `up`, `down` and `build prune` take, as do `build --force` and `build update` while they install over a build and `status` while it removes a stale record ([commands.md](commands.md#concurrency)), and what its last holder did, no secret |
| `~/.local/state/ai-ctl/gateway/starts.json`, `starts.lock` | 0644 | The models the guard let start, each with its PID, its start time and its `ram_mib`, and the lock a start holds, no secret |
| `~/.local/state/ai-ctl/gateway/llama-swap.yaml` | 0644 | The configuration `up` wrote, no secret |
| `~/.local/state/ai-ctl/gateway/output/`, `gateway/dgl/`, `gateway/input/web-uploads/` | 0755, in a 0700 directory | What a DGL job of `sd-server` writes, and the scripts and media files a key holder saves, each folder created by the server at its first write, never emptied by ai-ctl |
| `~/.local/state/ai-ctl/gateway/audiocpp/<model>.json` | 0644, in a 0700 directory | The configuration an `audiocpp_server` model's server reads, written by `up`: its family, task, mode, path, session options and voices, no secret |
| `~/.local/state/ai-ctl/gateway/activity.sqlite`, its `-wal` and `-shm` | 0644, in a 0700 directory | llama-swap's line a request: when, which model, the client's address, as the connection gives it or as a header the client sent claims it, its duration and tokens, and of a failed request its backend's error message, cut to 500 bytes, which may quote the prompt; no answer nor key ([gpu/llama-swap.md](gpu/llama-swap.md#what-llama-swap-offers)); never emptied by ai-ctl |
| `~/.local/state/ai-ctl/logs/gateway.log`, `gateway.log.1` | 0644 | The output of llama-swap and its backends, for this start and the previous one |
| `~/.local/state/ai-ctl/logs/build-<project>.log` | 0644 | The last build's output |
| `~/.config/ai-ctl/inventory.toml` | 0644 | The inventory |

ai-ctl creates the state directory, and each directory under it, at mode 0700, so only the user
reads the logs and the configuration, whatever the home directory's or `XDG_STATE_HOME`'s mode.
The files in it take the mode the umask leaves (0644 under Fedora 44's default umask), the key's
0600 aside. A state directory already there keeps its mode: one at 0755 is narrowed by hand, with
`chmod 700` on it and its `gateway` and `logs` directories. At its default verbosity, llama-server
logs model loads, file paths, timings and token counts, not prompts or answers. As ai-ctl runs
them, the audio and image servers write no prompt, answer or transcript either: `whisper-server`
writes its load, its timings, and the name of each uploaded file, which the client chooses;
`audiocpp_server` its device, its warm-ups and its address; `sd-server` its load, its placement on
the GPU, each request's size, seed and timings, and progress bars drawn with `\r` and `ESC[K`,
which `ai-ctl logs` passes to the terminal as they are. Basalt's server writes its load, each
request's slot, token counts and timings, and the name a client gives a document it sends. Flags
of the inventory can make a server say more, such as `audiocpp_server`'s `log`, or Basalt's `debug`,
which writes the text of each reply.

Basalt's engine writes its own lines outside the state directory, in
`~/.cache/basalt/<id>/engine.log`, a folder a pack, and its server repeats the warnings and errors
among them in the gateway's log (v0.11.0). Basalt creates the folder and the file at the mode the
umask leaves, 0755 and 0644 under Fedora 44's default: the home directory's mode alone keeps them
from the machine's other users. A log of 10 MiB or more moves to `engine.log.1` at the engine's
next start. The same folder takes the conversations Basalt parks on disk, when the inventory sets
`conversation-cache-disk-mib`. ai-ctl removes nothing of it.

The data directory, `~/.local/share/ai-ctl/` (sources, builds, llama-swap releases, bench runs),
and the configuration directory keep the umask's mode: they hold no secret.

---

## Sources

- [llama-swap](https://github.com/mostlygeek/llama-swap) at v287: [its routes, `internal/server/server.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/server.go), [the key and Basic credentials, `internal/server/auth.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/auth.go), [the UI's session, `internal/server/ui_auth.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/server/ui_auth.go), [an upstream's CORS headers, `internal/swaputil/cors.go`](https://github.com/mostlygeek/llama-swap/blob/v287/internal/swaputil/cors.go), [its guide *CORS and browser access*](https://github.com/mostlygeek/llama-swap/blob/v287/docs/kb/guides/api-integration/cors.md)
- [llama.cpp](https://github.com/ggml-org/llama.cpp) at v1.2.0: [`tools/server/server-http.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-http.cpp) for the public routes, the key and the `AIP_*` variables, [`common/arg.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/common/arg.cpp) for where the key and the options are read from, its `config.ini` files among them, [`common/common.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/common/common.cpp) for the directory of the user's, [`tools/server/server-common.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-common.cpp) for a router's child
- [stable-diffusion.cpp — `examples/server/server_access.cpp`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/server/server_access.cpp) and [its API](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/examples/server/api.md), [what `ffmpeg` reads and encodes, `docs/dgl.md`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/docs/dgl.md) and [`src/dgl/ops/ffmpeg.cpp`](https://github.com/leejet/stable-diffusion.cpp/blob/master-1307-0a45f1e/src/dgl/ops/ffmpeg.cpp), at `master-1307-0a45f1e`
- [whisper.cpp — its server's default headers and its device's variable, `examples/server/server.cpp`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/examples/server/server.cpp), [the encoder a variable names, `src/whisper.cpp`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/src/whisper.cpp) and [`src/aneforge/whisper-aneforge.cpp`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/src/aneforge/whisper-aneforge.cpp), and [its cpp-httplib's socket options, `examples/server/httplib.h`](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/examples/server/httplib.h), at v1.9.6
- [audio.cpp — its server's dispatch, `app/server/request_dispatch.h`](https://github.com/0xShug0/audio.cpp/blob/v0.9.9/app/server/request_dispatch.h), at v0.9.9
- [Basalt — `serve/handler.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/handler.py) and [`serve/security.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/security.py), [the image formats, `serve/engine/vision.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/engine/vision.py), [a PDF's pages and Office files, `serve/api/documents.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/api/documents.py), [video input and the engine's log, `docs/running.md`](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/running.md), [the folder of that log, `serve/engine/modelfile.py`](https://github.com/jesdga95/basalt/blob/v0.11.0/serve/engine/modelfile.py), [the packages it pins, `uv.lock`](https://github.com/jesdga95/basalt/blob/v0.11.0/uv.lock), at v0.11.0
- [uv](https://github.com/astral-sh/uv) at 0.11.3: [the Pythons it downloads and their SHA-256, `crates/uv-python/download-metadata.json`](https://github.com/astral-sh/uv/blob/0.11.3/crates/uv-python/download-metadata.json), [their check, `crates/uv-python/src/downloads.rs`](https://github.com/astral-sh/uv/blob/0.11.3/crates/uv-python/src/downloads.rs), [its variables, `crates/uv-static/src/env_vars.rs`](https://github.com/astral-sh/uv/blob/0.11.3/crates/uv-static/src/env_vars.rs), [its options, `crates/uv-cli/src/lib.rs`](https://github.com/astral-sh/uv/blob/0.11.3/crates/uv-cli/src/lib.rs), [its configuration files and `--no-config`](https://github.com/astral-sh/uv/blob/0.11.3/docs/concepts/configuration-files.md), [a refused download, `crates/uv/src/commands/python/install.rs`](https://github.com/astral-sh/uv/blob/0.11.3/crates/uv/src/commands/python/install.rs)
- [podman — `--publish`](https://github.com/containers/podman/blob/v5.8.11/docs/source/markdown/options/publish.md) and [`--network`, with `slirp4netns`'s `allow_host_loopback`](https://github.com/containers/podman/blob/v5.8.11/docs/source/markdown/options/network.md), of podman-run(1) at v5.8.11
- [Fedora's firewalld package — the zone `FedoraWorkstation.xml`](https://src.fedoraproject.org/rpms/firewalld/blob/7e6af330628dc8831845f64f70f8cc8d1d12db15/f/FedoraWorkstation.xml) and [the default zone its `firewalld.spec` gives a Workstation](https://src.fedoraproject.org/rpms/firewalld/blob/7e6af330628dc8831845f64f70f8cc8d1d12db15/f/firewalld.spec), at 2.4.4-1 on Fedora 44
- [models.md](models.md) §3; [stack.md](stack.md) §3.3 and §4; [llm/llama-cpp.md](llm/llama-cpp.md) §2; [llm/basalt.md](llm/basalt.md) §2; [audio/whisper-cpp.md](audio/whisper-cpp.md) §3; [audio/audio-cpp.md](audio/audio-cpp.md) §4; [image/stable-diffusion-cpp.md](image/stable-diffusion-cpp.md) §3
- [release.md](release.md), for ai-ctl's own release

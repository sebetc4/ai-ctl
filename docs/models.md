# Models

How a model gets behind the gateway, from nothing to its first answer: choose one the machine's card
holds, download it at a commit, check its files, declare it in the inventory, ask it an answer, then
measure the two budgets it declares, its VRAM and its RAM. ai-ctl neither downloads nor verifies a
model: every command here is run by hand. The machine's own setup is in [toolchain.md](toolchain.md)
and the [README](../README.md); each engine's settings are in its document
([llm/](llm/README.md), [audio/](audio/README.md), [image/](image/README.md)), how models share the
card in [gpu/llama-swap.md](gpu/llama-swap.md), and what the RAM's guard does with `ram_mib` in
[gpu/ram.md](gpu/ram.md).

The commands follow the llama.cpp example of the inventory `ai-ctl init` installs, Qwen3-4B, a chat
model a card of 8 GB holds. Another model takes the same lines with its own repository, files and
folder.

---

## 1. Choose a Model the Card Holds

**What the card has.** `ai-ctl status` gives it, with the gateway stopped too: in `GPU memory  14 of
24043 MiB in use`, the second number is the memory models can use, and the first what the desktop
holds of it. A model declares its peak, `vram_mib`; one that declares more than the card has is
refused by `doctor`, `gateway config` and `up`.

**The engine and the format.** A model is a file its engine reads, on a card its engine runs on:

| Use | Engine | Reads | Cards |
|---|---|---|---|
| Chat | llama.cpp | GGUF | RTX 20 to RTX 50 |
| Chat | Basalt | its own `.basalt` packs | RTX 50 alone |
| Search: a text turned into a vector | llama.cpp, on the CPU | GGUF | RTX 20 to RTX 50, of which it takes nothing |
| Speech to text | whisper.cpp | its ggml `.bin` files | RTX 20 to RTX 50 |
| Speech, both ways | audio.cpp | its own GGUF conversions, and the publisher's safetensors of some families ([audio/audio-cpp.md](audio/audio-cpp.md#5-models)) | RTX 20 to RTX 50 |
| Images and video | stable-diffusion.cpp | GGUF and safetensors | RTX 20 to RTX 50 |

**Its size.** A model served from the card holds its weights there, about the size of its files,
then a chat model's context, or an image model's largest image. An engine can also keep part of a
model in RAM, far slower: llama-server does so by itself when the card lacks room (§4), and
stable-diffusion.cpp on its `offload-to-cpu`. As an example, on an RTX 5090 Laptop with
llama.cpp v1.2.0: Qwen3-4B in Q8_0, a file of 4.0 GiB, takes 5618 MiB with a context of 8192 tokens,
and Qwen3-1.7B in Q8_0, 1.7 GiB, takes 5710 MiB with one of 32,768. Only the measure of §6 says
what a model takes on a given card.

**Its precision.** A quantization in 8 or 4 bits (`Q8_0`, `Q4_K_M`) runs on every card. Weights in
BF16 have ggml's fast path from the RTX 30 series on (`fast_bf16_hardware_available`, llama.cpp
v1.2.0): how such a model runs on an RTX 20 is not known.

**Its RAM.** A model also holds RAM, which it declares as `ram_mib`: a chat model its past
conversations, an image model its weights, which wait there between two steps. The guard starts a
model only when the RAM available holds it ([gpu/ram.md](gpu/ram.md)).

**Its source and its licence.** The repository is the model's publisher's, or one you decide to
trust by its name: a file can be tampered with (§3). Its licence is on the repository's page; two of
the inventory's examples, Voxtral and Qwen-Image 2.1 Turbo, allow no commercial use.

---

## 2. Download It at a Commit

`hf` is Hugging Face's command-line tool, installed as
[its guide](https://huggingface.co/docs/huggingface_hub/guides/cli) says. Each model has its
directory under the inventory's `models_dir`, by use in the examples: `llm/`, `stt/`, `tts/`,
`image/`.

```bash
REPO=unsloth/Qwen3-4B-GGUF
FILES=(Qwen3-4B-Q8_0.gguf)
DIR=~/models/llm/qwen3-4b
REV=22c9fc8a8c7700b76a1789366280a6a5a1ad1120   # the commit the inventory's example names
hf download "$REPO" "${FILES[@]}" --revision "$REV" --local-dir "$DIR"
```

For a model of your own, the commit is the one its repository is at, to write down:

```bash
REV=$(curl -sf "https://huggingface.co/api/models/$REPO" | jq -r .sha); echo "$REV"
```

A repository's `main` moves, a commit does not: the checks of §3 hold for the files of that commit,
and a later download at it gives the same files. The inventory keeps no commit; its examples write
each download's as a comment above the model, which is a good place for yours. A newer commit is
checked the same way before it replaces the files; those of a model that embeds are replaced between
`ai-ctl down` and `ai-ctl up`, its clients reading what the last `up` found
([gpu/llama-swap.md](gpu/llama-swap.md#what-each-model-can-do)). The checks of §3 read `REPO`, `FILES`, `DIR` and
`REV` as set here.

---

## 3. Check Its Files

Before the model's first use, since a model file can be tampered with.

**Each file is the one the Hub holds at that commit.** Its SHA-256 equals the Hub's: `sha256sum`
prints one line a file, `OK` in English:

```bash
curl -sf "https://huggingface.co/api/models/$REPO/revision/$REV?blobs=true" \
  | jq -r --args '.siblings[] | select(.lfs != null and (.rfilename | IN($ARGS.positional[])))
                  | "\(.lfs.sha256)  \(.rfilename)"' "${FILES[@]}" \
  | (cd "$DIR" && sha256sum -c -)
```

The Hub gives a SHA-256 for the files it keeps in LFS, the weights. A small file kept outside it,
such as a `config.json`, is checked by its git blob id:

```bash
curl -sf "https://huggingface.co/api/models/$REPO/revision/$REV?blobs=true" \
  | jq -r --args '.siblings[] | select(.lfs == null and (.rfilename | IN($ARGS.positional[])))
                  | "\(.blobId) \(.rfilename)"' "${FILES[@]}" \
  | while read -r id name; do
      [ "$(git hash-object "$DIR/$name")" = "$id" ] && echo "$name: OK" || echo "$name: DIFFERENT"
    done
```

A whisper model is also checked against the SHA-1 whisper.cpp's `models/README.md` gives at the
release built: `sha1sum "$DIR/ggml-large-v3-turbo.bin"`.

**A chat model's template is its publisher's.** A GGUF carries the chat template llama-server
applies to every request, `tokenizer.chat_template`. A poisoned template changes the answers or
inserts links while the weights stay untouched, so the hash of a repackaged file says nothing of it:
the template is read and compared with the base model's. The base model is named on the
repository's page; its template is its `chat_template.jinja`, or the `chat_template` of its
`tokenizer_config.json`. llama.cpp's own reader, `gguf-py`, comes with the clone
`ai-ctl build llama.cpp` keeps, and `uvx`, of the package `uv` (`sudo dnf install uv`), builds it and
runs it. For that, `uvx` fetches from PyPI the reader's build backend, `poetry-core`, and the
packages it asks for, `numpy`, `tqdm`, `pyyaml` and `requests`, with those they ask for in turn
(llama.cpp v1.2.0, `gguf-py/pyproject.toml`), each at the newest version PyPI serves that day,
under your own uv configuration: nothing pins them, and their code runs in your account
([security.md §7](security.md#models)).

```bash
BASE=Qwen/Qwen3-4B
uvx --from ~/.local/share/ai-ctl/sources/llama.cpp/gguf-py gguf-dump --no-tensors --json \
    "$DIR/${FILES[0]}" | jq -j '.metadata["tokenizer.chat_template"].value' > gguf.jinja
curl -sfL "https://huggingface.co/$BASE/raw/main/chat_template.jinja" -o base.jinja \
  || curl -sfL "https://huggingface.co/$BASE/raw/main/tokenizer_config.json" \
     | jq -j .chat_template > base.jinja
diff -u base.jinja gguf.jinja
```

No output: the templates are the same. Otherwise the difference is read, for what it could put into
a prompt:

```bash
# The text one template prints and the other does not: no output when none.
diff <(grep -oE "'[^']*'|\"[^\"]*\"" base.jinja | sort -u) \
     <(grep -oE "'[^']*'|\"[^\"]*\"" gguf.jinja | sort -u)
# A link, or a character outside ASCII: no output when none.
grep -n -i 'http' gguf.jinja; LC_ALL=C grep -nP '[^\x00-\x7F]' gguf.jinja
```

Then its logic: a condition on what a message says is how a poisoned template chooses its moment. A
difference is settled before the model serves: explained by a fix the file's publisher documents, or
admitted by name once read, with what it changes written beside the model's entry. The example is
one admitted so. Unsloth's file of Qwen3-4B carries Qwen's template rewritten, which Unsloth
documents nowhere: it prints no other text, and one difference was found in what it renders, a
reasoning made of blanks alone, before a tool call, losing its `<think>` block.

**A Basalt pack** carries its template in its `chat_template.jinja` section, read with the build's
own reader and compared the same way. A pack of Qwen4's chat protocol, which its metadata names as
`tokenizer.chat_protocol = qwen4`, has its prompts rendered by the encoder Basalt carries for it,
`serve/models/qwen4_encoding.py`, which is compared with the publisher's, and a pack with neither
a protocol nor a template by the template Basalt bundles, `serve/chat_template.jinja` (v0.11.0):

```bash
B=~/.local/share/ai-ctl/builds/basalt/current PACK="$DIR/${FILES[0]}"
"$B/python/bin/python3" -I -c 'import sys; sys.path[:0] = [sys.argv[1], sys.argv[1] + "/tools"]
from serve.engine.modelfile import tokenizer_files; from model_file import ModelFile
sys.stdout.buffer.write(tokenizer_files(ModelFile(sys.argv[2])).get("chat_template.jinja", b""))' \
    "$B" "$PACK" > pack.jinja
```

**The other engines** need no such check, but for some of audio.cpp's families:
stable-diffusion.cpp reads no chat template from a text encoder's GGUF and builds its prompts itself
(nothing in its `src/` or `examples/` at `master-1307-0a45f1e`); audio.cpp reads or carries one
for its families `granite_speech5`, `audio_flamingo`, `outetts`, `higgs_audio_tts` and `ace_step`
(v0.9.9), whose models take the same reading.

---

## 4. Declare It

A model is an entry of `~/.config/ai-ctl/inventory.toml`, on a backend, the engine's build. The
inventory's examples are entries to uncomment, with the budgets read on an RTX 5090 Laptop; an entry
of your own starts with a budget to measure:

```toml
[[backends]]
id = "llama-native"
kind = "llama-server"
source = { build = "llama.cpp" }

[[models]]
id = "qwen3-4b"                    # the `model` clients request
backend = "llama-native"
repo = "unsloth/Qwen3-4B-GGUF"
dir = "llm/qwen3-4b"               # under models_dir
ctx_size = 8192
vram_mib = 24043                   # until §6: the card's whole memory, so that it runs alone
ttl = 1800
files = { model = "Qwen3-4B-Q8_0.gguf" }

[models.flags]
cache-ram = 1024
fit = "off"                        # until §6: a load the card cannot hold then fails
```

- **`ctx_size`**, for a chat model, is the tokens one conversation holds, the model's own limit at
  the most: `gguf-dump` gives it as `<architecture>.context_length`. A longer context takes more of
  the card.
- **`vram_mib`** is required, but for a model that embeds, which declares an `[models.embedding]`
  table in its place and runs on the CPU. With the card's whole memory, as `ai-ctl status` gives it, the gateway
  runs the model alone, which the measure needs.
- **`ram_mib`** is left out until it is measured: the model then starts unchecked, which `doctor`
  warns of.
- **`cache-ram`**, for a llama-server model, bounds the past conversations it keeps in RAM, in MiB.
  llama-server keeps 8192 by default, which a machine of 16 GB does not have to give
  ([llm/llama-cpp.md](llm/llama-cpp.md#4-settings-not-to-miss)).
- **`fit = "off"`**, for a llama-server model, while it is measured. By default llama-server moves
  layers to the CPU when the card lacks room for the model and 1024 MiB beside it, with no line in
  its log (v1.2.0): the model answers, many times slower, and the budget read in §6 would be that of
  a model partly in RAM. With `fit = "off"`, such a load fails, and `ai-ctl logs` shows
  `cudaMalloc failed: out of memory`: lower `ctx_size`, or take a smaller file.

The [README](../README.md#the-inventory) gives every key and each kind's own. Then `doctor` checks
the entry and its files and names what is missing, the engine's build is made, once for an engine,
and the gateway restarts on the inventory:

```bash
ai-ctl doctor
ai-ctl build llama.cpp
ai-ctl down; ai-ctl up
```

---

## 5. Ask It a First Answer

The gateway loads a model at the first request that names it. The key goes to curl on its standard
input, so that no command line shows it:

```bash
key() { printf 'Authorization: Bearer %s\n' "$(cat ~/.local/state/ai-ctl/api-key)"; }

key | curl -s -H @- -H 'Content-Type: application/json' http://127.0.0.1:8080/v1/chat/completions \
  -d '{"model": "qwen3-4b", "messages": [{"role": "user", "content": "Say hello."}],
       "reasoning_effort": "none"}' | jq -r '.choices[0].message.content'
```

`reasoning_effort: "none"` asks a model that reasons for its answer alone. The requests of a speech,
an image or a search model are in the [README](../README.md#use-the-speech-image-and-search-models). `ai-ctl status`
then lists the model as `ready` with the GPU memory it holds; when the request fails, `ai-ctl logs`
says why the model did not start.

---

## 6. Measure Its VRAM and RAM

Both budgets are peaks, read while the model serves the largest request it is meant for: a chat
model with its context full, an image model making its largest image, a speech model on its longest
recording or text. A model that embeds has its RAM alone to read, on a text as long as its
`ctx_size`. They are read with nothing else on the card: no other model loaded, which the
budget of §4 ensures, and no program but the desktop.

**1. Start from a gateway that holds no model**, so that the readings take the load in:

```bash
ai-ctl down; ai-ctl up
```

**2. Start the RAM's reading**, in a second terminal. The guard runs each model's server in a
systemd scope of its own, and `ram_mib` is the anonymous and shared memory that scope holds at its
peak, `anon` and `shmem` of its `memory.stat` ([gpu/ram.md](gpu/ram.md#what-is-checked)). This
waits for the model's scope, prints each new peak, and ends when the model stops:

```bash
MODEL=qwen3-4b
until scope=$(systemctl --user list-units --type=scope --plain --no-legend "ai-ctl-$MODEL-*" \
                | cut -d' ' -f1) && [ -n "$scope" ]; do sleep 0.1; done
stat=/sys/fs/cgroup$(systemctl --user show --property=ControlGroup --value "$scope")/memory.stat
peak=0
while [ -e "$stat" ]; do
  now=$(awk '$1 == "anon" || $1 == "shmem" { sum += $2 } END { print int(sum / 1048576) }' "$stat")
  if [ "$now" -gt "$peak" ]; then peak=$now; echo "$peak MiB"; fi
  sleep 0.25
done
```

**3. Send the largest request.** For a chat model, `ai-ctl bench run` fills the context to its limit
and reads the card every 250 ms ([bench.md](bench.md)); the `run` line of its last table gives the
card's peak:

```bash
ai-ctl bench run qwen3-4b --scenario depth
```

```text
         peak memory  max temp  SM clock           power     slowed by   policy limit
  run    5640 MiB     61 °C     1185 MHz, min 495  94 ± 8 W  power 99%   1%
```

For another model, the card is read in a third terminal, started before the request, since a load
can peak above the request, and ended with Ctrl-C after the answer; its last line is the peak:

```bash
nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits -lms 100 \
  | awk '$1 > peak { peak = $1; print peak " MiB"; fflush() }'
```

A Basalt model that reads images peaks while it reads one at the end of a full conversation
([llm/basalt.md](llm/basalt.md#1-the-engine)).

**4. Take the other programs off the card's peak.** It counts every program on the card.
`ai-ctl status`, right after, says what the model holds of it:

```text
GPU memory  5640 of 24043 MiB in use, 5618 MiB by the gateway's models
```

The other programs hold 22 MiB here, so `vram_mib = 5640 - 22 = 5618`.

**5. Add a chat model's past conversations to the RAM's peak.** It keeps them in RAM, and one
request does not fill them:

- **On llama-server**, add `cache-ram`, 8192 when the entry sets none: llama-server saves
  conversations up to that size, makes room before each save and skips a conversation larger than
  it (`server_prompt_cache::alloc`, llama.cpp v1.2.0). The sum is a little short: on an RTX 5090
  Laptop, Qwen3-4B holds 342 MiB with its context full and its `cache-ram` is 1024, where
  conversations that filled the cache took it to 1372, which it declares.
- **On Basalt**, give it conversations that fill its context, each new, until two in a row add less
  than 64 MiB.

**6. Write both** in the model's entry, where `fit = "off"` may stay or go, then `ai-ctl down` and
`ai-ctl up`. `doctor` no longer
warns, models whose budgets fit together in the card may run together
([gpu/llama-swap.md](gpu/llama-swap.md#how-the-gpu-is-shared)), and `ai-ctl status` shows what the
model holds of the RAM it declares. A budget holds for the entry as it was measured: a change of its
context, of a flag that moves memory, such as `cache-ram` or the KV's type, or of its engine's build
is measured again.

---

## Sources

- [Hugging Face Hub — the `hf` command-line tool](https://huggingface.co/docs/huggingface_hub/guides/cli)
- [llama.cpp — `gguf-dump`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/gguf-py/gguf/scripts/gguf_dump.py), [what it is built with and asks for, `gguf-py/pyproject.toml`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/gguf-py/pyproject.toml), [the prompt cache, `tools/server/server-slot-sched.cpp`](https://github.com/ggml-org/llama.cpp/blob/v1.2.0/tools/server/server-slot-sched.cpp)
- [Basalt — a pack's chat protocol and template, its guide of Qwen4-35B-A3B](https://github.com/jesdga95/basalt/blob/v0.11.0/docs/models/qwen4-35b-a3b.md), at v0.11.0
- [Pillar Security — LLM backdoors at the inference level: poisoned templates](https://www.pillar.security/blog/llm-backdoors-at-the-inference-level-the-threat-of-poisoned-templates), [chat template backdoors across 18 models and 4 engines](https://www.pillar.security/blog/from-discovery-to-large-scale-validation-chat-template-backdoors-across-18-models-and-4-engines), [arXiv 2602.04653](https://arxiv.org/pdf/2602.04653v3)
- [whisper.cpp — the models and their SHA-1](https://github.com/ggml-org/whisper.cpp/blob/v1.9.6/models/README.md)

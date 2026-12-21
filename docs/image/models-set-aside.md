# Image and Video Models Set Aside

The image and video models measured on this machine that the gateway does not serve: six image
models served from 0.4.0 to 0.4.1, Ideogram 4.6 dev, benched and never served, and MiniMax-H3
FL2VA, a video model of the first pass. For each one: its files and their source, its entry, the
build it needs, its speed, memory and limits here, and what the bench of the roadmap
`image-video-models` gave it, so that serving one again starts from its measures. Qwen-Image 2.1
and Fibo 2.0 Dev, set aside with them, are in [first-three-models.md](first-three-models.md); the
models served and why these were set aside, in [models.md](models.md); what stable-diffusion.cpp
meets with each model, served or not, in
[stable-diffusion-cpp.md §5](stable-diffusion-cpp.md#5-what-each-model-meets).

## 1. The Models

The image models' notes are the user's, 1 to 5, given blind in the roadmap's phase 3: the first pass
on 11 cases from a prompt, on 2026-12-19, and the final pass on 26, on 2026-12-19 and 2026-12-20, for
the models the first pass let through; and, for those that take an image, the 23 cases from an image of the first
pass, the final pass for Ideogram 4.6 dev. The video model's rank is the user's, 1 the best of four,
on four 5 s clips seen blind on 2026-12-07.

| Model, `id` | Takes | From a prompt | From an image | Set aside for |
|---|---|---|---|---|
| MiniMax-H3-Image, `minimax-h3-image` | text, up to 16 images | 2.82, then 3.12 of 26, seventh of 12 | 3.04; edits 3.67 | 32 to 34 GiB of RAM |
| P-H3-Image, `p-h3-image` | text, up to 8 images | 2.91, then 3.00 of 26, eleventh of 12 | 2.96 | 31 to 33 GiB of RAM |
| Ideogram 4.6 dev, `ideogram-4.6-dev` | text, images | 2.27, then 3.00 of 26, tenth of 12 | 3.65 over the final 23, level with FLUX.3 Image Klein; references 4.12 | a stable-diffusion.cpp of `master-1218` or later, on which no other model was measured |
| Anima Turbo, `anima-turbo` | text | 1.73, then 2.38 of 26, last of 12 | — | the lowest note of the final pass, on illustration too |
| Z-Image L2P, `z-image-l2p` | text | 2.64 | — | the first pass |
| Iris-3B Turbo, `iris-3b-turbo` | text | 2.09 | — | the first pass |
| HiDream-O1-Image Dev, `hidream-o1-image-dev` | text | 1.45, nine notes of 1 in 11 | — | the first pass |
| MiniMax-H3 FL2VA | text, a first or last frame | — | — | its distillation, HyperFlow H3 Flash FL2VA, served: rank 1.75 at 74 s a clip, against 2.5 at 280 s |

Each was measured at stable-diffusion.cpp `master-1203-da1c031`, but Ideogram 4.6 dev, at
`master-1257-9496c7b`. The release builds `master-1278-f5917dd`
([stable-diffusion-cpp.md §1](stable-diffusion-cpp.md#1-build)), on which none of them is measured.

## 2. Files and Entries

Each model's files, at the commits read on 2026-12-05, Ideogram 4.6 dev's on 2026-12-18, each
checked before its first use as [stack.md §5](../stack.md#where-models-come-from) says: each LFS
file's SHA-256 equal to the Hub's at the commit, each small file's git blob SHA-1 to its `oid`.
Files a served model holds are hard-linked from its folder, as
[models.md §3](models.md#3-downloads) downloads them; `SDCLI` is the `sd-cli` of stable-diffusion.cpp
built from its sources, ai-ctl installing `sd-server` alone.

- **MiniMax-H3-Image**, 35 GiB: Unsloth's Q4_K_M of the pruned transformer, MiniMax's VAE, and the
  Q4_K_M of MiniMax-H3's Qwen3-VL-32B encoder that HyperFlow H3 Flash loads. Its Q8_0, like
  P-H3-Image in bf16, fits only with part of its weights kept in VRAM: neither is tried.
- **P-H3-Image**, 76 GiB: Pruna's INT8 ConvRot transformer and text encoder, and its VAE in bf16,
  from the repository Pruna publishes for ComfyUI.
- **Ideogram 4.6 dev**, 18 GiB: its publisher's INT8 ConvRot transformer, one file of 9.59 GB, the
  one stable-diffusion.cpp's recipe for it names, with Ideogram 4's encoder and VAE. Its bf16 transformer is
  18.6 GB, its fp8 9.3 GB in two shards; `leejet/Ideogram-4.6-dev-GGUF` comes after them.
- **Anima Turbo**, 5.3 GiB: circlestone-labs' three files for ComfyUI, its transformer, its
  Qwen3-0.6B encoder and Qwen-Image's VAE.
- **Z-Image L2P**, 38 GiB: the merged weights of `zhen-nan/L2P`, converted here to BF16, with Z-Image
  Turbo's Qwen3-4B encoder. Over pixels, it has no VAE.
- **Iris-3B Turbo**, 9.6 GiB: its publisher's turbo weights, over pixels with no VAE, and the
  Q8_0 of Qwen3-VL-4B-Instruct that LingBot-Video loads.
- **HiDream-O1-Image Dev**, 42 GiB: its publisher's eight shards, one transformer over pixels and
  text, converted here to Q8_0 as one file.
- **MiniMax-H3 FL2VA**, 18.8 GB of its own: leejet's Q4_K_M of the transformer, with HyperFlow H3
  Flash's encoder and VAE.

```bash
I="$MODELS_DIR/image" V="$MODELS_DIR/video"
hf download unsloth/MiniMax-H3-Image-GGUF \
  minimax_h3_image_pruned-Q4_K_M.gguf \
  --revision 0d25c7349e007529691bbc0f4426b579fce7de01 \
  --local-dir "$I/minimax-h3-image"
hf download MiniMaxAI/MiniMax-H3-Image \
  vae/config.json \
  vae/diffusion_pytorch_model.safetensors \
  --revision 8ced60068623def5b74b4d10558117cb61d6482d \
  --local-dir "$I/minimax-h3-image"
ln "$V/hyperflow-h3-flash/qwen3vl_32b_minimax_h3-Q4_K_M.gguf" "$I/minimax-h3-image/"
hf download PrunaAI/P-Image-OSS-Comfy \
  diffusion_models/p-h3-image_int8_convrot.safetensors \
  text_encoders/p-h3-image_text_encoder_int8_convrot.safetensors \
  vae/p-h3-image_vae_bf16.safetensors \
  --revision 177745a635feb2f0adf3db3693297cb63fea3dda \
  --local-dir "$I/p-h3-image"
hf download ideogram-ai/Ideogram-4.6-dev-Comfy \
  diffusion_models/ideogram_4.6_int8_convrot.safetensors \
  --revision d93b2476272e07ca999f8931ed950b7d8691c2ac \
  --local-dir "$I/ideogram-4.6-dev"
mkdir -p "$I/ideogram-4.6-dev/vae"
ln "$I/ideogram-4/Qwen3VL-8B-Instruct-Q8_0.gguf" "$I/ideogram-4.6-dev/"
ln "$I/ideogram-4/vae/diffusion_pytorch_model.safetensors" "$I/ideogram-4.6-dev/vae/"
hf download circlestone-labs/Anima \
  split_files/diffusion_models/anima-turbo-v1.2b.safetensors \
  split_files/text_encoders/qwen_3_06b_base.safetensors \
  split_files/vae/qwen_image_vae.safetensors \
  --revision 1bb9a04f43992ebb2ad28bcdb79bf14fc6ddf101 \
  --local-dir "$I/anima"
hf download zhen-nan/L2P \
  model-1k-merge.safetensors \
  --revision df14648875b75b880a639ba715e9b3ea2aaf2b4f \
  --local-dir "$I/z-image-l2p"
ln "$I/z-image-turbo/Qwen3-4B-Q8_0.gguf" "$I/z-image-l2p/"
"$SDCLI" -M convert --diffusion-model "$I/z-image-l2p/model-1k-merge.safetensors" \
  -o "$I/z-image-l2p/z-image-l2p-BF16.gguf" --type bf16
hf download speridlabs/iris-3b \
  turbo/config.yaml \
  turbo/distill.yaml \
  turbo/model.safetensors \
  --revision adc05b909fb05d4276d26aae5a52b36406b2ef26 \
  --local-dir "$I/iris-3b"
ln "$V/lingbot-video-dense/Qwen3VL-4B-Instruct-Q8_0.gguf" "$I/iris-3b/"
hf download HiDream-ai/HiDream-O1-Image-Dev \
  chat_template.json \
  config.json \
  generation_config.json \
  merges.txt \
  model-00001-of-00008.safetensors \
  model-00002-of-00008.safetensors \
  model-00003-of-00008.safetensors \
  model-00004-of-00008.safetensors \
  model-00005-of-00008.safetensors \
  model-00006-of-00008.safetensors \
  model-00007-of-00008.safetensors \
  model-00008-of-00008.safetensors \
  model.safetensors.index.json \
  tokenizer.json \
  tokenizer_config.json \
  vocab.json \
  --revision c0bada0e15c54a9f96a6d1ecc35575b32bc21544 \
  --local-dir "$I/hidream-o1-image-dev"
# A folder converted is written beside it, then moved in: sd-cli refuses a source folder that
# changes.
"$SDCLI" -M convert -m "$I/hidream-o1-image-dev" -o "$I/hidream-o1-image-dev-Q8_0.gguf" \
  --type q8_0 && mv "$I/hidream-o1-image-dev-Q8_0.gguf" "$I/hidream-o1-image-dev/"
hf download leejet/MiniMax-H3-GGUF \
  minimax_h3_fl2va-Q4_K_M.gguf \
  --revision eee1dd2f05b755b28bd1b785925cbfeebfcba9d9 \
  --local-dir "$V/minimax-h3"
mkdir -p "$V/minimax-h3/vae"
ln "$V/hyperflow-h3-flash/qwen3vl_32b_minimax_h3-Q4_K_M.gguf" "$V/minimax-h3/"
ln "$V/hyperflow-h3-flash/vae/minimax_h3_video_vae_fp16.safetensors" "$V/minimax-h3/vae/"
```

Ideogram 4.6 dev's transformer was checked on 2026-12-18: 9,588,217,306 bytes, its SHA-256
`065b12b2…42d5af` equal to the Hub's at `d93b2476`.

The image models' entries, as 0.4.1 shipped them, Ideogram 4.6 dev's as this machine served it for
its bench. Each budget is the highest VRAM peak its requests reached, by the rule of
[models.md](models.md#2026-12-07--a-models-budget-is-the-highest-peak-its-requests-reached-a-failed-ones-included):

```toml
[[models]]
id = "minimax-h3-image"
backend = "sd-native"
dir = "image/minimax-h3-image"
vram_mib = 22821
ttl = 1800
[models.files]
diffusion-model = "minimax_h3_image_pruned-Q4_K_M.gguf"
vae = "vae/diffusion_pytorch_model.safetensors"
llm = "qwen3vl_32b_minimax_h3-Q4_K_M.gguf"
[models.flags]
offload-to-cpu = true
diffusion-fa = true
cfg-scale = 1.0
steps = 6
sampling-method = "euler"
sigmas = "minimax-h3-image"
rng = "cpu"

[[models]]
id = "p-h3-image"
backend = "sd-native"
dir = "image/p-h3-image"
vram_mib = 23565
ttl = 1800
[models.files]
diffusion-model = "diffusion_models/p-h3-image_int8_convrot.safetensors"
llm = "text_encoders/p-h3-image_text_encoder_int8_convrot.safetensors"
vae = "vae/p-h3-image_vae_bf16.safetensors"
[models.flags]
offload-to-cpu = true
cfg-scale = 1.0
steps = 8
sampling-method = "euler"
sigmas = "p-h3-image"
rng = "cpu"

# 12 steps without guidance, its publisher's preset V4_6_TURBO_12, whose logit-normal schedule
# stable-diffusion.cpp sets for it.
[[models]]
id = "ideogram-4.6-dev"
backend = "sd-native"
dir = "image/ideogram-4.6-dev"
vram_mib = 13077
ttl = 1800
[models.files]
diffusion-model = "diffusion_models/ideogram_4.6_int8_convrot.safetensors"
vae = "vae/diffusion_pytorch_model.safetensors"
llm = "Qwen3VL-8B-Instruct-Q8_0.gguf"
[models.flags]
offload-to-cpu = true
cfg-scale = 1.0
steps = 12
sampling-method = "euler"

[[models]]
id = "anima-turbo"
backend = "sd-native"
dir = "image/anima"
image_input = false
vram_mib = 12093
ttl = 1800
[models.files]
diffusion-model = "split_files/diffusion_models/anima-turbo-v1.2b.safetensors"
llm = "split_files/text_encoders/qwen_3_06b_base.safetensors"
vae = "split_files/vae/qwen_image_vae.safetensors"
[models.flags]
offload-to-cpu = true
cfg-scale = 1.0
steps = 8
sampling-method = "euler"
scheduler = "simple"

[[models]]
id = "z-image-l2p"
backend = "sd-native"
dir = "image/z-image-l2p"
image_input = false
vram_mib = 23891
ttl = 1800
[models.files]
diffusion-model = "z-image-l2p-BF16.gguf"
llm = "Qwen3-4B-Q8_0.gguf"
[models.flags]
cfg-scale = 2.0
steps = 30
sampling-method = "euler"
scheduler = "simple"

# Its publisher's schedule of 4 steps.
[[models]]
id = "iris-3b-turbo"
backend = "sd-native"
dir = "image/iris-3b"
image_input = false
vram_mib = 23089
ttl = 1800
[models.files]
diffusion-model = "turbo/model.safetensors"
llm = "Qwen3VL-4B-Instruct-Q8_0.gguf"
[models.flags]
cfg-scale = 1.0
sampling-method = "euler"
sigmas = "1.0,0.938,0.833,0.625,0.0"

# Its publisher's grid of 28 steps.
[[models]]
id = "hidream-o1-image-dev"
backend = "sd-native"
dir = "image/hidream-o1-image-dev"
image_input = false
vram_mib = 13821
ttl = 1800
[models.files]
model = "hidream-o1-image-dev-Q8_0.gguf"
[models.flags]
cfg-scale = 1.0
sampling-method = "lcm"
sigmas = "0.999,0.987,0.974,0.96,0.945,0.929,0.913,0.895,0.877,0.857,0.836,0.814,0.79,0.764,0.737,0.707,0.675,0.64,0.602,0.56,0.515,0.464,0.409,0.347,0.278,0.199,0.11,0.008,0"
eta = 7.5
extra-sample-args = "noise_scale_start=7.5,noise_scale_end=7.5,noise_clip_std=2.5"
```

MiniMax-H3 FL2VA had no entry in ai-ctl's inventory: the first pass served it from a gateway of its
own, by these options of `sd-server`, at 24 fps on the `17n + 5` grid of frames:
`--offload-to-cpu --max-ram 28 --diffusion-fa --cfg-scale 1.0 --steps 20 --sampling-method euler
--rng cpu --fps 24`, the three files given by `--diffusion-model`, `--vae` and `--llm`.

## 3. Measures

**The first pass's ladders**, run `20261206T182414Z` of phase 1 at `master-1203-da1c031`, each
model alone on the GPU: the load of a cold start, the median of five prompts at 1024×1024 and the
largest size served, each larger one ending the server by its memory:

| Model | Load | One image, 1024×1024 | Largest | VRAM peak | RAM peak |
|---|---|---|---|---|---|
| `minimax-h3-image` | 16.9 s | 5.2 s | 4096×4096 | 16769 MiB | 32.1 GiB |
| `p-h3-image` | 34.8 s | 6.2 s | 4096×4096 | 21435 MiB | 30.7 GiB |
| `anima-turbo` | 2.5 s | 3.8 s | 4096×4096 | 5289 MiB | 6.8 GiB |
| `z-image-l2p` | 6.2 s | 60.7 s | 2048×2048 | 17883 MiB | 2.5 GiB |
| `iris-3b-turbo` | 2.9 s | 2.6 s | 3072×3072 | 11477 MiB | 2.0 GiB |
| `hidream-o1-image-dev` | 6.7 s | 21.2 s, 8.4 s on its publisher's grid | 4096×4096 | 9265 MiB | 2.5 GiB |

**Through ai-ctl's gateway** on 2026-12-07, at the same build, every model unloaded first so that
each time carries its load: one prompt at 1024×1024, seed 42, and for the models that take an image
an edit at 2048×2048. MiniMax-H3-Image's time is the first pass's, its own not taken again: it held
more RAM than the machine left beside the desktop on 2026-12-09.

| Model | An image, its load included | VRAM peak | RAM | An edit at 2048×2048 |
|---|---|---|---|---|
| `minimax-h3-image` | 22.1 s | 16743 MiB | 32.1 GiB | 101.4 s, 22821 MiB |
| `p-h3-image` | 19.3 s | 21431 MiB | 30.7 GiB | 72.1 s, 23565 MiB |
| `anima-turbo` | 7.2 s | 4773 MiB | 6.8 GiB | — |
| `z-image-l2p` | 52.3 s | 17881 MiB | 2.5 GiB | — |
| `iris-3b-turbo` | 6.2 s | 11477 MiB | 1.8 GiB | — |
| `hidream-o1-image-dev` | 10.3 s | 9261 MiB | 2.5 GiB | — |

**The bench**, on the cases of the user's suite at each model's own size: the median of the
requests that did not load the model, its highest resident peak, and its files, a file two models
share counted for both. The first pass's 9:16 case ran at 1536×2720 on MiniMax-H3-Image and
P-H3-Image and at 1440×2560 on HiDream-O1-Image Dev, the others at about 1 MP. The final pass's 30
requests a model ran on 2026-12-19, at `master-1203-da1c031`, Ideogram 4.6 dev's at
`master-1257-9496c7b`:

| Model | First pass, one image | Final pass, warm | Cold | Its sizes | VRAM peak | RAM | Files |
|---|---|---|---|---|---|---|---|
| `minimax-h3-image` | 17 s | 16.5 s | 26.7 s | 4 MP | 17025 MiB | 32.3 GiB | 51.5 GiB |
| `p-h3-image` | 13 s | 12.4 s | 22.5 s | 4 MP | 22037 MiB | 30.8 GiB | 75.9 GiB |
| `ideogram-4.6-dev` | 14 s | 15.0 s | 22.3 s | 1 to 2 MP | 11855 MiB | 18.8 GiB | 17.4 GiB |
| `anima-turbo` | 3 s | 2.9 s | 5.9 s | 1 MP | 5289 MiB | 6.8 GiB | 5.2 GiB |
| `z-image-l2p` | 47 s | — | — | — | — | 2.2 GiB | 37.7 GiB |
| `iris-3b-turbo` | 2 s | — | — | — | — | 2.0 GiB | 9.6 GiB |
| `hidream-o1-image-dev` | 32 s | — | — | — | — | 2.5 GiB | 41.9 GiB |

The first pass's edits, at the input's size of 1.1 to 2.8 MP: MiniMax-H3-Image 42 s and 33.1 GiB of
RAM, P-H3-Image 28 s and 31.9 GiB, Ideogram 4.6 dev 36 s and 18.6 GiB. Ideogram 4.6 dev's highest
VRAM peak, 13077 MiB, its budget, came from two references at 1920×1424, on 2026-12-19.

**The notes by family**, the first pass's 23 cases from an image:

| Model | Edit | Reference | Treatment | The 23 | Notes of 1 |
|---|---|---|---|---|---|
| `minimax-h3-image` | 3.67 | 2.62 | 2.67 | 3.04 | 5 |
| `p-h3-image` | 3.33 | 2.88 | 2.50 | 2.96 | 6 |
| `ideogram-4.6-dev` | 2.78 | 3.50 | 3.17 | 3.13 | 6 |

In the final pass, on four models, Ideogram 4.6 dev took 3.33 on edits, 4.12 on references and
3.50 on treatments, 3.65 over the 23; it was first at placing a subject, 4.25, kept only part of a
text to change and painted an elephant's sky too bright to be real.

**MiniMax-H3 FL2VA**, the first pass at `master-1203-da1c031`: a cold load of 14.0 s; a 5 s clip at
832×480 and 20 steps in 280 to 303 s, 54 s a second of video; 10 s and 15 s at 4 steps in 180 and
321 s; 1280×736 in 243 s, its largest size, 1920×1088 ending its server
([stable-diffusion-cpp.md §5](stable-diffusion-cpp.md#5-what-each-model-meets)); 22495 MiB of VRAM
and 31.8 GiB of RAM at their peaks, under `--max-ram 28`. Ranked 3, 2, 3 and 2 on the still, the
orbit, the particles and the typography: close to HyperFlow H3 Flash in quality on the orbit and the
particles, the user found, HyperFlow's orbit wider.

## 4. Requests

From each publisher's code or card read on 2026-12-07, Ideogram 4.6 dev's on 2026-12-18:

- **Sizes.** MiniMax-H3-Image is made for 4 to 20 MP, best near 16. P-H3-Image runs at 8 MP,
  2912×2912, by default, its card warning that "At 1 MP the face is smooth and waxy". HiDream-O1-Image
  Dev runs at about 4 MP. Iris-3B Turbo was distilled at seven sizes of about 1 MP and cuts a prompt
  at 300 tokens. Ideogram 4.6 dev makes up to 4096×4096 in area, its listed sizes 1024×1024,
  1024×1536, 1024×1792 and 1920×1088, an edit answering at its first reference's size.
- **Prompts.** Plain prose, but for Ideogram 4.6 dev, which takes Ideogram 4's JSON caption.
  stable-diffusion.cpp reads `( )` and `[ ]` as attention weights for every family but MiniMax-H3's
  and Ideogram's: a client escapes literal ones for the others
  ([models.md §2](models.md#2-requests)).
- **Rewriters.** MiniMax's API expands every prompt by a hosted service; its open prompts for the
  same, which any language model can run, are in `MiniMaxAI/MiniMax-H3-Image-PE`. P-H3-Image's
  upsampler is a fine-tune of Qwen3.5-9B with no open instructions, its card giving rules for a
  prompt written by hand. Ideogram 4.6 dev writes its caption by a LoRA of its encoder, or by two open
  system prompts its hosted configurations send. The bench rewrote the three models' prompts on the
  gateway's language model, by these prompts and rules.
- **Images.** MiniMax-H3-Image takes up to 16 references and P-H3-Image up to 8, each named
  `<Picture N>` in the prompt, Ideogram 4.6 dev one or more, through `POST /v1/images/edits`. The four
  others are declared without image input: HiDream-O1-Image Dev's edit ignored the reference at
  `master-1203-da1c031`, with the entry's sampler as with Euler and its publisher's noise for
  editing, 8.

| Model | Card, on Hugging Face | Code |
|---|---|---|
| MiniMax-H3-Image | `MiniMaxAI/MiniMax-H3-Image` `8ced6006` | GitHub `MiniMax-AI/MiniMax-H3-Image` `40850901` |
| P-H3-Image | `PrunaAI/P-Image-OSS-Comfy` `177745a6`, `PrunaAI/P-Image-OSS` `e6030847` | diffusers `adfa56f2` |
| Ideogram 4.6 dev | `ideogram-ai/Ideogram-4.6-dev` `3293483f` | GitHub `ideogram-oss/ideogram4.6` `8d4685de` |
| Anima Turbo | `circlestone-labs/Anima` `1bb9a04f` | ComfyUI, its runtime, GitHub `comfyanonymous/ComfyUI` `237920dc` |
| Z-Image L2P | `zhen-nan/L2P` `df146488` | GitHub `TencentYoutuResearch/T2I-L2P` `fea0d8f9` |
| Iris-3B Turbo | `speridlabs/iris-3b` `adc05b90` | GitHub `speridlabs/iris-3b` `13fcf6a4` |
| HiDream-O1-Image Dev | `HiDream-ai/HiDream-O1-Image-Dev` `c0bada0e` | GitHub `HiDream-ai/HiDream-O1-Image` `2c2d29ff` |
| MiniMax-H3 FL2VA | `leejet/MiniMax-H3-GGUF` `eee1dd2f` | — |

diffusers is `huggingface/diffusers` on GitHub, read at its head of 2026-12-07.

## Sources

- Phases 1 to 3 of the `image-video-models` roadmap, whose reports record each download,
  conversion, run, reading and note, from 2026-12-05 to 2026-12-21.
- ai-ctl 0.4.1's `deploy/inventory.toml` and `docs/image/models.md`, for the entries and the
  measures of the six image models it served.
- Each model's repository at the commit §2 pins, through the Hugging Face API
  (`/api/models/<repo>` and `paths-info`); its publisher's code and card at the commits §4 gives.
- stable-diffusion.cpp at `master-1203-da1c031` and `master-1257-9496c7b`: each model's page under
  `docs/`, `docs/models/ideogram4.md`, and #2565, which adds Ideogram 4.6 dev in `master-1218`.

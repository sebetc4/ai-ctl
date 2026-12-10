# Image and Video Models

The image and video models the gateway serves through stable-diffusion.cpp's `sd-server`: each
one's files and their download, its costs, what a request asks of it, and why these models. How
`sd-server` builds, runs and answers, and what guards it, is in
[stable-diffusion-cpp.md](stable-diffusion-cpp.md); how the gateway shares the GPU among them, in
[gpu/llama-swap.md](../gpu/llama-swap.md).

## 1. The Models Served

The rule of [stack.md §5](../stack.md#where-models-come-from) applies: the publisher's files when
stable-diffusion.cpp reads their format, failing that the project's own conversions (`leejet/…`)
or a file converted here by sd.cpp's own converter, an LLM text encoder as a GGUF from its
publisher or from Unsloth, and a third party's file only where it names it. Each model is several
files in one directory, its text encoder and VAE included, a file two models share hard-linked
into both.

The inventory serves 19 models: 16 make images, three make videos, every model phase 1 of the
roadmap `image-video-models` kept (Decisions). Each
runs alone but three, whose budgets leave room in the gateway's pool of 23019 MiB for a speech
model: Anima Turbo and HiDream-O1-Image Dev for a whisper model or most text-to-speech models,
Z-Image Turbo for a whisper model alone. Each budget is the highest VRAM
peak its requests reached at `master-1203-da1c031`, a request refused or failed included: phase
1's ladders up to 4096×4096 or a 15 s clip, and an edit at 2048×2048 for the models that take an
image. Nothing is measured above 2048×2048 since 2026-12-07 (Decisions): the budgets taken at
4096×4096 stay, as ceilings.

The image models, by the user's mean rank on four of phase 1's prompts at 1024×1024, seen blind on
2026-12-06, 1 the best of 16. The time is the median of five prompts at 1024×1024, the RAM the
server's resident peak, both from phase 1 at `master-1203-da1c031`; FLUX.3 Image Klein, ERNIE-Image
Turbo and Krea 2 Turbo have since moved to a higher precision (Decisions), their RAM that of
2026-12-07, ERNIE-Image Turbo's on the tensors of the encoder it has served since 2026-12-09,
their time not taken again; HiDream-O1-Image Dev's time is that of its publisher's
grid, one prompt warm through the gateway on 2026-12-07, its 21.2 s in phase 1 having been
measured on another. A rank marked * was given before the entry's grid or encoder was brought to
its publisher's, on 2026-12-07, ERNIE-Image Turbo's encoder on 2026-12-09:

| Model, `id` | Takes | Steps, guidance | One image | VRAM budget | RAM | Rank |
|---|---|---|---|---|---|---|
| HiDream-O1-Image Dev, `hidream-o1-image-dev` | text | 28, none | 8.4 s | 13821 MiB | 2.5 GiB | 4.0 * |
| MOSS-Image SFT, `moss-image-sft` | text | 50, 3.0 | 87.1 s | 21815 MiB | 15.3 GiB | 4.0 |
| Qwen-Image 2.1 Turbo, `qwen-image-2.1-turbo` | text, images | 8, none | 8.6 s | 23495 MiB | 16.7 GiB | 5.25 * |
| SenseNova U1.5, `sensenova-u1.5` | text | 50, 4.0 | 25.8 s | 21269 MiB | 2.4 GiB | 5.5 |
| FLUX.3 Image Klein, `flux-3-image-klein` | text, images | 16, none | 9.7 s | 22745 MiB | 19.6 GiB | 6.0 |
| ERNIE-Image Turbo, `ernie-image-turbo` | text | 8, none | 9.6 s | 23519 MiB | 23.1 GiB | 6.5 * |
| Iris-3B Turbo, `iris-3b-turbo` | text | 4, none | 2.6 s | 23089 MiB | 2.0 GiB | 7.25 |
| MiniMax-H3-Image, `minimax-h3-image` | text, images | 6, none | 5.2 s | 22821 MiB | 32.1 GiB | 8.33 |
| Krea 2 Turbo, `krea-2-turbo` | text | 8, none | 11.9 s | 23937 MiB | 21.9 GiB | 8.75 |
| P-H3-Image, `p-h3-image` | text, images | 8, none | 6.2 s | 23565 MiB | 30.7 GiB | 9.0 |
| Fibo 2.0 Dev, `fibo-2.0-dev` | text, images | 50, 5.0 | 109.4 s | 23499 MiB | 21.5 GiB | 10.0 |
| Z-Image L2P, `z-image-l2p` | text | 30, 2.0 | 60.7 s | 23891 MiB | 2.5 GiB | 10.0 * |
| Z-Image Turbo, `z-image-turbo` | text | 8, none | 6.6 s | 19031 MiB | 11.4 GiB | 10.0 * |
| Anima Turbo, `anima-turbo` | text | 8, none | 3.8 s | 12093 MiB | 6.8 GiB | 10.75 * |
| Qwen-Image 2.1, `qwen-image-2.1` | text, images | 40, none | 35 to 48 s | 23273 MiB | 17.8 GiB | — |
| Ideogram 4, `ideogram-4` | text | 48, 7.0 | 76 to 93 s | 23119 MiB | 26.4 GiB | — |

Qwen-Image 2.1 and Ideogram 4 ranked 15.0 and 15.75 on settings since replaced: Qwen-Image 2.1's
guidance of 6.0, from sd.cpp's `docs/qwen_image_2.1.md`, made the images near black, and Ideogram
4 ran a preset other than its publisher's; their times are those of the settings above, on the
same prompts.

The video models, ranked by the user on four 5 s clips at 832×480, 24 fps, seen blind on
2026-12-07, 1 the best of 4:

| Model, `id` | Takes | Steps, guidance | A 5 s clip | VRAM budget | RAM | Rank |
|---|---|---|---|---|---|---|
| HyperFlow H3 Flash FL2VA, `hyperflow-h3-flash-fl2va` | text, a first or last frame | 6, none | 74 to 82 s | 23799 MiB | 31.7 GiB | 1.75 |
| LTX-2.5 distilled, `ltx-2.5-distilled` | text, a first frame | 8, none | 22 to 86 s | 23513 MiB | 33.3 GiB | 2.75 |
| LingBot-Video Dense, `lingbot-video-dense` | text, a still | 40, 3.0 | 776 to 779 s | 21253 MiB | 9.1 GiB | 3.0 |

- LTX-2.5 loses the prompt from about 25 frames on: at 5 s, two briefs of three gave a man
  talking. sd.cpp's issue #2220, open since 2026-10-25, describes it where Lightricks' pipeline
  follows the prompt on the same grid.
- LingBot-Video's clips show double images and colour fringes at 40 steps: a sampling gone
  wrong, its cause not found.

Each model answered through ai-ctl's gateway on 2026-12-07, on the `sd-server` ai-ctl built of
`master-1203-da1c031`, every model unloaded first, so that each time carries the model's load:
phase 1's second prompt at 1024×1024, seed 42; for the models that take an image, the edit on a
fox at 2048×2048 of [first-three-models.md §2](first-three-models.md#2-measures); a 5 s clip at
832×480. The images of Fibo 2.0 Dev, Qwen-Image 2.1 and HiDream-O1-Image Dev were taken again
that evening, and those of Qwen-Image 2.1 Turbo, Ideogram 4 and ERNIE-Image Turbo, on its new
encoder, on 2026-12-09, the same way: the
first ones, made one after the other at 15:14 to 15:22 UTC on 2026-12-07, took twice phase 1's
time. MiniMax-H3-Image's time, marked *, is phase 1's load and sampling on the same build, its
own not taken again: as shipped, the model holds 32 GiB of RAM, more than the machine left beside
the desktop on 2026-12-09.

| Model | An image, its load included | VRAM peak | RAM | An edit at 2048×2048 |
|---|---|---|---|---|
| `flux-3-image-klein` | 26.3 s | 10541 MiB | 19.3 GiB | 79.8 s, 14695 MiB |
| `qwen-image-2.1` | 37.2 s | 8751 MiB | 17.8 GiB | 317.5 s, 23273 MiB |
| `fibo-2.0-dev` | 124.6 s | 17615 MiB | 21.3 GiB | at 2016×2016 and 4 steps, 184.3 s, 23475 MiB |
| `minimax-h3-image` | 22.1 s * | 16743 MiB | 32.1 GiB | 101.4 s, 22821 MiB |
| `qwen-image-2.1-turbo` | 15.0 s | 8707 MiB | 17.8 GiB | 85.3 s, 23235 MiB |
| `krea-2-turbo` | 19.4 s | 14813 MiB | 21.7 GiB | — |
| `ideogram-4` | 77.6 s | 19105 MiB | 26.1 GiB | — |
| `z-image-turbo` | 11.3 s | 7381 MiB | 11.4 GiB | — |
| `ernie-image-turbo` | 23.3 s | 16909 MiB | 22.7 GiB | — |
| `hidream-o1-image-dev` | 10.3 s | 9261 MiB | 2.5 GiB | — |
| `p-h3-image` | 19.3 s | 21431 MiB | 30.7 GiB | 72.1 s, 23565 MiB |
| `moss-image-sft` | 92.4 s | 10859 MiB | 15.3 GiB | — |
| `iris-3b-turbo` | 6.2 s | 11477 MiB | 1.8 GiB | — |
| `sensenova-u1.5` | 29.8 s | 18169 MiB | 2.5 GiB | — |
| `z-image-l2p` | 52.3 s | 17881 MiB | 2.5 GiB | — |
| `anima-turbo` | 7.2 s | 4773 MiB | 6.8 GiB | — |

| Model | A 5 s clip, its load included | VRAM peak | RAM |
|---|---|---|---|
| `hyperflow-h3-flash-fl2va`, 124 frames | 97.0 s | 18841 MiB | 31.1 GiB |
| `ltx-2.5-distilled`, 121 frames, ancestral Euler asked by the request | 41.7 s | 21649 MiB | 32.2 GiB |
| `lingbot-video-dense`, 121 frames | 812.5 s | 13313 MiB | 9.7 GiB |

Every request answered 200 and every image was clean. Each edit added the scarf and kept the scene.

## 2. Requests

From each publisher's code or card read on 2026-12-07, against which each entry's sampling was
checked, at the commits of the table that ends the section:

- **Sizes.** The largest size each model makes on this machine, by phase 1's ladder: 4096×4096,
  sd-server's limit, for thirteen image models; 3072×3072 for Iris-3B Turbo, 2048×2048 for
  Krea 2 Turbo and Z-Image L2P, a larger size ending their server; 1280×736 for HyperFlow H3
  Flash and LTX-2.5 and 1280×720 for LingBot-Video, 1920×1088 ending HyperFlow's and
  LingBot-Video's. Four publishers state sizes above the 1024×1024 the tables measure: MiniMax-H3-Image
  4 to 20 MP, best near 16; P-H3-Image 8 MP (2912×2912) by default, its card warning that "At
  1 MP the face is smooth and waxy"; HiDream-O1-Image Dev about 4 MP; SenseNova U1.5 from 512² to
  4096². Iris-3B Turbo was trained at seven sizes of about 1 MP and cuts a prompt at 300 tokens.
  Qwen-Image 2.1 Turbo's presets are of the 2048 class. HyperFlow H3 Flash was trained at
  1344×768 and takes 124 to 362 frames, `17n + 5`; LTX-2.5 takes `8n + 1` frames, LingBot-Video
  `4n + 1`.
- **Prompts.** Plain prose for every image model but two: Ideogram 4 takes its structured JSON
  caption, and Fibo 2.0 Dev a plain prompt or its JSON caption, its entry's negative prompt being
  Bria's for text-to-image, which an edit replaces by an empty one. LingBot-Video takes its JSON
  caption; HyperFlow H3 Flash two or three plain sentences on subject, action, camera and sound,
  or MiniMax's three-field caption, which of the two it favours not being known. Text to render
  goes in double quotes.
- **Parentheses.** sd.cpp reads `( )` and `[ ]` in a prompt as attention weights for every family
  but MiniMax-H3's: a client escapes literal ones, `\(`.
- **Rewriters.** FLUX.3 Image Klein, P-H3-Image, ERNIE-Image Turbo, Fibo 2.0 Dev and Qwen-Image
  2.1 Turbo each have a prompt rewriter their publisher runs before the model, which sd.cpp does
  not: a client that wants it runs it first. FLUX.3 Image Klein's card forbids a prompt not
  rewritten by it.
- **Images.** The six that take an image edit through `POST /v1/images/edits`. MiniMax-H3-Image
  takes up to 16 references and P-H3-Image up to 8, each named `<Picture N>` in the prompt; Fibo
  2.0 Dev's single reference is scaled to the output's size, and at `master-1203-da1c031` sd.cpp
  refuses it from 2048×2048 on, "Reference images exceed the 4096-token context": its edits stay
  at 2016×2016 or below. A video model takes a first frame as its job's `init_image`
  ([stable-diffusion-cpp.md §2](stable-diffusion-cpp.md#2-serving)), and
  LingBot-Video its still in `prompt_images`. HiDream-O1-Image Dev is declared without image
  input: at `master-1203-da1c031` its edit ignored the reference, with the entry's sampler as
  with Euler and an initial noise of 8, its publisher's for editing, whose image the user found
  beautiful but too sharp to look natural (2026-12-07).
- **What the entries leave as sd.cpp runs it.** FLUX.3 Image Klein's flow shift stays at 6.93, the
  weights' config, diffusers', ComfyUI's and sd.cpp's, where BFL's own code moved to 16.0 on
  2026-10-17. LTX-2.5 runs one stage of Euler, where Lightricks samples with
  ancestral Euler in two stages, the second at twice the size through its latent upscaler;
  neither, tried on 2026-12-07, brought the prompt back.

| Model | Card, on Hugging Face | Code |
|---|---|---|
| FLUX.3 Image Klein | `black-forest-labs/flux-3-image-klein` `33733762` | BFL's reference code, GitHub `black-forest-labs/flux-3-image-klein` `bfc8889a` |
| Qwen-Image 2.1 | `Qwen/Qwen-Image-2.1` `d26bb612` | GitHub `QwenLM/Qwen-Image-2.1` `ab96caa9`; diffusers `adfa56f2` |
| Fibo 2.0 Dev | `briaai/Fibo-2.0-dev` `72415bd0` | diffusers `adfa56f2`; GitHub `Bria-AI/vgl` `v0.10.0` |
| MiniMax-H3-Image | `MiniMaxAI/MiniMax-H3-Image` `8ced6006` | GitHub `MiniMax-AI/MiniMax-H3-Image` `40850901` |
| Qwen-Image 2.1 Turbo | `Qwen/Qwen-Image-2.1-Turbo` `fc13ba19` | GitHub `QwenLM/Qwen-Image-2.1` `ab96caa9`; diffusers `adfa56f2` |
| Krea 2 Turbo | `krea/Krea-2-Turbo` `98e0fe11` | GitHub `krea-ai/krea-2` `db3984fb`; diffusers `adfa56f2` |
| Ideogram 4 | `ideogram-ai/ideogram-4-fp8` `ee79a723` | — |
| Z-Image Turbo | `Tongyi-MAI/Z-Image-Turbo` `f332072a` | GitHub `Tongyi-MAI/Z-Image` `26f23eda`; diffusers `adfa56f2` |
| ERNIE-Image Turbo | `baidu/ERNIE-Image-Turbo` `bc68c81e` | GitHub `baidu/ERNIE-Image` `1f30f5bb` |
| HiDream-O1-Image Dev | `HiDream-ai/HiDream-O1-Image-Dev` `c0bada0e` | GitHub `HiDream-ai/HiDream-O1-Image` `2c2d29ff` |
| P-H3-Image | `PrunaAI/P-Image-OSS-Comfy` `177745a6`, `PrunaAI/P-Image-OSS` `e6030847` | diffusers `adfa56f2` |
| MOSS-Image SFT | `OpenMOSS-Team/MOSS-Image-SFT` `f972bd4b` | GitHub `OpenMOSS/MOSS-Image` `a8b4ca1e` |
| Iris-3B Turbo | `speridlabs/iris-3b` `adc05b90` | GitHub `speridlabs/iris-3b` `13fcf6a4` |
| SenseNova U1.5 | `sensenova/SenseNova-U1.5-8B-MoT` `4bc5fb9b` | GitHub `OpenSenseNova/SenseNova-U1` `79389c58` |
| Z-Image L2P | `zhen-nan/L2P` `df146488` | GitHub `TencentYoutuResearch/T2I-L2P` `fea0d8f9` |
| Anima Turbo | `circlestone-labs/Anima` `1bb9a04f` | ComfyUI, its runtime, GitHub `comfyanonymous/ComfyUI` `237920dc` |
| HyperFlow H3 Flash FL2VA | `VideoRebirthAI/hyperflow-h3-flash` `6834923e` | GitHub `Video-Rebirth/hyperflow-h3-flash` `dc67ea77` |
| LTX-2.5 distilled | `Lightricks/LTX-2.5` `69ecadd4` | GitHub `Lightricks/LTX-2` `c3a7efb1`; diffusers `adfa56f2` |
| LingBot-Video Dense | `robbyant/lingbot-video-dense-1.3b` `f9789a7d` | GitHub `Robbyant/lingbot-video` `dd5c231` |

diffusers is `huggingface/diffusers` on GitHub, read at its head of 2026-12-07.

## 3. Downloads

The 16 models added to the gateway's three, at the commits read on
2026-12-05, ERNIE-Image Turbo's text encoder at the one read on 2026-12-09, then the hard links
and the six conversions. `SDCLI` is the `sd-cli` of
stable-diffusion.cpp `master-1203-da1c031`, built from its sources: ai-ctl installs
`sd-server` alone. LTX-2.5's repository is gated, as FLUX.3 Image Klein's is.

```bash
hf download unsloth/MiniMax-H3-Image-GGUF \
  minimax_h3_image_pruned-Q4_K_M.gguf \
  --revision 0d25c7349e007529691bbc0f4426b579fce7de01 \
  --local-dir "$MODELS_DIR/image/minimax-h3-image"
hf download MiniMaxAI/MiniMax-H3-Image \
  vae/config.json \
  vae/diffusion_pytorch_model.safetensors \
  --revision 8ced60068623def5b74b4d10558117cb61d6482d \
  --local-dir "$MODELS_DIR/image/minimax-h3-image"
hf download unsloth/Qwen-Image-2.1-Turbo-GGUF \
  qwen-image-2.1-turbo-Q8_0.gguf \
  --revision bd53e520a64472adaff780da0b2f2d7eb1605e30 \
  --local-dir "$MODELS_DIR/image/qwen-image-2.1-turbo"
hf download krea/Krea-2-Turbo \
  turbo.safetensors \
  vae/config.json \
  vae/diffusion_pytorch_model.safetensors \
  --revision 98e0fe118d17c9e3547fbb2e25acdbae2cadf7c7 \
  --local-dir "$MODELS_DIR/image/krea-2-turbo"
hf download ideogram-ai/ideogram-4-fp8 \
  transformer/config.json \
  transformer/diffusion_pytorch_model.safetensors \
  transformer/diffusion_pytorch_model.safetensors.index.json \
  unconditional_transformer/config.json \
  unconditional_transformer/diffusion_pytorch_model.safetensors \
  unconditional_transformer/diffusion_pytorch_model.safetensors.index.json \
  --revision ee79a7237b519f1402ceacf952f30c8a31ec5073 \
  --local-dir "$MODELS_DIR/image/ideogram-4"
hf download Tongyi-MAI/Z-Image-Turbo \
  transformer/config.json \
  transformer/diffusion_pytorch_model-00001-of-00003.safetensors \
  transformer/diffusion_pytorch_model-00002-of-00003.safetensors \
  transformer/diffusion_pytorch_model-00003-of-00003.safetensors \
  transformer/diffusion_pytorch_model.safetensors.index.json \
  --revision f332072aa78be7aecdf3ee76d5c247082da564a6 \
  --local-dir "$MODELS_DIR/image/z-image-turbo"
hf download unsloth/Qwen3-4B-GGUF \
  Qwen3-4B-Q8_0.gguf \
  --revision 22c9fc8a8c7700b76a1789366280a6a5a1ad1120 \
  --local-dir "$MODELS_DIR/image/z-image-turbo"
hf download black-forest-labs/FLUX.1-schnell \
  ae.safetensors \
  --revision 169573f54945f633efbe126a40a5676b4228363c \
  --local-dir "$MODELS_DIR/image/z-image-turbo"
hf download unsloth/ERNIE-Image-Turbo-GGUF \
  ernie-image-turbo-BF16.gguf \
  --revision a38270280633a5d318a9f51c18ef95eefb07c423 \
  --local-dir "$MODELS_DIR/image/ernie-image-turbo"
hf download Aratako/Ministral-3-3B-Base-2512-TextOnly \
  model-00001-of-00002.safetensors \
  model-00002-of-00002.safetensors \
  model.safetensors.index.json \
  --revision 1b0907cf4deabde0ca752883d900a2bd4903db8c \
  --local-dir "$MODELS_DIR/image/ernie-image-turbo/Ministral-3-3B-Base-2512"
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
  --local-dir "$MODELS_DIR/image/hidream-o1-image-dev"
hf download PrunaAI/P-Image-OSS-Comfy \
  diffusion_models/p-h3-image_int8_convrot.safetensors \
  text_encoders/p-h3-image_text_encoder_int8_convrot.safetensors \
  vae/p-h3-image_vae_bf16.safetensors \
  --revision 177745a635feb2f0adf3db3693297cb63fea3dda \
  --local-dir "$MODELS_DIR/image/p-h3-image"
hf download OpenMOSS-Team/MOSS-Image-SFT \
  tokenizer/chat_template.jinja \
  tokenizer/tokenizer.json \
  tokenizer/tokenizer_config.json \
  transformer/config.json \
  transformer/diffusion_pytorch_model-00001-of-00003.safetensors \
  transformer/diffusion_pytorch_model-00002-of-00003.safetensors \
  transformer/diffusion_pytorch_model-00003-of-00003.safetensors \
  transformer/diffusion_pytorch_model.safetensors.index.json \
  vae/config.json \
  vae/diffusion_pytorch_model.safetensors \
  --revision f972bd4b4b9e3852133cc5da954d87bc32cd8fb9 \
  --local-dir "$MODELS_DIR/image/moss-image-sft"
hf download unsloth/Qwen3.5-9B-GGUF \
  Qwen3.5-9B-Q4_K_M.gguf \
  --revision 3885219b6810b007914f3a7950a8d1b469d598a5 \
  --local-dir "$MODELS_DIR/image/moss-image-sft"
hf download speridlabs/iris-3b \
  turbo/config.yaml \
  turbo/distill.yaml \
  turbo/model.safetensors \
  --revision adc05b909fb05d4276d26aae5a52b36406b2ef26 \
  --local-dir "$MODELS_DIR/image/iris-3b"
hf download sensenova/SenseNova-U1.5-8B-MoT \
  added_tokens.json \
  config.json \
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
  special_tokens_map.json \
  tokenizer_config.json \
  vocab.json \
  --revision 4bc5fb9bcaebd7d47985c65c1312fd83f674966f \
  --local-dir "$MODELS_DIR/image/sensenova-u1.5"
hf download zhen-nan/L2P \
  model-1k-merge.safetensors \
  --revision df14648875b75b880a639ba715e9b3ea2aaf2b4f \
  --local-dir "$MODELS_DIR/image/z-image-l2p"
hf download circlestone-labs/Anima \
  split_files/diffusion_models/anima-turbo-v1.2b.safetensors \
  split_files/text_encoders/qwen_3_06b_base.safetensors \
  split_files/vae/qwen_image_vae.safetensors \
  --revision 1bb9a04f43992ebb2ad28bcdb79bf14fc6ddf101 \
  --local-dir "$MODELS_DIR/image/anima"
hf download unsloth/MiniMax-H3-GGUF \
  qwen3vl_32b_minimax_h3-Q4_K_M.gguf \
  --revision babc040eff0084465460ead58fdb8ec44296f8dd \
  --local-dir "$MODELS_DIR/video/hyperflow-h3-flash"
hf download Comfy-Org/MiniMax-H3 \
  vae/minimax_h3_video_vae_fp16.safetensors \
  --revision 4b53a35191437de05370da548e59aeabe2a5a09a \
  --local-dir "$MODELS_DIR/video/hyperflow-h3-flash"
hf download Lightricks/LTX-2.5 \
  diffusion_models/ltx-2.5-22b-distilled-transformer-comfy-int8-convrot.safetensors \
  latent_upscale_models/ltx-2.5-latent-spatial-upscaler-x2-bf16-1.0.safetensors \
  text_encoders/gemma4-12b-with-proj-ltx-2.5-bf16.safetensors \
  vae/ltx-2.5-video-vae-conv-bf16.safetensors \
  --revision 69ecadd4932572caf956135d41cbcdbd697aa442 \
  --local-dir "$MODELS_DIR/video/ltx-2.5"
hf download VideoRebirthAI/hyperflow-h3-flash \
  fl2va_gguf/minimax_h3_fl2va_hyperflow_flash_14b-Q8_0.gguf \
  --revision 6834923e1a9ca4d15a2349a622b6677bea1404cb \
  --local-dir "$MODELS_DIR/video/hyperflow-h3-flash"
hf download robbyant/lingbot-video-dense-1.3b \
  transformer/config.json \
  transformer/diffusion_pytorch_model.safetensors \
  vae/config.json \
  vae/diffusion_pytorch_model.safetensors \
  --revision f9789a7d9b4772a47aba62d4eb5282ddefd1da21 \
  --local-dir "$MODELS_DIR/video/lingbot-video-dense"
# One file on disk for each encoder, VAE or projector two models share.
I="$MODELS_DIR/image" V="$MODELS_DIR/video"
ln "$I/flux-3-image-klein/Qwen3VL-4B-Instruct-F16.gguf" "$I/krea-2-turbo/"
for d in "$I/iris-3b" "$V/lingbot-video-dense"; do
  ln "$I/fibo-2.0-dev/Qwen3VL-4B-Instruct-Q8_0.gguf" "$d/"
done
ln "$I/fibo-2.0-dev/mmproj-Qwen3VL-4B-Instruct-F16.gguf" "$V/lingbot-video-dense/"
for d in "$I/qwen-image-2.1-turbo" "$I/ideogram-4"; do
  ln "$I/qwen-image-2.1/Qwen3VL-8B-Instruct-Q8_0.gguf" "$d/"
done
ln "$I/qwen-image-2.1/mmproj-Qwen3VL-8B-Instruct-F16.gguf" "$I/qwen-image-2.1-turbo/"
mkdir -p "$I/qwen-image-2.1-turbo/vae" "$I/ideogram-4/vae" "$I/ernie-image-turbo/vae"
ln "$I/qwen-image-2.1/vae/diffusion_pytorch_model.safetensors" "$I/qwen-image-2.1-turbo/vae/"
for d in "$I/ideogram-4" "$I/ernie-image-turbo"; do
  ln "$I/fibo-2.0-dev/vae/diffusion_pytorch_model.safetensors" "$d/vae/"
done
ln "$V/hyperflow-h3-flash/qwen3vl_32b_minimax_h3-Q4_K_M.gguf" "$I/minimax-h3-image/"
ln "$I/z-image-turbo/Qwen3-4B-Q8_0.gguf" "$I/z-image-l2p/"
# The six conversions, by sd-cli of the same release (ai-ctl installs sd-server alone). A folder
# converted is written beside it, then moved in: sd-cli refuses a source folder that changes.
"$SDCLI" -M convert --diffusion-model "$I/krea-2-turbo/turbo.safetensors" \
  -o "$I/krea-2-turbo/krea-2-turbo-Q8_0.gguf" --type q8_0
"$SDCLI" -M convert \
  --diffusion-model "$I/z-image-turbo/transformer/diffusion_pytorch_model.safetensors.index.json" \
  -o "$I/z-image-turbo/z-image-turbo-Q8_0.gguf" --type q8_0
"$SDCLI" -M convert --diffusion-model "$I/z-image-l2p/model-1k-merge.safetensors" \
  -o "$I/z-image-l2p/z-image-l2p-BF16.gguf" --type bf16
"$SDCLI" -M convert -m "$V/ltx-2.5/text_encoders/gemma4-12b-with-proj-ltx-2.5-bf16.safetensors" \
  -o "$V/ltx-2.5/text_encoders/gemma4-12b-with-proj-ltx-2.5-Q8_0.gguf" --type q8_0
for m in hidream-o1-image-dev sensenova-u1.5; do
  "$SDCLI" -M convert -m "$I/$m" -o "$I/$m-Q8_0.gguf" --type q8_0 && mv "$I/$m-Q8_0.gguf" "$I/$m/"
done
```

Every file was checked as [stack.md §5](../stack.md#where-models-come-from) says, on 2026-12-06:
each LFS file's SHA-256 equal to the Hub's at the commit above, each small file's git blob SHA-1
to its `oid`, 86 files and 369.8 GB with MiniMax-H3 FL2VA's, which is not served; `Qwen3-4B-Q8_0.gguf`
the same way on 2026-12-07, with `ernie-image-turbo-BF16.gguf` and `Qwen3VL-4B-Instruct-F16.gguf`,
and ERNIE-Image Turbo's three files of its text encoder on 2026-12-09.
No chat template to compare: sd.cpp reads none from a text
encoder's GGUF. The six conversions took 12 to 33 s each.

Two files are a third party's, as [stack.md §5](../stack.md#where-models-come-from) admits them.
HyperFlow H3 Flash's VAE is Comfy-Org's. ERNIE-Image Turbo's text encoder is
`Aratako/Ministral-3-3B-Base-2512-TextOnly`: Baidu's encoder, in `text_encoder/` of its
repository, is Mistral's Ministral-3-3B-Base-2512 unchanged, vision tower included, its tensors
named `language_model.model.…`, which sd.cpp does not load; Aratako's two shards hold its
language model alone under the names sd.cpp reads, `model.…`. Each of their 236 tensors was found
equal to Baidu's, by its type, its shape and the SHA-256 of its bytes, against
`text_encoder/model.safetensors` at `bc68c81e`, on 2026-12-09. The entry names the shards'
`model.safetensors.index.json`, which sd.cpp reads.

## 4. The First Three

Qwen-Image 2.1, FLUX.3 Image Klein and Fibo 2.0 Dev, served since 2026-10-30: their files, their
download and the measures that set their sampling, sizes and budgets are in
[first-three-models.md](first-three-models.md).

## Decisions

### 2026-12-10 — Every model phase 1 kept is served; a bench chooses the image models to keep, use the video models

Decided by the user in the roadmap `image-video-models`: on 2026-12-07, that the 16 image and three
video models phase 1 kept are each served, one more entry on the same backend, loaded alone when a
request names it (§1); on 2026-12-10, that the image models to keep, three to five, each for the
uses it serves best, are chosen by a bench in the roadmap's phase 3, the user judging them blind on
a suite of four families of use — an image from a prompt, an edit by an instruction, a generation
from references, an image's treatment —, while the video models stay chosen by their real use. It
will shape §1 and §3: the image models not kept then leave the inventory.

- Set aside: the choice among the image models by their real use, decided on 2026-12-07, a model
  served costing its disk alone while no request names it: making images is too rare a task for
  use to rank 16 models, each use judging one context, and their files hold 536 GiB. The studio's
  blind grading of the models on its own briefs, then a decision of the models to keep before
  their adoption, set aside on 2026-12-07, the calendar being tight. One model good at every use:
  the aim is to know which model serves which use.
- Facts: phase 1's short pass, 16 image models on five prompts and four video models on four
  briefs, ranked blind by the user on 2026-12-06 and 2026-12-07 (§1); the image models' files
  measured on 2026-12-10, 536 GiB.
- Revisit: when a video model is never asked for, or a newer model of a family replaces one.

### 2026-12-09 — ERNIE-Image Turbo is served on Baidu's text encoder, as Aratako repackages it

Decided by the user on 2026-12-09, in phase 2 of the roadmap `image-video-models`: ERNIE-Image
Turbo reads the text encoder its publisher ships, Mistral's Ministral-3-3B-Base-2512, in place of
Unsloth's GGUF of the Instruct model. How the file reaches a machine was the session's call the
same day, told to the user in the phase's report: Aratako's text-only repackaging, each tensor
checked equal to Baidu's. It shapes §1's RAM, §3's download and the third party's file §3 and
[stack.md §5](../stack.md#where-models-come-from) admit.

- Set aside: Unsloth's `Ministral-3-3B-Instruct-2512-Q8_0.gguf`, which the entry served until
  then, its image missing the laptop the prompt asked for. A script of ai-ctl writing Baidu's file
  again under the names sd.cpp reads, run on each machine: code and tests to carry for one file.
  A patch to sd.cpp's loader for the names `language_model.model.…`: a rebuild and a patch to
  carry at each release.
- Facts: on 2026-12-07, ERNIE-Image Turbo in BF16 on phase 1's second prompt at 1024×1024, seed
  42: on the Instruct GGUF 21.1 s, 16903 MiB and 19.7 GiB, no laptop; on Baidu's encoder written
  again under sd.cpp's names 23.1 s, 16909 MiB and 22.7 GiB, the laptop there; at 4096×4096 the
  latter held 23.1 GiB of RAM, against 20.1. On 2026-12-09 Aratako's 236 tensors were found equal
  to Baidu's, and the same request on them gave an image equal pixel for pixel to the rewritten
  file's, in 23.3 s at the same peaks.
- Revisit: when sd.cpp loads Baidu's file as published, which takes the third party out.

### 2026-12-07 — The measures end at 2048×2048, and three entries alone move to a higher precision

Decided by the user on 2026-12-07, in phase 2 of the roadmap `image-video-models`, after the
machine froze under a model in F16: no request above 2048×2048 is measured any more, and
ERNIE-Image Turbo, in BF16, FLUX.3 Image Klein and Krea 2 Turbo, on the F16 text encoder, alone
run a higher precision than phase 1 measured (§1, §3). The budgets phase 1 took at 4096×4096
stay, as ceilings.

- Set aside: Qwen-Image 2.1 and Qwen-Image 2.1 Turbo in F16 on the F16 encoder, the Turbo holding
  30.4 GiB of RAM at 1024×1024, which left the machine 7 GiB beside the desktop: it froze during
  that model's request at 4096×4096. Ideogram 4 on the F16 encoder, some 33 GiB by its files.
  MOSS-Image SFT, Fibo 2.0 Dev and LingBot-Video on an encoder of higher precision, not
  measured. MiniMax-H3-Image in Q8_0, P-H3-Image and HyperFlow H3 Flash in bf16, 40 to 51 GiB of
  files, which fit only with part of their weights kept in VRAM, not tried.
- Facts: the three entries kept answered their requests on 2026-12-07 with 20 to 22 GiB of RAM
  (§1); ERNIE-Image Turbo in BF16 made a 4096×4096 image in 211.3 s at 23345 MiB, FLUX.3 Image
  Klein on the F16 encoder in 142.5 s at 21851 MiB. The user's eye on the renders the same day:
  F16 adds a little detail, in the right direction, "très subtil".
- Revisit: MOSS-Image SFT's encoder, from Q4_K_M to BF16, the one change of precision that could
  show; a machine with more RAM.

### 2026-12-07 — A model's budget is the highest peak its requests reached, a failed one's included

The session's call in phase 2 of the roadmap `image-video-models`, told in its report: each
model's `vram_mib` is the highest VRAM peak of its measured requests, a request refused or failed
included (§1), since a request too large for a model takes the GPU before it fails, and the budget
is what keeps another model from running beside it.

- Set aside: the peak of the largest request served, which would let a speech model run beside
  Krea 2 Turbo, Iris-3B Turbo, Z-Image L2P or LingBot-Video while a larger request fills the GPU.
- Facts: every budget so taken already exceeded what any other model leaves, but Anima Turbo's,
  HiDream-O1-Image Dev's and Z-Image Turbo's, whose highest peaks leave room for a speech model.
- Revisit: when sd-server bounds a request's size or its memory itself.

## Sources

- Phases 1 and 2 of the `image-video-models` roadmap, whose reports record each download,
  conversion, run and reading.
- Each model's repository at the commit §3 pins, through the Hugging Face API
  (`/api/models/<repo>` and `paths-info`), read on 2026-10-20, 2026-10-29 and 2026-12-05 to
  2026-12-06; its publisher's code and card, read on 2026-12-07 at the commits §2 gives.
- stable-diffusion.cpp at `master-1203-da1c031`: each model's page under `docs/`, `docs/models/ltx2.md`;
  its issue #2220, read on 2026-12-07.

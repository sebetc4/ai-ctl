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

The inventory serves 11 models: eight make images, each kept for the uses a bench on this machine
gave it, and three make videos (Decisions). Each runs alone but Z-Image Turbo, whose budget leaves
room in the gateway's pool of 23019 MiB for a whisper model. Each budget is the highest VRAM
peak its requests reached at `master-1203-da1c031`, a request refused or failed included: ladders
up to 4096×4096 or a 15 s clip, and an edit at 2048×2048 for the models that take an
image. Nothing is measured above 2048×2048 since 2026-12-07 (Decisions): the budgets taken at
4096×4096 stay, as ceilings.

What each image model is for, by the user's notes of 2026-12-20, 1 to 5, given blind on 49 cases of
their own, 26 images from a prompt and 23 from an image, an edit, a reference or a treatment:

| Model, `id` | Take it for | What to know |
|---|---|---|
| MOSS-Image SFT, `moss-image-sft` | Portraits, 4.50, photographs and landscapes, 4.00; the default when the use is not clear, no note of 1 in 26 cases | A minute an image |
| Krea 2 Turbo, `krea-2-turbo` | Web visuals, 4.67, concept art and advertising and rich scenes, 4.50 | Misspells the text of a poster or a logo |
| SenseNova U1.5, `sensenova-u1.5` | Anime and comics, 4.50, concept art; 2.5 GiB of RAM, so beside heavy software | 100 s an image at 4 MP; weaker on posters and logos |
| Ideogram 4, `ideogram-4` | Posters, logos and any text, 4.25 | 27 GiB of RAM; three images of 52 were its own card "Image blocked by safety filter", on harmless prompts |
| ERNIE-Image Turbo, `ernie-image-turbo` | Game assets, 5.00, illustration, 4.00 | Weak on photographs |
| Z-Image Turbo, `z-image-turbo` | Drafts and trials of a prompt, 5 s an image | Uneven, two notes of 1 |
| Qwen-Image 2.1 Turbo, `qwen-image-2.1-turbo` | Every work from an image, 4.43 over the 23 cases with no note of 1: edits, references, a subject cut out on a real alpha channel, a restoration | Others do better from a prompt alone |
| FLUX.3 Image Klein, `flux-3-image-klein` | From an image too, 3.65, beside Qwen-Image 2.1 Turbo: it recolours an object and redraws a photograph in another style, and corrected a light the other missed | Two notes of 1, a scarf to add and a text to change |

Two to four cases a use order the models of a use loosely: the uses say where to start, and several
models asked the same prompt give a choice (Decisions). Their costs, the mean note over the cases
from a prompt, the time the median of the bench at the model's own size, up to 4 MP, and the median
of five prompts at 1024×1024; the RAM is the server's resident peak at 1024×1024:

| Model | Takes | Steps, guidance | Note | One image, its size | One image, 1024×1024 | VRAM budget | RAM |
|---|---|---|---|---|---|---|---|
| `moss-image-sft` | text | 50, 3.0 | 3.81 | 63 s, 1 MP | 87.1 s | 21815 MiB | 15.3 GiB |
| `krea-2-turbo` | text | 8, none | 3.54 | 27 s, 4 MP | 11.9 s | 23937 MiB | 21.9 GiB |
| `sensenova-u1.5` | text | 50, 4.0 | 3.38 | 100 s, 4 MP | 25.8 s | 21269 MiB | 2.4 GiB |
| `z-image-turbo` | text | 8, none | 3.19 | 5 s, 1 MP | 6.6 s | 19031 MiB | 11.4 GiB |
| `ideogram-4` | text | 48, 7.0 | 3.15 | 71 s, 1 MP | 76 to 93 s | 23119 MiB | 26.4 GiB |
| `qwen-image-2.1-turbo` | text, images | 8, none | 3.08 | 40 s, 4 MP; from an image 34 s | 8.6 s | 23495 MiB | 16.7 GiB |
| `ernie-image-turbo` | text | 8, none | 3.04 | 11 s, 1 MP | 9.6 s | 23519 MiB | 23.1 GiB |
| `flux-3-image-klein` | text, images | 16, none | — | from an image 45 s | 9.7 s | 22745 MiB | 19.6 GiB |

FLUX.3 Image Klein has no note from a prompt beside the others': a first pass of 11 cases, noted
apart, gave it 2.36, twelfth of 17. The four models whose publisher rewrites a prompt (§2) were
noted with that rewrite.

The video models, ranked by the user on four 5 s clips at 832×480, 24 fps, seen blind on
2026-12-07, 1 the best of 4:

| Model, `id` | Takes | Steps, guidance | A 5 s clip | VRAM budget | RAM | Rank |
|---|---|---|---|---|---|---|
| HyperFlow H3 Flash FL2VA, `hyperflow-h3-flash-fl2va` | text, a first or last frame | 6, none | 74 to 82 s | 23799 MiB | 31.7 GiB | 1.75 |
| LTX-2.5 distilled, `ltx-2.5-distilled` | text, a first frame | 8, none | 22 to 86 s | 23513 MiB | 33.3 GiB | 2.75 |
| LingBot-Video Dense, `lingbot-video-dense` | text, a still | 40, 3.0 | 776 to 779 s | 21253 MiB | 9.1 GiB | 3.0 |

- LTX-2.5 was ranked on `master-1203-da1c031`, which lost its prompt past about 25 frames: two
  briefs of three gave a man talking. `master-1278-f5917dd` follows both at 121 frames, probed on
  2026-12-21: #2594 fixed sd.cpp's issue #2220.
- LingBot-Video's clips show double images and colour fringes at 40 steps: a sampling gone
  wrong, its cause not found.

Each model answered through ai-ctl's gateway on 2026-12-07, on the `sd-server` ai-ctl built of
`master-1203-da1c031`, every model unloaded first, so that each time carries the model's load:
one prompt at 1024×1024, seed 42; for the models that take an image, the edit on a
fox at 2048×2048 of [first-three-models.md §2](first-three-models.md#2-measures); a 5 s clip at
832×480. The images of Qwen-Image 2.1 Turbo, Ideogram 4 and ERNIE-Image Turbo, on its new
encoder, were taken again on 2026-12-09, the same way: the first ones took twice the time of the
measures above.

| Model | An image, its load included | VRAM peak | RAM | An edit at 2048×2048 |
|---|---|---|---|---|
| `flux-3-image-klein` | 26.3 s | 10541 MiB | 19.3 GiB | 79.8 s, 14695 MiB |
| `qwen-image-2.1-turbo` | 15.0 s | 8707 MiB | 17.8 GiB | 85.3 s, 23235 MiB |
| `krea-2-turbo` | 19.4 s | 14813 MiB | 21.7 GiB | — |
| `ideogram-4` | 77.6 s | 19105 MiB | 26.1 GiB | — |
| `z-image-turbo` | 11.3 s | 7381 MiB | 11.4 GiB | — |
| `ernie-image-turbo` | 23.3 s | 16909 MiB | 22.7 GiB | — |
| `moss-image-sft` | 92.4 s | 10859 MiB | 15.3 GiB | — |
| `sensenova-u1.5` | 29.8 s | 18169 MiB | 2.5 GiB | — |

| Model | A 5 s clip, its load included | VRAM peak | RAM |
|---|---|---|---|
| `hyperflow-h3-flash-fl2va`, 124 frames | 97.0 s | 18841 MiB | 31.1 GiB |
| `ltx-2.5-distilled`, 121 frames, ancestral Euler asked by the request | 41.7 s | 21649 MiB | 32.2 GiB |
| `lingbot-video-dense`, 121 frames | 812.5 s | 13313 MiB | 9.7 GiB |

Every request answered 200 and every image was clean. Each edit added the scarf and kept the scene.

## 2. Requests

From each publisher's code or card read on 2026-12-07, against which each entry's sampling was
checked, at the commits of the table that ends the section:

- **Sizes.** The largest size each model makes on this machine: 4096×4096, sd-server's limit, for
  seven image models; 2048×2048 for Krea 2 Turbo, a larger size ending its server; 1280×736 for
  HyperFlow H3 Flash and LTX-2.5 and 1280×720 for LingBot-Video, 1920×1088 ending HyperFlow's, at
  the 124 frames it takes at least, and LingBot-Video's. Three run at about 4 MP by their publishers: Qwen-Image 2.1 Turbo, whose presets
  are of the 2048 class, Krea 2 Turbo, and SenseNova U1.5, from 512² to 4096². HyperFlow H3 Flash was trained at
  1344×768 and takes 124 to 362 frames, `17n + 5`; LTX-2.5 takes `8n + 1` frames, LingBot-Video
  `4n + 1`.
- **Prompts.** Plain prose for every image model but Ideogram 4, which takes its structured JSON
  caption. LingBot-Video takes its JSON
  caption; HyperFlow H3 Flash two or three plain sentences on subject, action, camera and sound,
  or MiniMax's three-field caption, which of the two it favours not being known. Text to render
  goes in double quotes.
- **Parentheses.** sd.cpp reads `( )` and `[ ]` in a prompt as attention weights for every family
  but MiniMax-H3's and Ideogram 4's (`src/conditioning/llm_conditioner.cpp` at
  `master-1203-da1c031`, read on 2026-12-10): a client escapes literal ones, `\(`, which sd.cpp
  decodes since `master-1225` (#2585), and leaves Ideogram 4's JSON caption as it is.
- **Rewriters.** FLUX.3 Image Klein, ERNIE-Image Turbo and Qwen-Image 2.1 Turbo each have a prompt
  rewriter their publisher runs before the model, and Ideogram 4 the instructions that write its
  caption; sd.cpp runs none of them: a client that wants what the bench judged (§1) runs it first,
  by a language model of the gateway on the publisher's open instructions. FLUX.3 Image Klein's
  card forbids a prompt not rewritten.
- **Images.** Qwen-Image 2.1 Turbo and FLUX.3 Image Klein edit through `POST /v1/images/edits`; a
  rewritten prompt names Qwen-Image's references `<image1>`, `<image2>`. A transparent ground asked
  of Qwen-Image 2.1 Turbo comes as a real alpha channel. A video model takes a first frame as its
  job's `init_image` ([stable-diffusion-cpp.md §2](stable-diffusion-cpp.md#2-serving)), and
  LingBot-Video its still in `prompt_images`: an image model's output serves as either.
- **What the entries leave as sd.cpp runs it.** FLUX.3 Image Klein's flow shift stays at 6.93, the
  weights' config, diffusers', ComfyUI's and sd.cpp's, where BFL's own code moved to 16.0 on
  2026-10-17. LTX-2.5 runs one stage of Euler, where Lightricks samples with
  ancestral Euler in two stages, the second at twice the size through its latent upscaler;
  neither, tried on 2026-12-07, brought the prompt back.

| Model | Card, on Hugging Face | Code |
|---|---|---|
| FLUX.3 Image Klein | `black-forest-labs/flux-3-image-klein` `33733762` | BFL's reference code, GitHub `black-forest-labs/flux-3-image-klein` `bfc8889a` |
| Qwen-Image 2.1 Turbo | `Qwen/Qwen-Image-2.1-Turbo` `fc13ba19` | GitHub `QwenLM/Qwen-Image-2.1` `ab96caa9`; diffusers `adfa56f2` |
| Krea 2 Turbo | `krea/Krea-2-Turbo` `98e0fe11` | GitHub `krea-ai/krea-2` `db3984fb`; diffusers `adfa56f2` |
| Ideogram 4 | `ideogram-ai/ideogram-4-fp8` `ee79a723` | — |
| Z-Image Turbo | `Tongyi-MAI/Z-Image-Turbo` `f332072a` | GitHub `Tongyi-MAI/Z-Image` `26f23eda`; diffusers `adfa56f2` |
| ERNIE-Image Turbo | `baidu/ERNIE-Image-Turbo` `bc68c81e` | GitHub `baidu/ERNIE-Image` `1f30f5bb` |
| MOSS-Image SFT | `OpenMOSS-Team/MOSS-Image-SFT` `f972bd4b` | GitHub `OpenMOSS/MOSS-Image` `a8b4ca1e` |
| SenseNova U1.5 | `sensenova/SenseNova-U1.5-8B-MoT` `4bc5fb9b` | GitHub `OpenSenseNova/SenseNova-U1` `79389c58` |
| HyperFlow H3 Flash FL2VA | `VideoRebirthAI/hyperflow-h3-flash` `6834923e` | GitHub `Video-Rebirth/hyperflow-h3-flash` `dc67ea77` |
| LTX-2.5 distilled | `Lightricks/LTX-2.5` `69ecadd4` | GitHub `Lightricks/LTX-2` `c3a7efb1`; diffusers `adfa56f2` |
| LingBot-Video Dense | `robbyant/lingbot-video-dense-1.3b` `f9789a7d` | GitHub `Robbyant/lingbot-video` `dd5c231` |

diffusers is `huggingface/diffusers` on GitHub, read at its head of 2026-12-07.

## 3. Downloads

Each model's files, at the commits read on
2026-12-05, ERNIE-Image Turbo's text encoder at the one read on 2026-12-09, then the hard links
and the four conversions. `SDCLI` is the `sd-cli` of
stable-diffusion.cpp `master-1203-da1c031`, built from its sources: ai-ctl installs
`sd-server` alone. LTX-2.5's repository is gated, as FLUX.3 Image Klein's is: the user accepts the
licence on its Hugging Face page and downloads with a read token (`hf auth login`).

```bash
hf download black-forest-labs/flux-3-image-klein \
  model.safetensors \
  ae.safetensors \
  vae/config.json \
  vae/diffusion_pytorch_model.safetensors \
  --revision 337337621b8526e120f2275d250242f4a6bedd75 \
  --local-dir "$MODELS_DIR/image/flux-3-image-klein"
hf download Qwen/Qwen3-VL-4B-Instruct-GGUF \
  Qwen3VL-4B-Instruct-F16.gguf \
  --revision 1cd86afb9a95c410a6038ab3b40d8b578c892266 \
  --local-dir "$MODELS_DIR/image/flux-3-image-klein"
hf download unsloth/Qwen-Image-2.1-Turbo-GGUF \
  qwen-image-2.1-turbo-Q8_0.gguf \
  --revision bd53e520a64472adaff780da0b2f2d7eb1605e30 \
  --local-dir "$MODELS_DIR/image/qwen-image-2.1-turbo"
hf download Qwen/Qwen-Image-2.1 \
  vae/config.json \
  vae/diffusion_pytorch_model.safetensors \
  --revision d26bb61231c349cf6b7896fa83353113880e1ba3 \
  --local-dir "$MODELS_DIR/image/qwen-image-2.1-turbo"
hf download Qwen/Qwen3-VL-8B-Instruct-GGUF \
  Qwen3VL-8B-Instruct-Q8_0.gguf \
  mmproj-Qwen3VL-8B-Instruct-F16.gguf \
  --revision f982a07559d4a2f6c8744d840bf6fccab30eea96 \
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
hf download Qwen/Qwen3-VL-4B-Instruct-GGUF \
  Qwen3VL-4B-Instruct-Q8_0.gguf \
  mmproj-Qwen3VL-4B-Instruct-F16.gguf \
  --revision 1cd86afb9a95c410a6038ab3b40d8b578c892266 \
  --local-dir "$MODELS_DIR/video/lingbot-video-dense"
# One file on disk for each encoder or VAE two models share.
I="$MODELS_DIR/image" V="$MODELS_DIR/video"
ln "$I/flux-3-image-klein/Qwen3VL-4B-Instruct-F16.gguf" "$I/krea-2-turbo/"
ln "$I/qwen-image-2.1-turbo/Qwen3VL-8B-Instruct-Q8_0.gguf" "$I/ideogram-4/"
for d in "$I/ideogram-4" "$I/ernie-image-turbo"; do
  mkdir -p "$d/vae"
  ln "$I/flux-3-image-klein/vae/diffusion_pytorch_model.safetensors" "$d/vae/"
done
# The four conversions, by sd-cli of the same release (ai-ctl installs sd-server alone). A folder
# converted is written beside it, then moved in: sd-cli refuses a source folder that changes.
"$SDCLI" -M convert --diffusion-model "$I/krea-2-turbo/turbo.safetensors" \
  -o "$I/krea-2-turbo/krea-2-turbo-Q8_0.gguf" --type q8_0
"$SDCLI" -M convert \
  --diffusion-model "$I/z-image-turbo/transformer/diffusion_pytorch_model.safetensors.index.json" \
  -o "$I/z-image-turbo/z-image-turbo-Q8_0.gguf" --type q8_0
"$SDCLI" -M convert -m "$V/ltx-2.5/text_encoders/gemma4-12b-with-proj-ltx-2.5-bf16.safetensors" \
  -o "$V/ltx-2.5/text_encoders/gemma4-12b-with-proj-ltx-2.5-Q8_0.gguf" --type q8_0
"$SDCLI" -M convert -m "$I/sensenova-u1.5" -o "$I/sensenova-u1.5-Q8_0.gguf" --type q8_0 &&
  mv "$I/sensenova-u1.5-Q8_0.gguf" "$I/sensenova-u1.5/"
```

Every file was checked as [stack.md §5](../stack.md#where-models-come-from) says, before its first
use: each LFS file's SHA-256 equal to the Hub's at the commit above, each small file's git blob
SHA-1 to its `oid`, from 2026-10-20, the first models', to 2026-12-09, ERNIE-Image Turbo's text
encoder. FLUX.2's VAE, which Ideogram 4 and ERNIE-Image Turbo load, came from Fibo 2.0 Dev's
repository until 2026-12-21; FLUX.3 Image Klein's holds the same file, by the SHA-256 the Hub gives
for each that day.
No chat template to compare: sd.cpp reads none from a text
encoder's GGUF. The four conversions took 12 to 33 s each.

Two files are a third party's, as [stack.md §5](../stack.md#where-models-come-from) admits them.
HyperFlow H3 Flash's VAE is Comfy-Org's. ERNIE-Image Turbo's text encoder is
`Aratako/Ministral-3-3B-Base-2512-TextOnly`: Baidu's encoder, in `text_encoder/` of its
repository, is Mistral's Ministral-3-3B-Base-2512 unchanged, vision tower included, its tensors
named `language_model.model.…`, which sd.cpp does not load; Aratako's two shards hold its
language model alone under the names sd.cpp reads, `model.…`. Each of their 236 tensors was found
equal to Baidu's, by its type, its shape and the SHA-256 of its bytes, against
`text_encoder/model.safetensors` at `bc68c81e`, on 2026-12-09. The entry names the shards'
`model.safetensors.index.json`, which sd.cpp reads.

## 4. The Models Set Aside

FLUX.3 Image Klein, served since 2026-10-30, with Qwen-Image 2.1 and Fibo 2.0 Dev, served until
2026-12-21: the measures that set their sampling, sizes and budgets are in
[first-three-models.md](first-three-models.md). The other models measured and not served, six
image models served until 2026-12-21, Ideogram 4.6 dev and MiniMax-H3 FL2VA: their files, entries,
costs and notes are in [models-set-aside.md](models-set-aside.md); what stable-diffusion.cpp meets
with each model, in [stable-diffusion-cpp.md §5](stable-diffusion-cpp.md#5-what-each-model-meets).

## Decisions

### 2026-12-21 — Eight image models are kept by a bench, to compete on one prompt; use chooses the video models

Decided by the user in the roadmap `image-video-models`, on 2026-12-07 for the video models, each
served, their real use choosing among them, and on 2026-12-21 for the image models: eight of the 16
served since 0.4.0 are kept, each for the uses it serves best (§1), and several are asked the same
prompt at use, a model's own images looking alike. It shapes §1 and §3. One too many costs its disk
alone, each loaded only when a request names it, and use shows it; one too few is missed without
being seen.

- Set aside: the three to five models the bench aimed at, MOSS-Image SFT, Krea 2 Turbo,
  ERNIE-Image Turbo, Z-Image Turbo and Qwen-Image 2.1 Turbo, or Ideogram 4 in Z-Image Turbo's
  place. The choice among the image models by use alone, too rare to rank 16 models. The best mean
  over every case: the aim is to know which model serves which use. Qwen-Image 2.1, 3.42 from a
  prompt, for its Turbo, 4.43 against 4.17 from an image in a quarter of the time. Fibo 2.0 Dev,
  two minutes an image and 14 an edit. MiniMax-H3-Image and P-H3-Image, 31 to 34 GiB of RAM.
  Anima Turbo, 2.38, last of the twelve noted last, and HiDream-O1-Image Dev, Iris-3B Turbo and
  Z-Image L2P, set aside by the first pass. Ideogram 4.6 dev, tried beside them, never served: it
  asks for a stable-diffusion.cpp of `master-1218` or later, on which no other model is measured.
- Facts: the user's blind notes of 2026-12-19 and 2026-12-20, 1 to 5 with a top 3 a case, twelve
  models on 26 prompts, four on 23 cases from an image. With one image asked of each model of a
  set, the set held the case's first in 14 of the 26 prompts for the five, 20 with SenseNova U1.5 and
  Ideogram 4; on the cases from an image, 16 of 23 had a 5 with Qwen-Image 2.1 Turbo alone, 20 with
  FLUX.3 Image Klein beside it. No file of the eight is a video model's.
- Revisit: when the requests llama-swap records and the user's opinions show a model never asked
  for or never chosen, or a newer model of a family replaces one.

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

- Set aside: Qwen-Image 2.1 Turbo in F16 on the F16 encoder, holding
  30.4 GiB of RAM at 1024×1024, which left the machine 7 GiB beside the desktop: it froze during
  that model's request at 4096×4096. Ideogram 4 on the F16 encoder, some 33 GiB by its files.
  MOSS-Image SFT and LingBot-Video on an encoder of higher precision, not
  measured. HyperFlow H3 Flash in bf16, whose files fit only with part of their weights kept in
  VRAM, not tried.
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
  Krea 2 Turbo or LingBot-Video while a larger request fills the GPU.
- Facts: every budget so taken already exceeded what any other model leaves, but Z-Image Turbo's,
  whose highest peak leaves room for a whisper model.
- Revisit: when sd-server bounds a request's size or its memory itself.

## Sources

- Phases 1 to 3 of the `image-video-models` roadmap, whose reports record each download,
  conversion, run, reading and note.
- Each model's repository at the commit §3 pins, through the Hugging Face API
  (`/api/models/<repo>` and `paths-info`), read on 2026-10-20, 2026-10-29 and 2026-12-05 to
  2026-12-06; its publisher's code and card, read on 2026-12-07 at the commits §2 gives.
- stable-diffusion.cpp at `master-1203-da1c031`: each model's page under `docs/`, `docs/models/ltx2.md`;
  its issue #2220, read on 2026-12-07 and 2026-12-21, and #2594, which closed it.

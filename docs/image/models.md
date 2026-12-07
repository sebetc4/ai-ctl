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
roadmap `image-video-models` kept, and a client chooses among them by its use (Decisions). Each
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
2026-12-07, their time not taken again. A rank marked * was given before the entry's grid or
encoder was brought to its publisher's on 2026-12-07:

| Model, `id` | Takes | Steps, guidance | One image | VRAM budget | RAM | Rank |
|---|---|---|---|---|---|---|
| HiDream-O1-Image Dev, `hidream-o1-image-dev` | text | 28, none | 21.2 s | 13821 MiB | 2.5 GiB | 4.0 * |
| MOSS-Image SFT, `moss-image-sft` | text | 50, 3.0 | 87.1 s | 21815 MiB | 15.3 GiB | 4.0 |
| Qwen-Image 2.1 Turbo, `qwen-image-2.1-turbo` | text, images | 8, none | 8.6 s | 23495 MiB | 16.7 GiB | 5.25 * |
| SenseNova U1.5, `sensenova-u1.5` | text | 50, 4.0 | 25.8 s | 21269 MiB | 2.4 GiB | 5.5 |
| FLUX.3 Image Klein, `flux-3-image-klein` | text, images | 16, none | 9.7 s | 22745 MiB | 19.6 GiB | 6.0 |
| ERNIE-Image Turbo, `ernie-image-turbo` | text | 8, none | 9.6 s | 23519 MiB | 20.1 GiB | 6.5 * |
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
phase 1's second prompt at 1024×1024, seed 42; for the models that take an image, the edit of §4
on a fox at 2048×2048; a 5 s clip at 832×480.

| Model | An image, its load included | VRAM peak | RAM | An edit at 2048×2048 |
|---|---|---|---|---|
| `flux-3-image-klein` | 26.3 s | 10541 MiB | 19.3 GiB | 79.8 s, 14695 MiB |
| `qwen-image-2.1` | 84.2 s | 8751 MiB | 17.9 GiB | 317.5 s, 23273 MiB |
| `fibo-2.0-dev` | 252.8 s | 17615 MiB | 21.3 GiB | at 2016×2016 and 4 steps, 184.3 s, 23475 MiB |
| `minimax-h3-image` | 27.2 s | 16743 MiB | 32.1 GiB | 101.4 s, 22821 MiB |
| `qwen-image-2.1-turbo` | 23.4 s | 8707 MiB | 17.8 GiB | 85.3 s, 23235 MiB |
| `krea-2-turbo` | 19.4 s | 14813 MiB | 21.7 GiB | — |
| `ideogram-4` | 98.2 s | 19105 MiB | 26.1 GiB | — |
| `z-image-turbo` | 11.3 s | 7381 MiB | 11.4 GiB | — |
| `ernie-image-turbo` | 21.1 s | 16903 MiB | 19.7 GiB | — |
| `hidream-o1-image-dev` | 11.1 s | 9261 MiB | 2.5 GiB | — |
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
checked:

- **Sizes.** Four publishers state sizes above the 1024×1024 the tables measure: MiniMax-H3-Image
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
  2026-10-17. ERNIE-Image Turbo's text encoder is Ministral-3-3B-Instruct-2512, where Baidu's is
  the Base model, which sd.cpp does not load as Baidu publishes it, its tensors named
  `language_model.model.…`. LTX-2.5 runs one stage of Euler, where Lightricks samples with
  ancestral Euler in two stages, the second at twice the size through its latent upscaler;
  neither, tried on 2026-12-07, brought the prompt back.

## 3. Downloads

The 16 models added to the gateway's three, at the commits read on
2026-12-05, then the hard links and the six conversions. `SDCLI` is the `sd-cli` of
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
hf download unsloth/Ministral-3-3B-Instruct-2512-GGUF \
  Ministral-3-3B-Instruct-2512-Q8_0.gguf \
  --revision 7564922f37fa5bbb62b87f09a55c12f1f91d7a6a \
  --local-dir "$MODELS_DIR/image/ernie-image-turbo"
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
the same way on 2026-12-07, with `ernie-image-turbo-BF16.gguf` and `Qwen3VL-4B-Instruct-F16.gguf`.
No chat template to compare: sd.cpp reads none from a text
encoder's GGUF. The six conversions took 12 to 33 s each. HyperFlow H3 Flash's VAE is
Comfy-Org's, the one third party's file admitted ([stack.md §5](../stack.md#where-models-come-from)).

## 4. The First Three

Qwen-Image 2.1, FLUX.3 Image Klein and Fibo 2.0 Dev, served since 2026-10-30.

- **Qwen-Image 2.1** (`image/qwen-image-2.1`, licence `qwen-research`).
  - The diffusion model comes from leejet's GGUF: `leejet/Qwen-Image-2.1-GGUF` `cc114339`,
    `qwen_image_2.1-Q8_0.gguf` (7.69 GB), the highest precision it offers. Qwen publishes the model
    as two diffusers shards, which `--diffusion-model` cannot take as one file.
  - The VAE is Qwen's own: `Qwen/Qwen-Image-2.1` `d26bb612`, `vae/config.json` and
    `vae/diffusion_pytorch_model.safetensors` (1.35 GB). It loads (the log: "Wan VAE", 238 f32
    tensors) through `convert_diffusers_to_original_wan_vae`, which sd.cpp uses for
    `VERSION_QWEN_IMAGE_2_1` (`src/name_conversion.cpp:1181`, `:1280`). sd.cpp's
    `docs/qwen_image_2.1.md` asks for Comfy-Org's `qwen_image_2.1_vae_bf16.safetensors`, which is
    not needed.
  - The text encoder comes from `Qwen/Qwen3-VL-8B-Instruct-GGUF` `f982a075`,
    `Qwen3VL-8B-Instruct-Q8_0.gguf` (8.71 GB, Apache-2.0). Its vision projector,
    `mmproj-Qwen3VL-8B-Instruct-F16.gguf` (1.16 GB), passed with `--llm_vision`, reads the
    reference images of an edit: sd.cpp's `docs/qwen_image_2.1.md` requires it with a GGUF text
    encoder.
  - Settings, Qwen's own: `--cfg-scale 1.0 --sampling-method euler --steps 40`, no guidance.
    The guidance of 6.0 and the 20 steps of sd.cpp's `docs/qwen_image_2.1.md` made the images of
    phase 1's dark prompts near black; with no guidance they are clear at 20 steps as at 40
    (2026-12-07). The measures below until then were made with them.
- **FLUX.3 Image Klein** (`image/flux-3-image-klein`, licence `flux-kommunity-license`).
  - `black-forest-labs/flux-3-image-klein` `33733762` provides `model.safetensors` (11.10 GB,
    359 bf16 tensors) and `ae.safetensors` (0.34 GB). It also holds diffusers folders and `fp8r`
    and `nvfp4` variants.
  - The repository is gated: the user accepts the licence on its Hugging Face page and downloads
    with a read token (`hf auth login`).
  - sd.cpp's `docs/flux3.md` names FLUX.2-dev's VAE, and adds that "the `ae.safetensors` included
    with FLUX.3 can also be used"; the image is clean with it.
  - The text encoder comes from `Qwen/Qwen3-VL-4B-Instruct-GGUF` `1cd86afb`,
    `Qwen3VL-4B-Instruct-F16.gguf` (8.05 GB, Apache-2.0), which Krea 2 Turbo shares.
  - Settings, from `docs/flux3.md`: `--cfg-scale 1.0 --sampling-method euler --steps 16`.
- **Fibo 2.0 Dev** (`image/fibo-2.0-dev`, licence `bria-fibo`: CC BY-NC 4.0, non-commercial),
  Bria's 8B model, supported since sd.cpp's `2e2ba3f` (2026-10-21), `docs/fibo2.md`.
  - `briaai/Fibo-2.0-dev` `72415bd0` provides the transformer as two diffusers shards,
    `transformer/diffusion_pytorch_model-0000{1,2}-of-00002.safetensors` (9.99 and 6.26 GB, bf16),
    with their `diffusion_pytorch_model.safetensors.index.json` and `config.json`.
    `--diffusion-model` takes the index ("using safetensors index format") and loads both shards.
    The VAE, FLUX.2's, is in the same repository, `vae/diffusion_pytorch_model.safetensors`
    (0.34 GB) with its `config.json`, and loads as it is.
  - The repository is gated: the user fills its form on the Hugging Face page (organisation,
    site, Discord, intended use) and downloads with a read token.
  - The text encoder is Qwen3-VL-4B-Instruct, as Bria's model card says:
    `Qwen3VL-4B-Instruct-Q8_0.gguf` (4.28 GB) of the repository FLUX.3 Image Klein's comes from,
    hard-linked into Iris-3B Turbo's and LingBot-Video's directories, so that each directory
    holds its model whole with one file on disk. Its vision projector, `mmproj-Qwen3VL-4B-Instruct-F16.gguf`
    (0.84 GB) from the same repository, passed with `--llm_vision`, reads the reference images
    of an edit (`docs/fibo2.md`); FLUX.3 Image Klein edits without it.
  - What sd.cpp leaves out of Bria's pipeline (`docs/fibo2.md`): it takes a plain prompt or a
    structured JSON caption, but does not expand a short prompt into the structured caption the
    model was trained on, which Bria's `bria-vgl` does with Gemini; it does not draw the text to
    render as glyph images (pull request #2216, open on 2026-10-29); and masked editing is not
    wired (#2215, open).
  - Settings, as the shipped inventory gives them: from Bria's model card,
    `--cfg-scale 5.0 --sampling-method euler --steps 50`, and the card's negative prompt for
    text-to-image, a JSON caption (`NEGATIVE_T2I`), inline in `--negative-prompt`; and
    `--offload-to-cpu`, the text encoder on the GPU, as for the other two models (below).

```bash
hf download leejet/Qwen-Image-2.1-GGUF qwen_image_2.1-Q8_0.gguf \
  --revision cc11433936a06e9765f7c0c0b1f0436cfd2b9856 \
  --local-dir "$MODELS_DIR/image/qwen-image-2.1"
hf download Qwen/Qwen-Image-2.1 vae/config.json vae/diffusion_pytorch_model.safetensors \
  --revision d26bb61231c349cf6b7896fa83353113880e1ba3 \
  --local-dir "$MODELS_DIR/image/qwen-image-2.1"
hf download Qwen/Qwen3-VL-8B-Instruct-GGUF \
  Qwen3VL-8B-Instruct-Q8_0.gguf mmproj-Qwen3VL-8B-Instruct-F16.gguf \
  --revision f982a07559d4a2f6c8744d840bf6fccab30eea96 \
  --local-dir "$MODELS_DIR/image/qwen-image-2.1"
hf download black-forest-labs/flux-3-image-klein model.safetensors ae.safetensors \
  --revision 337337621b8526e120f2275d250242f4a6bedd75 \
  --local-dir "$MODELS_DIR/image/flux-3-image-klein"
hf download Qwen/Qwen3-VL-4B-Instruct-GGUF Qwen3VL-4B-Instruct-F16.gguf \
  --revision 1cd86afb9a95c410a6038ab3b40d8b578c892266 \
  --local-dir "$MODELS_DIR/image/flux-3-image-klein"
hf download briaai/Fibo-2.0-dev \
  transformer/config.json transformer/diffusion_pytorch_model.safetensors.index.json \
  transformer/diffusion_pytorch_model-00001-of-00002.safetensors \
  transformer/diffusion_pytorch_model-00002-of-00002.safetensors \
  vae/config.json vae/diffusion_pytorch_model.safetensors \
  --revision 72415bd021af33b2cbc63525683a114ff8ac294e \
  --local-dir "$MODELS_DIR/image/fibo-2.0-dev"
hf download Qwen/Qwen3-VL-4B-Instruct-GGUF \
  Qwen3VL-4B-Instruct-Q8_0.gguf mmproj-Qwen3VL-4B-Instruct-F16.gguf \
  --revision 1cd86afb9a95c410a6038ab3b40d8b578c892266 \
  --local-dir "$MODELS_DIR/image/fibo-2.0-dev"
```

Every file was checked on 2026-10-20, Fibo 2.0 Dev's on 2026-10-29, the two vision projectors on
2026-10-30. Each LFS file's SHA-256
equalled the Hub's `lfs.oid` at the commit above, and each small file's git blob SHA-1 (a
`config.json`, the shards' index) equalled its `oid`. No template check applies: sd.cpp reads no
`chat_template` from a text encoder's GGUF.

**Measured** with the server alone on the GPU, which held 15 MiB before. Each start was cold, after
`POSIX_FADV_DONTNEED` on each file. The request was one image as OpenWebUI sends it: `n` 1,
`size` `1024x1024`, `response_format` `b64_json`. The answer is a 1024×1024 PNG in
`data[0].b64_json`. Both images were clean, and the text on Qwen-Image's sign was legible.

| Model, load | Ready, cold | VRAM at ready | Peak VRAM | One image, 1024² |
|---|---|---|---|---|
| Qwen-Image 2.1, lazy (default) | 0.58 s | 277 MiB | 20243 MiB | 39.8 s, the weights' load included |
| Qwen-Image 2.1, `--eager-load` | 3.73 s | 15943 MiB | 20399 MiB | 36.8 s (sampling 35.4 s, 20 steps, CFG in two passes) |
| FLUX.3 Image Klein, `--eager-load` | 5.01 s | 15127 MiB | 18591 MiB | 11.3 s (16 steps, CFG 1.0) |
| Fibo 2.0 Dev, `--eager-load` | 6.77 s | 20060 MiB | 23520 MiB | 114.6 s (50 steps, CFG in two passes) |
| Fibo 2.0 Dev, `--eager-load --backend te=cpu` | 3.27 s, warm | 15980 MiB | 19440 MiB | 118.8 s, the prompt's encoding 4.15 s on the CPU against 0.13 s |

Fibo 2.0 Dev's rows were measured on 2026-10-29 at `master-1024-77b72a2`, the others at
`master-975-95b3090`; at `master-1024-77b72a2`, Qwen-Image 2.1 takes 29.0 s an image and FLUX.3
Image Klein 9.8 to 10.1 s. All peak above 18 GiB at 1024×1024 with their weights in VRAM, where
only whisper fits beside them; the inventory keeps their weights in RAM, below.

**Fibo 2.0 Dev's sizes**, measured on 2026-10-29 with 4 steps, since the peak does not depend on
their number. sd-server bounds no size a request asks for, and `--auto-fit` places the weights
once, at the start: a request that needs more VRAM than is left aborts the server (`CUDA error:
out of memory`, exit 134), and the request gets no answer.

| Size | Text encoder on the GPU | Text encoder on the CPU |
|---|---|---|
| 1024×1024 | 23520 MiB | 19440 MiB |
| 1248×832, 1424×800 | 23488 MiB, 23808 MiB | not measured |
| 1536×1024 | aborts while the VAE decodes, twice | 21104 MiB |
| 1536×1536 | 23600 MiB, once | 23600 MiB |
| 2048×2048 | not measured | aborts |

From 2026-10-29 to 2026-10-30, the text encoder ran on the CPU, `--backend te=cpu`: it freed
4.1 GB of VRAM, so that sizes up to 1536×1536 passed, for 4 s more an image. The portrait made
both ways at 50 steps is the same image, its details apart. With the weights in RAM, below, the
encoder is back on the GPU. Set aside then:
- the encoder on the GPU: at 1024×1024, a peak 943 MiB under the GPU's 24463 MiB, and an abort
  at 1536×1024;
- `--vae-tiling`, which decodes 1536×1024 in 21458 MiB and 2048×2048 in 23168 MiB, but changes
  the image: at 1024×1024, the tiled decode is darker and warmer than the whole one, with a
  pattern of tiles in their difference (PSNR 25.3 dB between the two).

**FLUX.3 Image Klein's and Qwen-Image 2.1's sizes**, measured on 2026-10-29 at
`master-1024-77b72a2` the same way: one server per size, alone on the GPU, `--eager-load` and each
model's settings above but 4 steps, one image through the OpenAI route.

| Size | FLUX.3 Image Klein | Qwen-Image 2.1 |
|---|---|---|
| 1024×1024 | 18594 MiB | 20404 MiB |
| 1536×1024 | 20258 MiB | 22564 MiB |
| 1536×1536 | 22754 MiB | 23804 MiB |
| 2048×2048 | aborts, `CUDA error: out of memory`, exit 134 | aborts, the same |

So 1536×1536 is the largest size each of the three makes with its weights in VRAM: with the DiT
and the text encoder resident, the VAE's working set at 2048×2048 does not fit beside them, flash
attention and direct convolution on (`flash attention auto: CUDA0 -> on`, `conv2d direct auto:
CUDA0 -> on` in the server's log). From 2026-10-29 to 2026-10-30, the budgets were the peaks at
1536×1536.

**The decode at larger sizes**, compared on 2026-10-30 with FLUX.3 Image Klein: one server per
row, alone on the GPU, `--eager-load`, 4 steps, seed 42, the PSNR by ImageMagick's `compare`
against the whole decode.

| Size, decode | Sampling | Decode | Peak VRAM | Peak RSS | Against the whole decode |
|---|---|---|---|---|---|
| 1536², the weights in VRAM | 6.06 s | 1.29 s | 22753 MiB | 3.3 GiB | — |
| 1536², `--vae-tiling`, 256 px tiles | 6.08 s | 3.09 s | 17197 MiB | 3.1 GiB | 24.9 dB |
| 1536², `--vae-tile-size 1024` | 6.09 s | 2.08 s | 18593 MiB | 3.3 GiB | 33.8 dB, blue −4.5 on average |
| 1536², `--offload-to-cpu` | 6.31 s | 1.29 s | 11695 MiB | 15.7 GiB | identical |
| 2048², `--offload-to-cpu` | 12.83 s | 2.35 s | 19625 MiB | 15.8 GiB | — |
| 2048², `--vae-tile-size 1024` | 12.64 s | 4.50 s | 18685 MiB | 3.2 GiB | 29.7 dB |
| 2048², `--backend vae=cpu` | 12.66 s | 299.44 s | 18525 MiB | 27.9 GiB | 71.2 dB, 80 pixels differ |

- `--offload-to-cpu` is `--params-backend *=cpu` (`examples/common/common.cpp:939`): the weights
  stay in RAM (`total params memory size … VRAM 0.00MB`) and the GPU takes them at each step,
  for under 4 % more sampling. The VAE then has the GPU to itself and decodes the image whole.
  sd.cpp's own documents run FLUX.3, Qwen-Image 2.1 and Fibo 2.0 with it.
- When the whole decode does not fit, sd-server retries in tiles of half the image rather than
  abort: "Reducing VAE decode tiles from 2560x2560 to 1280x1280 image pixels", "VAE decode ran
  out of memory; retrying with spatial tiling" (`src/core/backend_fit.cpp:513`, `:518`).
- Tiles shift the colours, less with larger tiles; the CPU's decode is the GPU's image, in 5
  minutes and 28 GiB of RAM at 2048×2048.

**The three with `--offload-to-cpu`**, measured on 2026-10-30 the same way, Fibo's text encoder
on the GPU. Each cell gives the sampling at 4 steps, the decode and the peak VRAM; "tiles" marks a
decode sd-server retried in tiles.

| Size | FLUX.3 Image Klein | Qwen-Image 2.1 | Fibo 2.0 Dev |
|---|---|---|---|
| 1536² | 6.31 s, 1.29 s, 11695 MiB | 15.48 s, 2.60 s, 10648 MiB | 22.99 s, 1.22 s, 17602 MiB |
| 2048² | 12.83 s, 2.35 s, 19625 MiB | 34.64 s, 4.67 s, 18210 MiB | 46.74 s, 2.29 s, 19640 MiB |
| 2560² | 23.99 s, 7.25 s tiles, 15095 MiB | 66.49 s, 15.22 s tiles, 13038 MiB | 86.13 s, 7.19 s tiles, 20438 MiB |
| 3840×2160 | 34.19 s, 9.21 s tiles, 16508 MiB | not measured | not measured |
| 3072² | 41.98 s, 10.77 s tiles, 17434 MiB | 114.87 s, 22.71 s tiles, 15336 MiB | 149.71 s, 10.73 s tiles, 22378 MiB |
| 4096² | 108.73 s, 20.73 s tiles, 23384 MiB | 293.95 s, 41.86 s tiles, 20170 MiB | 398.53 s, 20.70 s tiles, 23514 MiB |

Every size up to sd-server's limit of 4096 a side (`k_max_generation_dimension`,
`examples/server/runtime.h:95`) passes; the peak RSS is the weights', 16.1, 16.9 and 20.9 GiB
at most. At 1536×1536, FLUX's and Qwen-Image's images are those made with the weights in VRAM, 0
pixels differing. At full steps, the fox's prompt, Fibo with its negative prompt:

| Model, steps | 2048×2048 | 4096×4096 |
|---|---|---|
| FLUX.3 Image Klein, 16 | 53.3 s, 19626 MiB | 457.2 s, 23384 MiB, tiles |
| Qwen-Image 2.1, 20 | 175.4 s, 18210 MiB | about 25 minutes, from 4 steps |
| Fibo 2.0 Dev, 50 | 582.6 s, 19640 MiB | about 83 minutes, from 4 steps |

The user's verdict by eye, on 2026-10-30: all very beautiful, Qwen-Image first, FLUX second,
Fibo third, its fox seen from afar and almost more realistic; FLUX at 4096×4096 sharper when
zoomed, but not worth its time.

Decided on 2026-10-30 (the user): each image model runs with `--offload-to-cpu`, its `vram_mib`
its peak at 4096×4096, 23384, 20170 and 23514 MiB, so that no size a client asks aborts the
server; a request from the command line chooses its own size. It costs 16 to 21 GiB of RAM
while an image model is loaded. Set aside: a patch making sd-server refuse a side above 2048,
whose budgets at 2048×2048 would let whisper run beside an image model; the VAE on the CPU;
tiles with the weights in VRAM.

Decided on 2026-10-30 (the user), after the first uses from OpenWebUI: OpenWebUI asks for
1024×1024, to make and to edit, and compresses the images attached to 1024 a side. 2048×2048
and 4096×4096 serve the command line: their minutes are too long for a chat. The budgets stay
those of 4096×4096, since a chat model may ask its own size
([openwebui.md §7](../openwebui.md#7-images)). Set aside: 2048×2048 in OpenWebUI, the largest size
decoded whole, decided earlier the same day.

**A size from the command line.** The OpenAI route takes any `size` up to `4096x4096`; sd.cpp's
documents ask sides divisible by 32 for Qwen-Image 2.1 and by 16 for Fibo 2.0. A side above 2048
is decoded in tiles, and the time grows faster than the pixels, per the tables above. The key goes
to curl on its standard input, so that no command line shows it:

```bash
printf 'Authorization: Bearer %s\n' "$(cat ~/.local/state/ai-ctl/api-key)" |
  curl -s -H @- -H 'Content-Type: application/json' http://127.0.0.1:8080/v1/images/generations \
    -d '{"model": "flux-3-image-klein", "prompt": "…", "size": "2048x1152", "response_format": "b64_json"}' |
  jq -r '.data[0].b64_json' | base64 -d > image.png
```

**Compared on four prompts** on 2026-10-21, at 1024×1024 through the OpenAI route, with
`--eager-load` and each model's settings above: Qwen-Image 2.1 took 36.7 to 36.8 s an image, FLUX.3
Image Klein 11.5 to 12.0 s. Both wrote "ai-ctl" on the fox's sign and the poster's two French lines
exactly; FLUX added two lines of illegible small text to the poster. The user's verdicts by eye, on
2026-10-28:

| Prompt | Verdict |
|---|---|
| A fox in a snowy birch forest at dawn, a sign reading "ai-ctl", photograph | Qwen-Image's fox is very realistic, its sign less so; FLUX's fox is less realistic, its scenery and its sign more. |
| A lighthouse on a Breton coast in a storm at dusk, oil painting | Both very beautiful and not comparable: Qwen-Image's reads as a watercolour, FLUX's as brushwork. |
| An elderly fisherman holding a cup of coffee, 85mm photograph | FLUX wins by far, realistic in the hands, the face and the cup; Qwen-Image's face is wrinkled to excess, its fingers stuck together and blurred. |
| A 1970s cinema poster, "La Nuit des GPU" | Two styles not to be compared: Qwen-Image's a montage, FLUX's a classic AI generation. |

Neither wins: the two are complementary, chosen by the need, and both are kept.

**Fibo 2.0 Dev compared** on 2026-10-29, the text encoder on the GPU: the four prompts above, and
two whose result is counted rather than judged, a row of five red apples and one green pear, the
pear second from the left and a brass bell on the third apple from the right (the example of
Bria's model card), and a row of five cups, blue, yellow, blue, yellow, blue, a black cat to its
right and a red book under the leftmost cup. Fibo took 114.9 to 115.3 s an image at 50 steps and
46.4 to 46.7 s at 20.

| Prompt | Fibo 2.0 Dev, 50 and 20 steps | Qwen-Image 2.1 | FLUX.3 Image Klein |
|---|---|---|---|
| Apples | 6 apples in two rows, the bell on the rightmost | 4 apples, the pear and the bell placed right | 4 apples, the pear and the bell placed right |
| Cups | 7 cups in two rows; the cat and the book right | the row and its colours right, the book beside the cup | all right, the cat behind the last cup |
| Poster | "Vint-quatre" at 50 steps, "Vint-quzra" and a stray "La" at 20, and illegible small text | exact (2026-10-21) | exact, with two illegible lines (2026-10-21) |

Fibo also signed the lighthouse painting "Leighhouse". With a plain prompt, the counts, positions
and text its model card puts forward do not show: they rest on the structured caption sd.cpp
does not write. The user's verdict by eye, on 2026-10-29: Fibo's rendering is above the two
others', at 50 steps more than at 20.

Decided on 2026-10-29 (the user): Fibo 2.0 Dev is kept as the third image model, for its
rendering, when two minutes an image are acceptable; FLUX.3 Image Klein stays the fast one and the
one that follows a layout, Qwen-Image 2.1 the other style. Set aside: waiting for more reviews or
a distilled text-to-image version, none announced by Bria (Fibo 2.0 Edit Turbo is distilled for
editing); Comfy-Org's INT8 files (8.41 GB), which [stack.md §5](../stack.md#where-models-come-from)
does not admit since Bria publishes a format sd.cpp reads.

**Editing.** sd-server's `POST /v1/images/edits` takes a multipart form, `prompt`, `image` or
`image[]`, an optional `mask`, `n` and `size`; each image becomes a reference image of the
request (`examples/server/routes_openai.cpp:85–210`), and llama-swap routes it by the form's
`model`. Each model reads the references through its preset, `flux2`, `qwen` or `fibo2`
(sd.cpp's `docs/edit.md`); Qwen-Image 2.1 and Fibo 2.0 Dev also need their projector, above.
Measured on 2026-10-30 through the gateway, as OpenWebUI sends an edit: the fox of FLUX at
2048×2048 as reference, `size` `2048x2048`, the prompt "Put a red knitted wool scarf around the
fox's neck, keep everything else unchanged", each model's settings, its load included.

| Model | Answer | Sampling, a step | Peak VRAM | PSNR against the reference |
|---|---|---|---|---|
| FLUX.3 Image Klein, 16 steps | 84.5 s | 68.12 s, 4.3 s | 21305 MiB | 22.4 dB, warmer |
| Qwen-Image 2.1, 20 steps | 484.8 s | 464.48 s, 22.7 s | 22773 MiB | 16.0 dB, brighter and more magenta |
| Fibo 2.0 Dev, 50 steps | 1605.0 s | 1585.15 s, 31.7 s | 22927 MiB | 25.5 dB |

- Each added the scarf and kept the scene. The user's verdict by eye: all three change the
  colours; Fibo's stays the closest but its scarf is the worst made; FLUX's is the most
  beautiful, its colours much changed.
- An edit's step costs more than a generation's at the same size, 3.2, 8.7 and 11.7 s at
  2048×2048: the reference's tokens join the image's. Fibo's preset scales a single reference to
  the output's size (`docs/fibo2.md`).
- Qwen-Image 2.1 keeps the reference's and the prompt's keys and values in a prefix cache
  (`docs/qwen_image_2.1.md`). At 2048×2048, the cache did not fit: sd.cpp filled the GPU, then
  released it and sampled without it ("insufficient memory for prefix caching; retrying without
  it"). Without the cache (`--model-args qwen_image_2_1_prefix_cache=false`), the same edit
  peaks at 18211 MiB at the same speed, and a generation's step at 2048×2048 takes 9.27 s
  against 8.66.
- `--max-vram`, a "per-device budget in GiB for managed weights and runner buffers", bounds that
  cache: at 19, the edit peaks at 20075 MiB. It does not bound a generation at 4096×4096, which
  holds 21487 MiB through its sampling.
- Qwen-Image 2.1's generation at 4096×4096 holds 21183 MiB through its sampling with the fox's
  prompt and its sign, 21449 with the projector, against 20154 with the shorter prompt of the
  table above.

Decided on 2026-10-30 (the user): Qwen-Image 2.1's `vram_mib` is its edit's peak, 22773 MiB,
its prefix cache kept, so that it runs alone, as the two others do. It replaces its budget of
20170 MiB above, which let whisper large-v3-turbo run beside it. Set aside: the cache turned off
and a budget of 21449 MiB, which runs alone too, for 7 % more time a step; `--max-vram`, which
does not bound the generation.

**The budgets measured again** on 2026-11-14 at `master-1098-b521db4`, built with CUDA 13.5,
through the gateway: every model unloaded first, NVML's memory sampled every 100 ms from idle to
the answer, the samples within a second of another process on the GPU left out (`nvidia-smi
pmon`). A 4096×4096 image at 4 steps, and the edit above at each model's own steps, its load
included:

| Model | 4096×4096 | Edit, 2048×2048 | `vram_mib` |
|---|---|---|---|
| FLUX.3 Image Klein | 138.6 s, 21909 MiB | 77.9 s, 19643 MiB | 21909 |
| Qwen-Image 2.1 | 346.8 s, 23126 MiB | 483.3 s, 23771 MiB | 23771 |
| Fibo 2.0 Dev | 420.6 s, 23859 MiB | 1562.2 s, 23475 MiB | 23859 |

FLUX's peaks fell by 1475 and 1662 MiB since 2026-10-30; Qwen-Image's edit rose by 998 MiB,
Fibo's generation by 345 and its edit by 548. Qwen-Image's and Fibo's budgets exceed the
gateway's pool, 23019 MiB under driver 620.70.06, and take all of it; FLUX's leaves 1110 MiB,
less than any other model's: each image model still runs alone.

**The budgets at `master-1203-da1c031`**, measured on 2026-12-07 the same way, through the
gateway, phase 1's 4096×4096 at 4 steps beside them:

| Model | 4096×4096 | Edit, 2048×2048 | `vram_mib` |
|---|---|---|---|
| FLUX.3 Image Klein | 22745 MiB, phase 1; on the F16 encoder, 142.5 s, 21851 MiB | 102.0 s, 14687 MiB; on the F16 encoder, 79.8 s, 14695 MiB | 22745 |
| Qwen-Image 2.1, no guidance | 248.5 s, 21549 MiB; 23545 at the guidance of 6.0 | 317.5 s at 40 steps, 23273 MiB | 23273 |
| Fibo 2.0 Dev | 23499 MiB, phase 1 | refused in 16.6 s, 7707 MiB; at 2016×2016 and 4 steps, 184.3 s, 23475 MiB | 23499 |

Each edit added the scarf and kept the scene.

An edit from the command line, the key on curl's standard input:

```bash
printf 'Authorization: Bearer %s\n' "$(cat ~/.local/state/ai-ctl/api-key)" |
  curl -s -H @- http://127.0.0.1:8080/v1/images/edits \
    -F model=flux-3-image-klein -F 'prompt=…' -F size=2048x2048 -F response_format=b64_json \
    -F 'image=@reference.png;type=image/png' |
  jq -r '.data[0].b64_json' | base64 -d > edit.png
```

## Decisions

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

### 2026-12-07 — Every model phase 1 kept is served, and use chooses among them

Decided by the user on 2026-12-07, in the roadmap `image-video-models`: "le but ici est de faire
des bench, de vérifier que tout passe bien, une fois que c'est validé, que l'on a des metrics qui
mesurent les models et que tout est en place, le choix peut se faire à la réelle utilisation des
models vu qu'ils ne coutent pas plus cher". The 16 image and three video models phase 1 kept are
each one more entry on the same backend, loaded alone when a request names it (§1).

- Set aside: the studio's blind grading of the models on its own briefs, then a decision of the
  models to keep before their adoption; the calendar was tight, and a model served costs its disk
  alone while no request names it.
- Facts: phase 1's short pass, 16 image models on five prompts and four video models on four
  briefs, ranked blind by the user on 2026-12-06 and 2026-12-07 (§1).
- Revisit: when a model is never asked for, or a newer model of a family replaces it.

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
  conversion, run and reading, and Phase 0 of the `audio-image-backends` roadmap, whose report
  records the first three's commands, probes and measures.
- Each model's repository at the commit §3 pins, through the Hugging Face API
  (`/api/models/<repo>` and `paths-info`), read on 2026-10-20, 2026-10-29 and 2026-12-05 to
  2026-12-06; its publisher's code and card, read on 2026-12-07 at the commits phase 2's report
  names.
- stable-diffusion.cpp at `master-1203-da1c031`: each model's page under `docs/`, `docs/models/ltx2.md`;
  its issue #2220, read on 2026-12-07; at `master-1024-77b72a2` and `master-975-95b3090`, the pages
  the first three cite.
- Fibo 2.0 Dev's model card, `briaai/Fibo-2.0-dev` at `72415bd0`: the architecture, the licence,
  the settings and the negative prompt.

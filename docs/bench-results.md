# Bench Results: Local LLMs On A 24 GB Laptop

What ai-ctl measured in December 2026 of local models on Basalt, Strata and llama.cpp: the quality of their work, their
speed and the RAM they take, with the method and its limits. The choice these figures led to is in
[stack.md](stack.md#decisions); how `ai-ctl bench run` measures the stack it serves is in [bench.md](bench.md).

---

## What Comes Out

- **Quality separates few pairs.** Eleven of the fourteen of the final pass score 84 to 93 on 100. One pass is a rough measure:
  Qwen3.8-27B on llama.cpp, on the same build and file, scored 78, 91 and 89 over three passes, the tasks with an
  image left out.
- **Speed does.** At 8K, Qwen4-35B-A3B decodes at 320 tokens a second on Basalt in its NVFP4 pack, and Qwen3.8-27B at 79 on llama.cpp.
- **RAM does too.** Qwen3.8-Flash-Next, larger than the card, holds 28 to 32 GiB, as does the 8-bit pack of Qwen4-35B-A3B. Every other
  pair of the final pass holds 2 to 19.

## The Machine

An RTX 5090 Laptop with 24 GB of VRAM, a Core Ultra 9 275HX, 64 GB of DDR5 and Fedora 44. Each engine ran alone behind
llama-swap v277, with a context of 98,304 tokens and one request at a time, the KV cache in 8 bits where the engine has it.
Each drafted tokens in its own way. The reasoning effort was `medium` for Qwen3.8 and `high` for Qwen4.

## The Final Pass

From 2026-12-13 to 2026-12-15, at night, after a reboot, on mains power, with nothing large running beside and each engine held
to 36 GiB of RAM.

| Model | File | Engine | Quality | Without image tasks | Hours | Decode 8K | Decode 40K | Prefill 8K | Prefill 40K | RAM, GiB |
|---|---|---|---|---|---|---|---|---|---|---|
| Qwen4-35B-A3B | NVFP4 pack, 34.4 GB | Basalt 0.7.3 | 93.1 | 94.1 | 1.15 | 319.5 | 284.4 | 15,517 | 15,356 | 15.1 |
| Qwen3.8-27B | QUASAR NVFP4 pack, 21.1 GB | Basalt 0.7.3 | 88.7 (23 tasks) | 88.9 | 1.55 | 153.6 | 109.6 | 6,076 | 5,370 | 6.1 |
| Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp 1.1.1 | 88.3 | 88.7 | 3.72 | 79.2 | 63.1 | 1,757 | 1,530 | 5.7 |
| Qwen4-35B-A3B | Unsloth UD-IQ4_XS, 20.5 GB, MTP | llama.cpp 1.1.1 | 80.4 | 80.1 | 1.21 | 184.4 | 154.5 | 5,228 | 4,713 | 3.6 |
| Qwen4-35B-A3B | MXFP8 pack, 61.9 GB | Basalt 0.7.3 | 88.8 | 89.0 | 1.18 | 419.4 | 239.5 | 10,778 | 9,607 | 32.4 |
| Qwen4-35B-A3B | ISTA-DASLab IQ2_S, 13.4 GB | Strata 0.1.79 | 88.1 | 89.0 | 0.64 | 333.8 | 296.9 | 6,017 | 6,429 | 14.9 |
| Qwen4-35B-A3B | ISTA-DASLab IQ3_XXS, 15.5 GB | Strata 0.1.79 | 92.6 | 93.5 | 0.86 | 293.5 | 247.8 | 6,163 | 6,539 | 18.3 |
| Qwen4-35B-A3B | ISTA-DASLab IQ3_S, 16.6 GB | Strata 0.1.79 | 85.5 | 85.0 | 0.97 | 272.1 | 234.4 | 6,185 | 6,467 | 19.3 |
| Qwen4-35B-A3B | Balanced pack v2, 22.6 GB | Strata 0.1.79 | 86.4 | 86.0 | 1.94 | 136.8 | 127.5 | 3,399 | 3,357 | 2.4 |
| Qwen4-35B-A3B | Balanced pack v3, 24.9 GB | Strata 0.1.79 | 85.5 (23 tasks) | 85.6 | 1.28 | 183.0 | 170.4 | 4,336 | 4,506 | 7.1 |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, converted | Basalt 0.7.3 | 84.7 | 85.5 | 0.67 | 207.6 | 216.1 | 4,517 | 4,696 | 32.0 |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, converted | Basalt 0.7.3 | 77.1 | 76.7 | 1.07 | 172.9 | 157.0 | 4,581 | 2,788 | 32.2 |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, 39.2 GB | Strata 0.1.73 | 81.3 | 80.8 | 1.17 | 154.6 | 136.1 | 3,301 | 3,654 | 28.0 |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, 47.0 GB | Strata 0.1.73 | 85.6 (21 tasks) | 87.2 | 1.53 | 91.1 | 90.1 | 2,060 | 3,296 | 30.4 |

- **Quality**: the mean score on 100 over 24 tasks, one run each, fewer where the cell says so. "Hours" is how long those runs took.
- **Decode and prefill**: tokens per second at prompts of 8K and 40K tokens, medians of three requests.
- **RAM**: the most memory the engine's processes held for themselves, file cache left out.
- **File sizes do not compare across engines.** Basalt's packs of Qwen4-35B-A3B hold everything, their n-gram table included. The other
  files of Qwen4-35B-A3B and Flash-Next are given without that table, 11.5 to 28.8 GB more. Every engine reads it from the SSD.
- Qwen4-35B-A3B on llama.cpp was timed on 2026-12-09, and the three Basalt pairs that keep experts in RAM on 2026-12-14.

### By Task

The tasks come from real work and are numbered, not described. A dash is a run that does not count: never made, or cut short by a
crash of the test harness and not made again.

| Pair | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 | 21 | 22 | 23 | 24 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Qwen4-35B-A3B, NVFP4 pack, Basalt | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 40 | 89 | 84 | 100 | 100 | 100 | 100 | 100 | 67 | 100 | 100 | 80 | 100 | 100 | 75 | 100 |
| Qwen3.8-27B, QUASAR NVFP4 pack, Basalt | 100 | 100 | 100 | 100 | 99 | 100 | – | 97 | 40 | 89 | 86 | 95 | 100 | 100 | 100 | 100 | 67 | 100 | 80 | 80 | 100 | 100 | 25 | 75 |
| Qwen3.8-27B, Unsloth UD-Q4_K_M, llama.cpp | 100 | 100 | 80 | 100 | 100 | 100 | 100 | 100 | 0 | 100 | 88 | 100 | 90 | 100 | 100 | 100 | 67 | 100 | 80 | 80 | 100 | 100 | 50 | 85 |
| Qwen4-35B-A3B, Unsloth UD-IQ4_XS, llama.cpp | 100 | 100 | 100 | 100 | 92 | 100 | 0 | 98 | 0 | 89 | 88 | 95 | 100 | 92 | 100 | 100 | 67 | 100 | 100 | 0 | 100 | 100 | 25 | 85 |
| Qwen4-35B-A3B, MXFP8 pack, Basalt | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 100 | 20 | 89 | 96 | 100 | 100 | 100 | 100 | 100 | 67 | 100 | 80 | 80 | 100 | 100 | 0 | 100 |
| Qwen4-35B-A3B, ISTA-DASLab IQ2_S, Strata | 100 | 100 | 100 | 92 | 100 | 100 | 98 | 0 | 60 | 89 | 80 | 90 | 80 | 100 | 100 | 100 | 67 | 100 | 100 | 100 | 100 | 100 | 75 | 85 |
| Qwen4-35B-A3B, ISTA-DASLab IQ3_XXS, Strata | 100 | 100 | 100 | 100 | 100 | 100 | 96 | 100 | 40 | 89 | 96 | 100 | 100 | 100 | 100 | 100 | 67 | 100 | 100 | 100 | 100 | 100 | 50 | 85 |
| Qwen4-35B-A3B, ISTA-DASLab IQ3_S, Strata | 100 | 100 | 100 | 100 | 100 | 100 | 98 | 95 | 40 | 89 | 88 | 100 | 100 | 0 | 100 | 80 | 67 | 100 | 80 | 80 | 100 | 100 | 50 | 85 |
| Qwen4-35B-A3B, Balanced pack v2, Strata | 100 | 100 | 100 | 100 | 100 | 100 | 98 | 98 | 40 | 89 | 98 | 90 | 100 | 83 | 100 | 100 | 67 | 100 | 80 | 0 | 100 | 70 | 75 | 85 |
| Qwen4-35B-A3B, Balanced pack v3, Strata | 100 | 100 | 100 | 0 | 100 | – | 100 | 97 | 60 | 100 | 89 | 95 | 70 | 25 | 100 | 76 | 67 | 100 | 100 | 100 | 100 | 100 | 75 | 100 |
| Qwen3.8-Flash-Next, ISTA-DASLab IQ2_XS, Basalt | 100 | 100 | 100 | 100 | 100 | 100 | 95 | 98 | 60 | 100 | 91 | 95 | 100 | 100 | 80 | 100 | 67 | 67 | 100 | 100 | 60 | 90 | 0 | 30 |
| Qwen3.8-Flash-Next, ISTA-DASLab IQ3_XXS, Basalt | 88 | 100 | 100 | 100 | 100 | 100 | 98 | 100 | 20 | 100 | 96 | 90 | 0 | 100 | 0 | 80 | 67 | 67 | 100 | 80 | 100 | 70 | 25 | 70 |
| Qwen3.8-Flash-Next, ISTA-DASLab IQ2_XS, Strata | 100 | 100 | 100 | 100 | 100 | 100 | 5 | 98 | 20 | 100 | 80 | 100 | 90 | 100 | 100 | 80 | 67 | 100 | 80 | 100 | 60 | 60 | 25 | 85 |
| Qwen3.8-Flash-Next, ISTA-DASLab IQ3_XXS, Strata | 100 | 100 | 100 | 100 | 100 | 100 | 96 | – | 40 | 100 | 80 | 90 | 100 | 100 | 0 | 80 | 67 | 67 | 80 | 100 | 100 | 100 | – | – |

## Memory Limits

A pair was refused when its processes held more than 36 GiB, when it read more than 1 MiB from the SSD per token written, or
when the swap grew by more than 256 MiB over its load. The speeds of the refused pairs are published all the same. The last reading of each pair:

| Model | File | Engine | RAM, GiB | SSD, MiB per token | Refused for |
|---|---|---|---|---|---|
| Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, 39.2 GB | Strata | 28.0 | 0.076 | – |
| Qwen3.8-Flash-Next | Unsloth UD-IQ3_XXS, converted | Basalt | 34.1 | 8.887 | too much read from the SSD |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, 47.0 GB | Strata | 30.4 | 0.498 | – |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ3_S | Strata | 32.6 | 11.264 | too much read from the SSD |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, converted | Basalt | 32.0 | 0.038 | – |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, converted | Basalt | 32.2 | 0.039 | – |
| Qwen3.8-Flash-Next | ISTA-DASLab IQ3_S, converted | Basalt | 34.8 | 7.846 | too much read from the SSD |
| Qwen3.8-27B | QUASAR NVFP4 pack, 21.1 GB | Basalt | 6.1 | 0.000 | – |
| Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 5.7 | 0.000 | – |
| Qwen3.6-35B-A3B | Unsloth UD-IQ4_XS | llama.cpp | 3.4 | 0.004 | pushed the desktop into the swap |
| Qwen4-35B-A3B | NVFP4 pack, 34.4 GB | Basalt | 15.1 | 0.026 | – |
| Qwen4-35B-A3B | ISTA-DASLab IQ2_S, 13.4 GB | Strata | 14.9 | 0.002 | – |
| Qwen4-35B-A3B | ISTA-DASLab IQ3_XXS, 15.5 GB | Strata | 18.3 | 0.007 | – |
| Qwen4-35B-A3B | ISTA-DASLab IQ3_S, 16.6 GB | Strata | 19.3 | 0.010 | – |
| Qwen4-35B-A3B | Unsloth UD-IQ4_XS, 20.5 GB, MTP | llama.cpp | 3.6 | 0.023 | pushed the desktop into the swap |
| Qwen4-35B-A3B | MXFP8 pack, 61.9 GB | Basalt | 32.4 | 0.000 | – |
| Qwen4-35B-A3B | Balanced pack v2, 22.6 GB | Strata | 2.4 | 0.037 | – |
| Qwen4-35B-A3B | Balanced pack v3, 24.9 GB | Strata | 7.1 | 0.019 | – |

The pairs refused for the swap hold little themselves: they were timed on a machine in use, and the refusal says more of its
state than of them.

## How It Was Measured

**Quality.** Each task is given to the model as a user would give it: one chat request, or an agent, OpenCode, working in a
sandbox with no network. A script grades what it leaves, by hidden tests or known answers; no model and no eye judges. A run
stopped at its limit is graded on what it left. The tasks come in two halves, and the total is the mean of the two, each the
mean of its categories.

**Speed.** 512 tokens are generated after a prompt no cache holds. The files leave the page cache before each load, and
unmeasured requests come first, until two agree within 15 %. Decode is counted after the first token, prefill up to it.

## Earlier Passes

On earlier versions of the engines and files. The two tasks that show an image failed on 2026-12-08 on the engines then run
without vision, hence the column that leaves them out. A pass of 4 tasks compares with nothing.

| Date | Model | File | Engine | Tasks | Quality | Without image tasks | Hours | Conditions |
|---|---|---|---|---|---|---|---|---|
| 2026-12-02 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | llama.cpp | 24 | 87.8 | 89.3 | 9.38 | machine in use |
| 2026-12-02 | Qwen3.8-27B | Unsloth UD-Q4_K_M, earlier upload | llama.cpp 1.0.0 | 24 | 84.8 | 84.3 | 3.73 | machine in use |
| 2026-12-02 | Qwen3.8-Flash-Next | Unsloth UD-IQ3_XXS | llama.cpp | 24 | 83.4 | 83.1 | 3.95 | machine in use |
| 2026-12-04 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS, converted | Basalt | 4 | 98.5 | 98.5 | 1.29 | machine in use |
| 2026-12-04 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | llama.cpp | 24 | 84.5 | 83.8 | 26.21 | machine in use |
| 2026-12-08 | Qwen4-35B-A3B | Unsloth UD-IQ4_XS, 20.5 GB, MTP | llama.cpp | 24 | 89.2 | 89.8 | 2.16 | machine in use, swap full |
| 2026-12-08 | Qwen3.8-27B | QUASAR NVFP4 pack, 21.1 GB | Basalt | 24 | 87.2 | 95.3 | 3.20 | machine in use, swap full |
| 2026-12-08 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, 39.2 GB | Strata | 24 | 80.6 | 87.9 | 1.01 | machine in use, swap full |
| 2026-12-08 | Qwen4-35B-A3B | Balanced pack v2, 22.6 GB | Strata | 24 | 79.3 | 86.3 | 3.13 | machine in use, swap full |
| 2026-12-08 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 24 | 78.5 | 77.7 | 4.73 | machine in use, swap full |
| 2026-12-08 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, 47.0 GB | Strata | 24 | 76.0 | 82.0 | 1.83 | machine in use, swap full |
| 2026-12-08 | Qwen4-35B-A3B | NVFP4 pack, 34.4 GB | Basalt | 24 | 74.6 | 81.1 | 1.39 | machine in use, swap full |
| 2026-12-08 | Qwen3.6-35B-A3B | Unsloth UD-IQ4_XS | llama.cpp | 24 | 54.2 | 53.8 | 2.02 | machine in use, swap full |
| 2026-12-09 | Qwen4-35B-A3B | NVFP4 pack, 34.4 GB | Basalt | 4 | 96.7 | 96.7 | 0.10 | machine in use |
| 2026-12-09 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 24 | 90.4 | 91.2 | 3.69 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | ISTA-DASLab IQ2_S, 13.4 GB | Strata | 24 | 89.6 | 90.1 | 0.88 | machine in use |

On 2026-12-09, two pairs also ran 41 further tasks, one run each. Over the 65, Qwen3.8-27B on llama.cpp scored 89.0 and Qwen4-35B-A3B in
ISTA-DASLab's IQ2_S on Strata 86.2.

## Every Speed Batch

In tokens per second, medians of the requests counted. Figures compare within one date and one set of conditions only.

| Date | Model | File | Engine | Requests | Decode 8K | Decode 40K | Prefill 8K | Prefill 40K | Conditions |
|---|---|---|---|---|---|---|---|---|---|
| 2026-12-03 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | llama.cpp | 3 | 8.7 | 8.3 | 57 | 117 | RAM not bounded |
| 2026-12-03 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | ik_llama.cpp | 3 | 6.1 | 6.8 | 20 | 19 | RAM not bounded |
| 2026-12-03 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS, converted | Basalt | 3 | 60.1 | 56.1 | 933 | 2,248 | RAM not bounded |
| 2026-12-03 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | Strata | 3 | 56.6 | 61.1 | 1,977 | 2,997 | RAM not bounded |
| 2026-12-04 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | Strata | 3 | 34.9 | 44.5 | 1,020 | 1,282 | experts held to 24 GiB of RAM |
| 2026-12-04 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | Strata | 3 | 42.4 | 35.6 | 1,365 | 1,687 | experts held to 24 GiB, the engine to 36 |
| 2026-12-04 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS, converted | Basalt | 1 | 18.6 | 17.0 | 745 | 1,507 | experts held to 24 GiB, the engine to 36 |
| 2026-12-04 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS, converted | Basalt | 3 | 21.3 | 22.6 | 784 | 1,614 | experts held to 28 GiB, the engine to 36 |
| 2026-12-04 | Qwen3.8-Flash-Next | Unsloth UD-IQ4_XS | Strata | 2 | 44.1 | 40.0 | 1,329 | 1,848 | the same as 24 and 36, while a program takes 8 GiB of RAM |
| 2026-12-07 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 3 | 66.6 | 54.0 | 1,757 | 1,538 | machine in use, swap full |
| 2026-12-07 | Qwen3.6-35B-A3B | Unsloth UD-IQ4_XS | llama.cpp | 3 | 139.2 | 118.8 | 6,631 | 5,960 | machine in use, swap full |
| 2026-12-07 | Qwen4-35B-A3B | Unsloth UD-IQ4_XS, 20.5 GB, MTP | llama.cpp | 3 | 141.9 | 130.1 | 5,027 | 4,549 | machine in use, swap full |
| 2026-12-07 | Qwen4-35B-A3B | Balanced pack v2, 22.6 GB | Strata | 3 | 104.5 | 112.1 | 3,301 | 3,251 | machine in use, swap full |
| 2026-12-07 | Qwen4-35B-A3B | NVFP4 pack, 34.4 GB | Basalt | 3 | 205.6 | 219.8 | 15,203 | 14,816 | machine in use, swap full |
| 2026-12-07 | Qwen3.8-27B | QUASAR NVFP4 pack, 21.1 GB | Basalt | 3 | 112.2 | 97.2 | 6,811 | 5,568 | machine in use, swap full |
| 2026-12-07 | Qwen3.8-Flash-Next | Unsloth UD-IQ3_XXS, converted | Basalt | 3 | 78.3 | 50.5 | 1,204 | 2,554 | machine in use, swap full |
| 2026-12-07 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, 39.2 GB | Strata | 3 | 116.1 | 121.6 | 3,357 | 3,589 | machine in use, swap full |
| 2026-12-07 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, 47.0 GB | Strata | 3 | 100.8 | 91.6 | 2,355 | 3,365 | machine in use, swap full |
| 2026-12-09 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 3 | 81.3 | 65.3 | 1,763 | 1,535 | machine in use |
| 2026-12-09 | Qwen3.8-27B | QUASAR NVFP4 pack, 21.1 GB | Basalt | 3 | 158.9 | 107.8 | 6,105 | 5,390 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | Unsloth UD-IQ4_XS, 20.5 GB, MTP | llama.cpp | 3 | 184.4 | 154.5 | 5,228 | 4,713 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | Balanced pack v2, 22.6 GB | Strata | 3 | 142.4 | 135.9 | 3,391 | 3,343 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | NVFP4 pack, 34.4 GB | Basalt | 3 | 293.5 | 360.7 | 15,530 | 15,915 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | MXFP8 pack, 61.9 GB | Basalt | 3 | 256.5 | 323.6 | 10,986 | 9,876 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | ISTA-DASLab IQ2_S, 13.4 GB | Strata | 3 | 303.1 | 273.7 | 6,075 | 6,442 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | ISTA-DASLab IQ3_XXS, 15.5 GB | Strata | 3 | 272.4 | 224.0 | 6,161 | 6,533 | machine in use |
| 2026-12-09 | Qwen4-35B-A3B | ISTA-DASLab IQ3_S, 16.6 GB | Strata | 3 | 231.2 | 237.3 | 6,190 | 6,465 | machine in use |
| 2026-12-09 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, 39.2 GB | Strata | 3 | 143.7 | 130.3 | 3,272 | 3,642 | machine in use |
| 2026-12-09 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, 47.0 GB | Strata | 3 | 98.8 | 92.3 | 2,124 | 3,308 | machine in use |
| 2026-12-09 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_S | Strata | 3 | 59.8 | 63.4 | 1,735 | 2,384 | machine in use |
| 2026-12-09 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, converted | Basalt | 3 | 230.7 | 213.1 | 4,412 | 4,702 | machine in use |
| 2026-12-09 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, converted | Basalt | 3 | 180.6 | 159.3 | 4,441 | 3,335 | machine in use |
| 2026-12-09 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_S, converted | Basalt | 3 | 87.2 | 47.9 | 1,203 | 2,600 | machine in use |
| 2026-12-09 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, 39.2 GB | Strata | 1 | 138.6 | 129.0 | 3,444 | 3,666 | beside a 16 GiB virtual machine |
| 2026-12-09 | Qwen4-35B-A3B | MXFP8 pack, 61.9 GB | Basalt | 1 | 234.6 | 334.9 | 10,769 | 9,781 | beside a 16 GiB virtual machine |
| 2026-12-12 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 1 | 66.9 | 53.9 | 1,532 | 1,343 | since an unplugging, no reboot |
| 2026-12-12 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 1 | 83.0 | 64.3 | 1,753 | 1,528 | after a reboot |
| 2026-12-12 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 1 | 35.4 | 29.2 | 787 | 683 | on battery |
| 2026-12-12 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 1 | 72.2 | 53.4 | 1,750 | 1,538 | plugged in again, no reboot |
| 2026-12-13 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 1 | 82.8 | 65.6 | 1,764 | 1,534 | night, after a reboot |
| 2026-12-13 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 3 | 79.2 | 63.1 | 1,757 | 1,530 | night, after a reboot |
| 2026-12-13 | Qwen3.8-27B | QUASAR NVFP4 pack, 21.1 GB | Basalt | 3 | 153.6 | 109.6 | 6,076 | 5,370 | night, after a reboot |
| 2026-12-13 | Qwen4-35B-A3B | NVFP4 pack, 34.4 GB | Basalt | 3 | 319.5 | 284.4 | 15,517 | 15,356 | night, after a reboot |
| 2026-12-13 | Qwen4-35B-A3B | MXFP8 pack, 61.9 GB | Basalt | 3 | 274.1 | 230.9 | 10,962 | 9,646 | night, after a reboot |
| 2026-12-13 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, converted | Basalt | 3 | 213.7 | 212.6 | 4,532 | 4,708 | night, after a reboot |
| 2026-12-13 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, converted | Basalt | 3 | 167.7 | 156.8 | 4,583 | 3,363 | night, after a reboot |
| 2026-12-13 | Qwen4-35B-A3B | Balanced pack v2, 22.6 GB | Strata | 3 | 136.8 | 127.5 | 3,399 | 3,357 | night, after a reboot |
| 2026-12-13 | Qwen4-35B-A3B | Balanced pack v3, 24.9 GB | Strata | 3 | 183.0 | 170.4 | 4,336 | 4,506 | night, after a reboot |
| 2026-12-13 | Qwen4-35B-A3B | ISTA-DASLab IQ2_S, 13.4 GB | Strata | 3 | 333.8 | 296.9 | 6,017 | 6,429 | night, after a reboot |
| 2026-12-13 | Qwen4-35B-A3B | ISTA-DASLab IQ3_XXS, 15.5 GB | Strata | 3 | 293.5 | 247.8 | 6,163 | 6,539 | night, after a reboot |
| 2026-12-13 | Qwen4-35B-A3B | ISTA-DASLab IQ3_S, 16.6 GB | Strata | 3 | 272.1 | 234.4 | 6,185 | 6,467 | night, after a reboot |
| 2026-12-13 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, 39.2 GB | Strata | 3 | 154.6 | 136.1 | 3,301 | 3,654 | night, after a reboot |
| 2026-12-13 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, 47.0 GB | Strata | 3 | 91.1 | 90.1 | 2,060 | 3,296 | night, after a reboot |
| 2026-12-14 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 1 | 81.2 | 66.4 | 1,764 | 1,536 | night, after a reboot |
| 2026-12-14 | Qwen3.8-27B | Unsloth UD-Q4_K_M, 16.6 GB, MTP | llama.cpp | 3 | 80.8 | 64.5 | 1,756 | 1,527 | night, after a reboot, experts in RAM, if any, held to 26 GiB |
| 2026-12-14 | Qwen4-35B-A3B | MXFP8 pack, 61.9 GB | Basalt | 3 | 419.4 | 239.5 | 10,778 | 9,607 | night, after a reboot, experts in RAM, if any, held to 26 GiB |
| 2026-12-14 | Qwen3.8-Flash-Next | ISTA-DASLab IQ2_XS, converted | Basalt | 3 | 207.6 | 216.1 | 4,517 | 4,696 | night, after a reboot, experts in RAM, if any, held to 26 GiB |
| 2026-12-14 | Qwen3.8-Flash-Next | ISTA-DASLab IQ3_XXS, converted | Basalt | 3 | 172.9 | 157.0 | 4,581 | 2,788 | night, after a reboot, experts in RAM, if any, held to 26 GiB |

**Unplugging the laptop slows it until a reboot.** The rows of 2026-12-12 show it: the GPU's memory stays at 9,001 MHz, from
14,001, after the laptop is plugged in again, until the machine restarts.

## What These Results Do Not Say

- One run a task cannot rank close pairs, and the tasks are one person's work.
- No hosted model ran them, so nothing here compares a local model to one.
- Each pair joins a model, a file and an engine: no column judges an engine alone.
- Stability was not measured. Basalt crashed once, with 28 GiB of experts in RAM, and not in the next night's tasks, held to 26.
- Trials of the bench itself are left out, as are the runs voided by a power cut or a crash of the harness.

## Sources

- [llama.cpp](https://github.com/ggml-org/llama.cpp), [Basalt](https://github.com/jesdga95/basalt),
  [Strata](https://github.com/Niko1221/Strata), [ik_llama.cpp](https://github.com/ikawrakow/ik_llama.cpp),
  [llama-swap](https://github.com/mostlygeek/llama-swap)

# LLM Engines

The engines ai-ctl builds natively and serves through llama-swap for its chat models, llama.cpp
serving its models that embed too. The stack as
a whole — the engines, the gateway's common settings and the clients — is in
[stack.md](../stack.md), and a model's way into the inventory in [models.md](../models.md).

## Documents

- [LLM: Basalt](basalt.md) — Basalt's `basalt serve`, on an RTX 50 alone: the engine, its build, memory, readiness and failures, its arguments and settings behind the gateway, with sources; read it before touching Basalt, its recipe, its kind or its models' entries.
- [LLM: llama.cpp](llama-cpp.md) — llama.cpp's `llama-server`, on every card: what it brings, its native build or official image, its arguments and settings behind the gateway, with sources; read it before touching llama.cpp, its recipe, its images or its models' entries.

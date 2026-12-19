# LLM Engines

The engines ai-ctl builds natively and serves through llama-swap for its chat models. The stack as
a whole — the models, their budgets, the gateway's common settings and the clients — is in
[stack.md](../stack.md).

## Documents

- [LLM: Basalt](basalt.md) — Basalt's `basalt serve`: the engine, its build, memory, readiness and failures, its arguments and settings behind the gateway, with sources; read it before touching Basalt, its recipe, its kind or its models' entries.
- [LLM: llama.cpp](llama-cpp.md) — llama.cpp's `llama-server`: why it, against vLLM and SGLang, its native build or official image, the 27B's VRAM budget, its arguments and settings behind the gateway, what it does natively, the decision on its releases, with sources; read it before touching llama.cpp, its recipe, its images or its models' entries.

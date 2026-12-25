# GPU

How the one GPU and the machine's RAM are shared between the backends.

## Documents

- [GPU Arbitration: llama-swap](llama-swap.md) — How the GPU is shared: llama-swap as the only arbiter, ai-ctl and the clients around it, the backends served, several models per use, what each model declares it can do, why llama-swap, and what it does that ai-ctl relies on; read it before touching a backend, the gateway or VRAM.
- [The Machine's RAM: the Guard](ram.md) — What checks a model's RAM before it starts, the scope and the limit its server runs in, and what a refusal looks like; read it before touching the guard, `ram_mib` or `ram_reserve_mib`.

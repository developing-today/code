# NVIDIA NIM (build.nvidia.com)

- **Org:** NVIDIA
- **Group:** ai-inference-and-apis
- **What it is:** NVIDIA's hosted API catalog: 100+ models (Nemotron family, DeepSeek, Llama, Qwen and more) served as NIM inference microservices on NVIDIA's DGX Cloud behind one OpenAI-compatible endpoint (integrate.api.nvidia.com/v1).
- **Offerings:** Free prototyping API for NVIDIA Developer Program members; the same NIM containers can be self-hosted, and production use runs under an NVIDIA AI Enterprise licence (a free 90-day AI Enterprise trial exists).
- **Free / trial / eval:** All catalog models are free to prototype with — no credit card, no per-token billing; access is governed by per-model rate limits (commonly around 40 requests/minute; NVIDIA does not publish exact figures). Note: the old system of 1,000 signup credits was removed in September 2025, so guides still promising credits are stale.
- **Value today:** High — the broadest free inference catalog available anywhere, including frontier open models with up to 1M-token context, behind the standard OpenAI wire format. It is the natural free overflow route for agent and eval workloads that fit prototyping terms.
- **Watch / caveats:** The free tier is scoped to prototyping, development, research and testing — commercial production needs the AI Enterprise licence. Rate limits are unpublished and vary by model, and signup may ask for phone verification.
- **Sources:** https://klymentiev.com/blog/nvidia-nim-free-credits ; https://www.ayautomate.com/free-models/nvidia-nim

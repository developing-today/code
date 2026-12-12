# Qwen3.7 Flash

- **Org:** Alibaba (Qwen team)
- **Group:** frontier-models
- **What it is:** The fast, cheap tier of Alibaba's Qwen3.7 family: a proprietary vision-language reasoning model (text, image and video in; text out) with a 1M-token context window, released July 2026 (QwenCloud changelog July 25; listed on OpenRouter July 27).
- **Offerings:** API-only — no weights, no Hugging Face repo, no self-hosting. Sold via Alibaba's QwenCloud/Model Studio API (model id `qwen3.7-flash`) and resold by ~15 aggregators including OpenRouter. Tiered API pricing by prompt size: $0.03/$0.13 per 1M input/output tokens under 32K context, rising to $0.10/$0.40 (32K–256K) and $0.20/$0.80 (256K–1M). Up to 131K output tokens; tool calling and structured output supported.
- **Free / trial / eval:** No standing free tier verified. Alibaba Cloud Model Studio has historically offered new-user free quotas for Qwen models, but a current free quota for this specific model was not confirmed from a source — UNVERIFIED.
- **Value today:** Mixed — at $0.03/M input it is among the cheapest multimodal reasoning APIs anywhere, with a genuinely useful 1M context; good value for high-volume vision+reasoning workloads today. Value is capped by closed weights (no self-host escape hatch), mid-pack vision benchmark results (61.7% average, 22nd of 23 on Roboflow's Vision Evals), and the fact that Qwen3.8 Flash already superseded it on August 26, 2026 — new adopters should price the 3.8 first.
- **Watch / caveats:** The whole Qwen3.7 line (Flash/Plus/Max) is closed-weight, a break from Qwen's open-weight tradition — factor lock-in into any adoption. Release-date reporting varies (July 15 vs 21 vs 25/27) because Alibaba announced it only via a changelog paragraph.
- **Sources:** https://openrouter.ai/qwen/qwen3.7-flash ; https://llmmodels.org/models/qwen3-7-flash/ ; https://www.spheron.network/blog/qwen3-7-flash-gpu-requirements/

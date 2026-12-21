# Cerebras Inference

- **Org:** Cerebras Systems
- **Group:** ai-inference-and-apis
- **What it is:** LLM inference served on Cerebras wafer-scale chips through an OpenAI-compatible API, sold on raw speed (its pricing page lists gpt-oss-120b at roughly 3,000 tokens/second).
- **Offerings:** Free Trial; Developer pay-as-you-go (gpt-oss-120b $0.35 input / $0.75 output per 1M tokens; qwen-3.8-27b $0.99 / $1.49); Enterprise dedicated capacity.
- **Free / trial / eval:** A one-time $5 promotional credit granted after adding a verified payment method, expiring 30 days after grant, usable across all public models. Trial rate limits are tight (gpt-oss-120b: 5 requests/minute, 1M tokens/day). Cerebras states plainly that there is no standing or renewing free tier.
- **Value today:** Mixed — the trial itself is small and card-gated, so the free value is a benchmark budget, not a workload budget. The real value is the paid tier's speed: for latency-sensitive agent loops, nothing else serving open models comes close per token of wall-clock time.
- **Watch / caveats:** Playground and API access stay inactive until a payment method is added, and pause again when the credit is spent or expires. The public catalogue is small (two models as of late 2026), and the trial is for development and evaluation, not production.
- **Sources:** https://www.developersdigest.tech/models/free-api/cerebras ; https://plugsky.com/articles/cerebras-pricing ; https://grabaicredits.com/en/deals/cerebras-inference-free-trial

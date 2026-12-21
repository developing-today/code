# SambaNova Cloud

- **Org:** SambaNova Systems
- **Group:** ai-inference-and-apis
- **What it is:** Hosted inference for open-weight models running on SambaNova's own RDU chips, exposed through OpenAI-style and Anthropic-style API endpoints.
- **Offerings:** Free tier (accounts with no payment method); Developer tier once a card is linked, billed per token (gpt-oss-120b $0.22 input / $0.59 output per 1M; Llama 3.3 70B, DeepSeek V3.x, Gemma 4 31B also served); Enterprise via SambaStack.
- **Free / trial / eval:** While no payment method is linked, each model can be used free at 20 requests/minute, 20 requests/day and 200,000 tokens/day per model, with no credit card required (per SambaNova's rate-limits documentation, checked November 2026). Some older guides describe a $5 signup credit; the current documented free tier is the rate-limited one.
- **Value today:** Mixed — genuinely free with no card, which makes it a zero-cost way to benchmark a second silicon architecture against Groq/Cerebras-class rivals. But 20 requests a day per model is evaluation-only; it cannot carry a real workload.
- **Watch / caveats:** All SambaCloud models are classed as Preview — for evaluation, and removable at short notice. Linking a payment method ends the free tier and moves the account to paid Developer usage, and the model list changes frequently.
- **Sources:** https://horizonlux.com/tools/ai-models/free/sambanova-free-tier ; https://www.benchleader.com/free-llm-api ; https://www.macrostack.net/compute/ai-api-prices/sambanova

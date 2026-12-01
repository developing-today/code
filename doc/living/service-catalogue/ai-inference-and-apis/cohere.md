# Cohere

- **Org:** Cohere Inc.
- **Group:** ai-inference-and-apis
- **What it is:** An enterprise AI API company selling its own models for retrieval and agents: Command (chat/generation), Embed (embeddings), Rerank (search reranking), and Parse (documents), plus private/VPC deployment (Model Vault).
- **Offerings:** Production API is pay-per-token: Command R7B from $0.0375/1M input tokens, Command A $2.50 in / $10 out per 1M, Embed 5 Fast $0.08/1M tokens, Rerank 5 Fast $0.02 / Pro $0.05 per 1M tokens. Command A+ is open-weight (Apache 2.0). Enterprise/private deployment is custom-priced.
- **Free / trial / eval:** Free Trial API key: $0, no card, 1,000 API calls per month across all endpoints, rate-limited — Rerank is capped at 10 requests/minute on trial (1,000/min on production), Chat at 20/min. Trial keys are for evaluation only: production or commercial use is barred by the terms. One Rerank search unit = one query with up to 100 documents, so the trial cap is ample for a golden-set rerank bake-off.
- **Value today:** Mixed — High specifically as a rerank/embeddings eval target: Rerank is a reference-grade hosted reranker and the free trial key is exactly sized for benchmark work like the Atlas reranker investigation. As a general chat-model vendor it is Mixed: Command models trail the frontier labs, and the eval-only trial means any real use needs a production key from day one.
- **Watch / caveats:** Trial data may be used by Cohere to improve services — keep sensitive data off the trial key. Rerank billing descriptions differ between the pricing table (per 1M tokens) and docs/FAQ (per search unit); confirm before budgeting production. Newest models may need sales approval for production limits.
- **Sources:** https://www.revoyant.com/product/cohere ; https://saaspuppy.com/tools/cohere ; https://www.activepieces.com/blog/cohere-pricing-2026-for-trial-production-and-enterprise

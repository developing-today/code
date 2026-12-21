# Upstash

- **Org:** Upstash Inc.
- **Group:** cloud-and-data
- **What it is:** A serverless data platform — Redis, a vector database, the QStash message queue/scheduler, a durable Workflow engine and Blob storage — all reachable over HTTP/REST and billed per request, so idle databases cost nothing.
- **Offerings:** A free tier on every product, then pay-as-you-go (Redis $0.20 per 100K commands, QStash $1 per 100K messages, Vector $0.40 per 100K requests) or flat Fixed plans (Redis from $10/mo).
- **Free / trial / eval:** Redis: 500,000 commands/month, 250 MB data, 10 GB bandwidth, 1 database. QStash: 1,000 messages/day. Vector: 10,000 queries/day. Workflow: 1,000 steps/day. Each product's free allowance is counted separately, so the allowances stack.
- **Value today:** High — the combination of separate free cache, queue and vector allowances covers the data layer of a small system at $0, and the REST interface makes it usable from edge functions and Workers where a raw Redis connection cannot go. A natural fit beside Cloudflare-style architectures.
- **Watch / caveats:** The free Redis tier is a single database. Per-request pricing punishes chatty workloads at scale (that is what the Fixed plans are for), and QStash bills every delivery attempt, including retries. The Kafka product was discontinued.
- **Sources:** https://gaugestack.web.app/pricing/upstash-pricing ; https://www.usagepricing.com/blueprint/upstash

# Langfuse

- **Org:** Langfuse (acquired by ClickHouse Inc. in January 2026)
- **Group:** dev-infrastructure
- **What it is:** An open-source LLM engineering platform: tracing of model calls, tools and agent steps, plus prompt management, datasets, evaluations (including LLM-as-judge) and cost/latency dashboards. OpenTelemetry-native.
- **Offerings:** Langfuse Cloud — Hobby (free), Core $29/mo, Pro $199/mo, Enterprise $2,499/mo, billed by units (one trace, observation or score each) — and a self-hosted open-source edition whose core is MIT-licensed.
- **Free / trial / eval:** Cloud Hobby is free with no credit card: 50,000 units/month, 30 days of data access, 2 users. The self-hosted edition is free with no usage or user limits; a small set of enterprise features (project-level RBAC, audit logs, SCIM and similar) needs a paid licence key.
- **Value today:** High — for a fleet running agents at volume, the self-host option makes full-featured observability effectively free forever, and the cloud Hobby tier is enough to evaluate it properly first. Its new owner, ClickHouse, is already part of Drew's stack, and the MIT licence is stated to be unchanged.
- **Watch / caveats:** Agent workloads burn cloud units fast (every nested step is a unit), so Hobby is an evaluation tier in practice. Self-hosting means running a real stack (Postgres, ClickHouse, Redis/Valkey, blob storage). Post-acquisition licensing is worth watching even though no change is planned.
- **Sources:** https://www.zenml.io/blog/langfuse-pricing ; https://langfuse.com/resources/engineering/clarifications ; https://panoply.io/tools/langfuse/

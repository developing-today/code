# NATS JetStream API v2 Wire Headers: `ADR-49` (CRDT Counters), `ADR-50` (Atomic Batches) & `ADR-51` (Scheduling)

- **Slug**: `nats-adr49-adr50-adr51-jetstream-v2-headers`
- **Category**: `protocols-standards`
- **Lane**: `lane-2 (decentralization-and-protocols)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [NATS Server 2.12–2.16 & JetStream API v2](../software-tools/nats-212-to-216-jetstream-atomic-batches-counters.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)

## Overview

NATS Server `2.12+` introduced JetStream API level 2 by encoding three high-level distributed primitives directly into standard NATS message headers—avoiding new binary wire frames so existing proxies and observability tools keep working:

- **`ADR-49` (Distributed CRDT Counters)**: `Nats-Incr` header drives convergent per-subject counters across mirrors/sources.
- **`ADR-50` (Atomic Batch Publishing)**: `Nats-Batch-Id`, `Nats-Batch-Sequence`, and `Nats-Batch-Commit` guarantee all-or-nothing multi-message stream ingestion.
- **`ADR-51` (Delayed Message Scheduling)**: `Nats-Schedule` (`@at`, `@hourly`, `@every`), `Nats-Schedule-Target`, `Nats-Schedule-Source`, `Nats-Schedule-TTL`, and `Nats-Schedule-Next` turn JetStream into a persistent distributed scheduler.

## Open Questions for Deep Research (`r2`)

1. Analyze failure/abort semantics and server memory limits for abandoned `ADR-50` atomic batches.
2. Evaluate `ADR-49` CRDT counter convergence across disconnected `Fleet` edge leaf nodes vs. custom PN-Counters.
3. Document `ADR-51` scheduling drift and catch-up behavior after cluster downtime.

## Primary Links

- [NATS Version & ADR Reference (Dec 2026)](https://wener.me/notes/queue/nats/version)
- [Synadia Open Source Blog Archive](https://www.synadia.com/blog/categories/open-source)

---
slug: nats-212-atomic-batch-and-per-message-ttl-for-fleet-and-super
title: "Applying NATS 2.12 Atomic Batch Publishing, Per-Message TTL & Counter CRDTs to Fleet & Super"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - nats-server-211-and-212-jetstream-2025-2026-atomic-batch-publishing-counter-crdts-scheduled-messages-and-per-message-ttl-2026.md
---

# Applying `NATS 2.12` Atomic Batch Publishing, Per-Message TTL & Counter CRDTs to `Fleet` & `Super`

## Starter Summary

Applies [`NATS 2.11`–`2.12` Atomic Batch Publishing (`ADR-50`), Per-Message TTL, and Counter CRDTs (`ADR-49`)](nats-server-211-and-212-jetstream-2025-2026-atomic-batch-publishing-counter-crdts-scheduled-messages-and-per-message-ttl-2026.md) to eliminate separate Redis TTL caches and partial multi-event commits in `Fleet` & `Super`.

## Key Questions for `r2` Promotion

1. **Rust `async-nats` Support**: Verify `NATS-Batch-*` and `Nats-TTL` helper ergonomics in the latest `async-nats` crate.
2. **Rollback Floor**: Pin cluster baseline to `>= v2.11.9` before enabling `2.12` stream flags.

## Primary Citations

- [NATS Official Docs — Upgrade to `NATS 2.12`](https://docs.nats.io/release-notes/upgrade-to-2.12)

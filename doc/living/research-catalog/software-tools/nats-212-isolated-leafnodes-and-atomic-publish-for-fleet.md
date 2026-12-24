---
slug: nats-212-isolated-leafnodes-and-atomic-publish-for-fleet
title: "Evaluating NATS 2.12 isolate_leafnode_interest, AllowAtomicPublish & AllowMsgCounter for Fleet & Super"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - nats-211-to-212-jetstream-atomic-batch-crdt-counters-and-isolated-leafnodes-2026.md
---

# Evaluating `NATS 2.12` `isolate_leafnode_interest`, `AllowAtomicPublish` & `AllowMsgCounter` for `Fleet` & `Super`

## Starter Summary

Evaluates [`NATS 2.12` JetStream features](nats-211-to-212-jetstream-atomic-batch-crdt-counters-and-isolated-leafnodes-2026.md) for `Fleet` worker leaf nodes and `Super` atomic job-batch dispatch.

## Key Questions for `r2` Promotion

1. **Leaf-Node Topology**: Measure interest-traffic reduction with `isolate_leafnode_interest` across homelab + edge nodes.
2. **Atomic Job Commits**: Model multi-message agent task bundles using `AllowAtomicPublish` (`ADR-50`).

## Primary Citations

- [NATS Docs — Upgrade to `NATS 2.12`](https://docs.nats.io/release-notes/upgrade-to-2.12)

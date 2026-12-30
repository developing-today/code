---
slug: nats-215-pqc-mldsa-and-agent-job-routing-for-fleet
title: "Evaluating NATS 2.15 (ML-DSA/X-Wing PQC & Cordum-Style Agent Job Routing) for Fleet"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - nats-server-212-to-215-pqc-mldsa-xwing-jetstream-and-n-only-patch-policy-2026.md
---

# Evaluating `NATS 2.15` (`ML-DSA`/`X-Wing` PQC & `Cordum`-Style Agent Job Routing) for `Fleet`

## Starter Summary

Evaluates [`NATS 2.15+` with `ML-DSA`/`X-Wing` dual-key migration and `Cordum`-style approval-separated job routing](nats-server-212-to-215-pqc-mldsa-xwing-jetstream-and-n-only-patch-policy-2026.md) for `Fleet` worker orchestration and edge telemetry.

## Key Questions for `r2` Promotion

1. **Upgrade Cadence**: Automate Nix minor-version tracking to stay within NATS's 30-day `N`-only patch window starting Jan 15, 2027.
2. **Durability**: Benchmark `sync: always` replicated JetStream throughput on homelab NVMe clusters.

## Primary Citations

- [NATS Blog — `NATS Server 2.15` & `Cordum` Agent Routing](https://nats.io/blog/)

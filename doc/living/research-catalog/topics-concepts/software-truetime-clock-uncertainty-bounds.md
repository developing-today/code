---
slug: software-truetime-clock-uncertainty-bounds
title: "Software-Based TrueTime & Bounded Clock Uncertainty on Commodity Bare Metal"
category: topics-concepts
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ../software-tools/google-spanner-omni-2026-truetime-multimodel.md
  - ../crosscutting/latency-ladder.md
---

# Software-Based TrueTime & Bounded Clock Uncertainty on Commodity Bare Metal

## Starter Summary

Hardware TrueTime (GPS + rubidium atomic clocks) historically bounded Google Spanner's clock uncertainty $\epsilon$ to a few milliseconds inside Google datacenters. Emerging software-based TrueTime implementations (such as [Spanner Omni 2026](../software-tools/google-spanner-omni-2026-truetime-multimodel.md), alongside AWS Time Sync / PTP / Chrony hardware timestamping) bound $\epsilon$ in software across commodity clouds and bare-metal clusters.

## Key Questions for `r2` Promotion

1. **Commit-Wait Latency Impact**: What $\epsilon$ bounds are achievable on bare-metal Linux with NIC PTP hardware timestamping vs. standard NTP/Chrony VMs, and how does $2\epsilon$ commit-wait compare against CockroachDB's HLC read-restart model?
2. **Failure Detection**: How does software TrueTime detect clock-step anomalies or asymmetric network delay spikes without silently violating external consistency?
3. **Homelab Feasibility**: Can a 3-node bare-metal homelab achieve sub-millisecond $\epsilon$ using PTP over 10/25GbE NICs?

## Primary Citations

- [Spanner Omni Everywhere: Software-Based TrueTime (Oct 2026)](https://cmani.medium.com/spanner-omni-everywhere-building-a-true-hybrid-multi-cloud-database-mesh-across-google-cloud-cc0efcf01fae)

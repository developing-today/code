---
slug: keyhive-beekem-keyline-causal-e2ee
title: "Keyhive BeeKEM Group Key Agreement & Keyline Authority Graph for Offline CRDTs"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ../software-tools/automerge-3-keyhive-06-subduction-e2ee-2026.md
---

# Keyhive BeeKEM Group Key Agreement & Keyline Authority Graph for Offline CRDTs

## Starter Summary

Inside [Keyhive `0.6`](../software-tools/automerge-3-keyhive-06-subduction-e2ee-2026.md), **BeeKEM** adapts Continuous Group Key Agreement (CGKA / MLS-style tree key management) to local-first offline partitions where multiple devices may concurrently add or revoke members, while **Keyline** models delegated read/write/relay capabilities with causal encryption.

## Key Questions for `r2` Promotion

1. **BeeKEM vs. IETF MLS (RFC 9420)**: How does BeeKEM reconcile concurrent offline key-tree epochs without a centralized Delivery Service ordering commits?
2. **App Reader / App Fetcher Delegation**: Evaluate the X25519 + Ed25519 split-key pattern for public/semi-public read-only sharing in `id` and `launchpad`.

## Primary Citations

- [This Month in Automerge: November '26 (Keyhive 0.6, Keyline & BeeKEM)](https://automerge.org/blog/2026-november/)

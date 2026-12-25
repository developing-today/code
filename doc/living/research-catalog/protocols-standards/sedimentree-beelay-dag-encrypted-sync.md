---
slug: sedimentree-beelay-dag-encrypted-sync
title: "Beelay & Sedimentree: Encrypted DAG Sync Over Content-Hashed Pointers"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - mls-rfc9420-beekem-openmls-decentralized-group-e2ee-2026.md
---

# Beelay & Sedimentree: Encrypted DAG Sync Over Content-Hashed Pointers

## Starter Summary

Referenced alongside [Willow and decentralized group E2EE](mls-rfc9420-beekem-openmls-decentralized-group-e2ee-2026.md), **Beelay's Sedimentree** sync strategy exposes minimal content-hashed DAG pointers so untrusted relays and peers can reconcile encrypted CRDT histories without seeing plaintext payloads or timestamps.

## Key Questions for `r2` Promotion

1. **Sedimentree vs. Willow Range Reconciliation**: Compare round-trip counts and bandwidth overhead on sparse vs. bursty offline document edits.
2. **Automerge/Keyhive Integration**: Track how Beelay integrates with Automerge `3.0` + Keyhive `0.6`.

## Primary Citations

- [p2panda — Encrypted Sync Strategies: Willow vs. Beelay Sedimentree](https://p2panda.org/2025/02/24/group-encryption.html)

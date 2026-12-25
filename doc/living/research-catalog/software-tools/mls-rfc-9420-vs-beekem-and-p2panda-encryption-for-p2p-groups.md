---
slug: mls-rfc-9420-vs-beekem-and-p2panda-encryption-for-p2p-groups
title: "Deciding Group E2EE for id & Fleet: MLS (RFC 9420 / OpenMLS) vs. Keyhive BeeKEM vs. p2panda-encryption"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - mls-rfc-9420-treekem-openmls-mls-rs-and-decentralized-commit-ordering-2026.md
---

# Deciding Group E2EE for `id` & `Fleet`: `MLS` (`RFC 9420` / `OpenMLS`) vs. `Keyhive` `BeeKEM` vs. `p2panda-encryption`

## Starter Summary

Compares [`RFC 9420` `MLS` (`OpenMLS`/`mls-rs`, centralized commit ordering)](mls-rfc-9420-treekem-openmls-mls-rs-and-decentralized-commit-ordering-2026.md) against decentralized concurrent-commit protocols (`Keyhive` `BeeKEM`, `p2panda-encryption`) for `id` workspaces and `Fleet` channels.

## Key Questions for `r2` Promotion

1. **Server-Ordered vs. Offline-First**: Separate server-assisted `Fleet` channels (`OpenMLS`) from offline-first `id` P2P groups (`BeeKEM` / `p2panda-encryption`).
2. **Post-Quantum Path**: Track IANA `0x0006`/`0x0007` hybrid `ML-KEM` finalization in `OpenMLS`.

## Primary Citations

- [Lupyd Engineering — `TreeKEM` Explained (Nov 4, 2026)](https://blogs.lupyd.com/blog/treekem-explained/)

---
slug: mls-rfc9420-beekem-openmls-decentralized-group-e2ee-2026
title: "MLS (RFC 9420) vs. Decentralized Group Key Agreement (BeeKEM, DCGKA, DiSCreet) & Metadata-Sync Trade-Offs (2026)"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - sedimentree-beelay-dag-encrypted-sync.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# MLS (`RFC 9420`) vs. Decentralized Group Key Agreement (`BeeKEM`, `DCGKA`, `DiSCreet`) & Metadata-Sync Trade-Offs (2026)

## Summary

IETF **MLS (`RFC 9420`)** (`TreeKEM`, implemented in Rust via **`OpenMLS`**) brings logarithmic `O(log N)` end-to-end encrypted group key updates with forward secrecy and post-compromise security, but relies on a centralized **Delivery Service** to impose a total commit order. In 2025–2026, decentralized protocols—**`BeeKEM`** (Rust DCGKA variant benchmarked against `OpenMLS`), **`DiSCreet`**, and local-first metadata strategies like Willow and **[Beelay's Sedimentree](sedimentree-beelay-dag-encrypted-sync.md)**—explore how to remove that central ordering bottleneck without losing sync efficiency.

## Architecture & Evolution

- **MLS (`RFC 9420` / `TreeKEM` / `OpenMLS`)**:
  - Uses a binary ratcheting tree (`TreeKEM`) so adding, removing, or updating a member costs `O(log N)` instead of Signal's pairwise `O(N)` fan-out.
  - **Centralization Bottleneck**: MLS requires a **Delivery Service (DS)** to serialize concurrent group commits into one linear epoch history; if the DS is unreachable or partitioned, group membership changes stall.
- **Decentralizing Group Key Agreement (2024–2026)**:
  - **`BeeKEM` (2026, Rust)**: A decentralized, secure, and efficient variant **DCGKA** (Decentralized Continuous Group Key Agreement) construction implemented in Rust and evaluated directly alongside `OpenMLS` (2026).
  - **`DiSCreet`**: Replaces MLS's centralized Delivery Service with **Probabilistic Reliable-Broadcast** for normal traffic plus **Cascade Consensus** only for commits requiring strict agreement, improving availability while keeping MLS security guarantees.
- **The Fundamental Metadata-vs-Sync Trade-Off**:
  - Fully encrypting _all_ framing metadata prevents efficient set reconciliation and lets malicious peers flood unverified garbage that wastes CPU decrypting before rejection.
  - Practical local-first stacks expose minimal sync metadata in plaintext: **Willow** exposes (optionally relative) timestamps for range-based set reconciliation, while **Beelay's Sedimentree** exposes content-hashed DAG pointers—allowing public keys, signatures, and payloads to stay encrypted.

## Design Trade-Offs & Failure Modes

- **Total-Order Simplicity vs. Offline Partition Tolerance**: Use standard **MLS (`OpenMLS`)** whenever an online relay/server can order commits (team chat, server-assisted workspaces); move to **BeeKEM / DCGKA / Keyhive / `p2panda-encryption`** only when truly offline, partition-tolerant concurrent membership edits are mandatory.
- **Ciphertext Spam / DoS**: Hiding author signatures inside encrypted envelopes shifts validation _after_ decryption, requiring pull-level auth (as in `p2panda-auth`) or rate-limited relays to prevent resource exhaustion.

## Cross-Platform, Wasm & Android Implications

- Both `OpenMLS` and `BeeKEM` are written in Rust, compiling cleanly across server Linux, desktop, Android/iOS (UniFFI), and `wasm32` browsers.

## Concrete Relevance to `developing-today/code`

- **Encrypted Workspaces (`id`, `fleet`, `super`)**: Default to standard **`OpenMLS` (`RFC 9420`)** for server-assisted group messaging where a NATS/Cloudflare coordinator orders epochs cleanly; evaluate **`BeeKEM` / Keyhive / `p2panda-encryption`** specifically for offline-partitioned peer-to-peer workspaces.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: MLS `RFC 9420` `TreeKEM` logarithmic scaling and centralized Delivery Service requirement, `OpenMLS` (Rust, 2026) and `BeeKEM` (Rust DCGKA paper, Sunoo Park 2026), `DiSCreet` (Probabilistic Reliable-Broadcast + Cascade Consensus), and the Willow timestamp vs. Beelay Sedimentree DAG-pointer metadata trade-off (`p2panda.org`, Feb 2025) are verified from primary papers and engineering blogs.

## Primary Citations

- [Sunoo Park — _BeeKEM: Decentralized, Secure and Efficient Group Key Agreement_ (2026 PDF)](https://sunoopark.com/p/26/beekem.pdf)
- [DiSCreet — _Distributed Delivery Service with Context-Aware Cooperation for MLS_ (PDF)](https://www.researchgate.net/publication/378663997_DiSCreet_Distributed_Delivery_Service_with_Context-Aware_Cooperation)
- [p2panda — Metadata-vs-Sync Trade-Offs (Willow vs. Beelay Sedimentree, Feb 24, 2025)](https://p2panda.org/2025/02/24/group-encryption.html)

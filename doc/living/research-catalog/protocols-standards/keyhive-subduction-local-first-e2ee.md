# Keyhive & Subduction (Causal Group Encryption & Capability-Based Local-First Sync)

- **Status:** `Starter Draft`
- **Category:** `protocol-standard`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#27943`, `#28444`
- **Related Entries:** [`p2panda-local-first-sync-stack.md`](p2panda-local-first-sync-stack.md), [`../crosscutting/offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`../software-tools/iroh.md`](../software-tools/iroh.md)
- **Last Updated:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview

**Keyhive** (developed by Ink & Switch alongside Automerge) provides decentralized, local-first access control and **causal group encryption** (CGKA / Keyline / canonical codec) without a trusted central auth server, paired with **Subduction** as the next-generation sync layer powering the late-2026 `automerge-repo 3.0` alpha ([Automerge Blog](https://automerge.org/blog/)).

## 2. Initial Notes & Open Research Questions

- **Architectural Comparison:** Directly parallels `p2panda-auth` + `p2panda-encryption`/`p2panda-spaces` (DCGKA) and Willow's Meadowcap capabilities, targeting concurrent offline revocation and multi-device key synchronization.
- **Open Questions for Deep Research:**
  1. Keyhive's causal encryption epoch graph vs. IETF MLS (RFC 9420) and DCGKA when two admins concurrently revoke each other offline.
  2. Subduction wire protocol design and whether it can run cleanly over Iroh QUIC streams and Cloudflare Durable Objects.
  3. Rust crate readiness, Wasm bundle size, and audit status for `id` private document spaces (`#27943`).

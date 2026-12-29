# SimpleX `v7.1.4` Zero-ID Relay Audit Lessons vs. Matrix 2.0 & Delta Chat V2 for `id`

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

Comparing the 2026 security findings across **SimpleX `v7.1.4`** (`TOB-SMPLXCHAT-33`/`-34`), **Matrix `matrix-rust-sdk`** (`CVE-2026-45056`), and **Delta Chat V2**, what relay-adversary invariants should `id` enforce by construction?

## Shared Relay-Adversary Checklist

1. **Zero Trust in Relay Membership Framing**: Both SimpleX (`TOB-SMPLXCHAT-33`/`-34`) and Matrix (`CVE-2026-45056`) suffered high-severity bugs where a malicious relay could spoof senders or inject privileged group members. Every membership/role transition in `id` must verify a signature chain rooted in already-trusted member keys.
2. **Atomic Ratchet/State Commit**: Never commit receive-ratchet or sync-cursor updates before body MAC/AEAD verification succeeds (`TOB-SMPLXCHAT-7`).
3. **Bounded Queue Lifecycle**: Explicitly garbage-collect closed peer queues/links to prevent long-running relay/client memory leaks (`TOB-SMPLXCHAT-23`).

## Related Research

- Primary deep dive: [SimpleX Chat (`v6.3`–`v7.1.4`) & Nov 2026 Trail of Bits Audit](./simplex-chat-v63-to-v714-2025-2026-zero-identifier-smp-queues-pq-double-ratchet-and-trail-of-bits-audit-2026.md)
- Companion messaging stacks: [Matrix 2.0 & `vodozemac 0.11.2`](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md) and [Delta Chat V2 & Webxdc over Iroh](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)

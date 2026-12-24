# Matrix `matrix-sdk-crypto` + `vodozemac` vs. OpenMLS & `p2panda-encryption` for `id`

- **Revision**: `r1` (starter synthesis)
- **Lane**: Lane 2 — Decentralization & Protocols (`lane2-b044`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`

## Core Question

When designing end-to-end encrypted group messaging and multi-device state sync for `id` and related `developing-today/code` services, how does Matrix's sans-IO `matrix-sdk-crypto` + `vodozemac` (`0.11.2`) stack compare against **MLS (`RFC 9420` / OpenMLS / BeeKEM)** and **`p2panda-encryption`**?

## Comparative Snapshot

| Dimension           | `matrix-sdk-crypto` + `vodozemac 0.11.2`                                                 | OpenMLS / BeeKEM (`RFC 9420`)                                | `p2panda-encryption`                                       |
| :------------------ | :--------------------------------------------------------------------------------------- | :----------------------------------------------------------- | :--------------------------------------------------------- |
| Topology Assumption | Federated homeservers (untrusted relay)                                                  | Central or decentralized delivery service (TreeKEM / BeeKEM) | Local-first / P2P DAGs with offline-first sync             |
| Group Scaling       | $O(N)$ Megolm key distribution on membership change                                      | $O(\log N)$ TreeKEM updates                                  | Decentralized key-agreement / group-key rotation over DAGs |
| Sans-IO Portability | Proven across native Rust, Wasm (Element Web), Node.js N-API, Swift/Kotlin UniFFI        | Pure Rust sans-IO (`openmls`)                                | Pure Rust modular crates designed for Iroh / broadcast     |
| Key Security Lesson | `CVE-2026-45056` proved outer relay metadata must be bound to inner `sender_device_keys` | Epoch/transcript binding prevents replay/fork attacks        | Explicit causal access-control CRDT (`p2panda-auth`)       |

## Next Research Steps (`r1` -> `r2`)

1. Benchmark Wasm binary size of `vodozemac 0.11.2` with `precomputed-tables` disabled (~40 KB savings) vs. `openmls` and `p2panda-encryption`.
2. Evaluate whether `vodozemac`'s new **HPKE** (X25519 + ChaCha20-Poly1305) primitive can serve as a lightweight device-provisioning / QR-onboarding envelope for `id` independent of full Matrix rooms.
3. Map `ShieldStateCode::MismatchedSender` and `CollectStrategy` patterns onto `id`'s device-trust UX.

## Related Research

- Primary deep dive: [Matrix 2.0, Simplified Sliding Sync (`MSC4186`), Native OIDC (`MSC3861`), `matrix-rust-sdk` (`0.19.1`) & `vodozemac` (`0.11.2`)](./matrix-2-0-simplified-sliding-sync-msc4186-native-oidc-matrix-rust-sdk-0191-and-vodozemac-0112-2026.md)
- Group E2EE standards: [MLS (`RFC 9420`), BeeKEM & OpenMLS](../protocols-standards/mls-rfc9420-beekem-openmls-decentralized-group-e2ee-2026.md)
- Local-first Rust stack: [p2panda Modular Rust Stack (2025–2026)](../protocols-and-p2p/p2panda-modular-rust-stack-2025-2026-p2panda-auth-access-control-crdt-p2panda-encryption-iroh-and-post-internet-broadcast-2026.md)

# Research Library Status — Lane 2 (`decentralization-and-protocols`) — Batch `b053`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b053`
- **Published At**: `2026-12-24T08:28:00Z`
- **Base Commit**: `5b59e4e1b3591b6ce9740a4c325eb0e72e60fe66`
- **Bundle**: `research-library-lane2-b053-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b053`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `backstitch-automerge-godot-collab-and-subduction-bijou64-2026` | Local-First & CRDTs | `decentralization-and-protocols` | `r2` (new) | `2026-12-24` | `2027-06-24` | `backstitch-spatial-crdt-diffs-and-bijou64-varints-for-id-and-roc-arcade-starter`, `loro-crdt-and-diamond-types-late-2026-refresh`, `iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | Ink & Switch launched **Backstitch** (June 2026) for Automerge-powered real-time Godot branching/spatial diffs + browser Webviewer alongside Git, and **Bijou64** (May 2026) for Subduction/Keyhive canonical varints (`0–247` direct, `248–255` offset-tagged) eliminating non-canonical integer malleability. | Benchmark `bijou64` vs. LEB128/QUIC varints in Rust/Wasm and track Subduction crate stabilization. |
| `iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh` | P2P Transport & Modular Protocols | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter`, `rfc-10069-multiple-paths-for-quic-2026-...`, `backstitch-automerge-godot-collab-and-subduction-bijou64-2026` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | `iroh` reached `v1.0` (June 15, 2026) and **`v1.7.0`** (Dec 10, 2026) enabling default **`X25519MLKEM768` PQ key exchange**, Relay Protocol v3 (`X-Iroh-Endpoint-Id`), `noq 1.7.0` stream affinity, and `iroh-gossip v0.102.0` slow-peer send queues; **`0.35.x` public relay support ends Dec 31, 2026**. | Audit `Cargo.lock` across `id`/`fleet` for `0.35.x` and verify `aws-lc-rs` vs. `tls-ring-ml-kem` in Nix/Android CI. |
| `mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026` | Secure Group Messaging & Standards | `decentralization-and-protocols` | `r2` (new) | `2026-12-24` | `2027-06-24` | `mimi-hub-follower-and-pq-mls-ciphersuites-for-id-groups-starter`, `iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh`, `simplex-v714-zero-id-relay-audit-lessons-vs-matrix-20-and-delta-chat-v2-for-id-2026` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | `draft-ietf-mls-pq-ciphersuites-09` (Dec 23, 2026) defines 11 ML-KEM/hybrid MLS suites (`0x0011` hybrid HNDL, `0x0021`/`0x0022` pure-PQ with `ML-DSA`); MIMI (`protocol-07`, `content-10`, `room-policy-04`) standardizes hub-and-follower HTTPS+mTLS federation over MLS with single-role room policies. | Track `openmls`/`mls-rs` adoption of `-09` suite IDs and measure mobile Commit overhead on large groups. |

## Starter Drafts Added (`b053`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `backstitch-spatial-crdt-diffs-and-bijou64-varints-for-id-and-roc-arcade-starter` | Local-First & CRDTs | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `backstitch-automerge-godot-collab-and-subduction-bijou64-2026` |
| `iroh-17-pq-x25519mlkem768-and-dec31-relay-migration-checklist-starter` | P2P Transport & Modular Protocols | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `iroh-10-modular-protocols-gossip-blobs-docs-2026-refresh` |
| `mimi-hub-follower-and-pq-mls-ciphersuites-for-id-groups-starter` | Secure Group Messaging & Standards | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026` |

## Newly Queued Items for Lane 2 (`lane2-b054+`)

1. **`webtransport-ietf-draft17-safari-26-4-and-moqt-draft23-2026`** (`queued`, priority: high) — Deep-dive WebTransport over HTTP/3 (`draft-17`) & HTTP/2 (`draft-16`), Safari 26.4 cross-browser parity, W3C Interop 2026, and Media over QUIC Transport (`MOQT draft-23`) vs. WHIP (`RFC 9725`).
2. **`ink-and-switch-coln-livelymerge-and-beekem-formal-verification-2026`** (`queued`, priority: high) — Investigate Ink & Switch's Coln (dependently-typed local-first DB for Lean proofs), Livelymerge (synchronized heap over Automerge), and BeeKEM formal security proofs for Keyhive.
3. **`mls-partial-mls-ratchet-tree-options-and-openmls-vs-mls-rs-2026`** (`queued`, priority: medium) — Compare `draft-ietf-mls-partial-mls`, `draft-ietf-mls-ratchet-tree-options`, and `openmls` vs. `mls-rs` feature parity for bandwidth-constrained mobile/Wasm `id` clients.
4. **`noq-17-stream-affinity-and-iroh-custom-transports-2026`** (`queued`, priority: medium) — Evaluate `noq 1.7.0` stream affinity, custom transports, and `iroh-blobs` `1.0` stabilization for Nix binary cache and ROC Arcade distribution.

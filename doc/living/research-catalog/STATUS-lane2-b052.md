# Research Library Status — Lane 2 (`decentralization-and-protocols`) — Batch `b052`

- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b052`
- **Published At**: `2026-12-24T07:42:00Z`
- **Base Commit**: `b9722645dee3ca4b0e8008b86f31168dcdb0299d`
- **Bundle**: `research-library-lane2-b052-v1`
- **Tracking**: `Refs #20785`

## Completed & Refreshed Items (`b052`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR Link | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026` | Privacy & Edge Auth | `decentralization-and-protocols` | `r2` (new) | `2026-12-24` | `2027-06-24` | `oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026`, `ucan-10-delegation-vs-meadowcap-and-nats-jwt-for-id-and-fleet`, `privacy-pass-anonymous-rate-limiting-on-cloudflare-workers-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | `RFC 9576`–`9578` Blind RSA (`token type 2`) delivers 4 unlinkability guarantees with unconditional blindness; Cloudflare provides shared public issuers, native Workers redemption, and `@cloudflare/privacypass-ts`, while Batched/ARC/Reverse Flow drafts target anonymous rate limiting. | Benchmark Workers redemption CPU & audit Rust Blind RSA client crates for `id`. |
| `oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026` | Privacy Relays & HTTP | `decentralization-and-protocols` | `r2` (new) | `2026-12-24` | `2027-06-24` | `privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026`, `veilid-05-to-06-2025-2026-...`, `ohttp-privacy-relay-and-chunked-ohttp-for-id-and-fleet-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | `RFC 9458` + `RFC 9292` (BHTTP) + HPKE achieves double-blind IP/payload separation via 1-to-1 Relay -> Gateway hops; Cloudflare OHTTP Suite supports chunked OHTTP and strictly rejects Cloudflare-to-Cloudflare relay flows to enforce non-collusion. | Audit Rust `ohttp`/`bhttp` crates for chunked streaming & Wasm/Android targets. |
| `loro-crdt-and-diamond-types-late-2026-refresh` | Local-First & CRDTs | `decentralization-and-protocols` | `r2` (refreshed) | `2026-12-24` | `2027-06-24` | `automerge-3-5-vs-loro-1-20-vs-yjs-13-6-...`, `yrs-025-to-028-2025-2026-...`, `eg-walker-and-loro-15-moveable-tree-for-id-starter` | `Refs #20785` (staged in `PROPOSED_ISSUES.md`) | **Eg-walker** (EuroSys '25, `diamond-types`) separates persistent event graphs from temporary merge CRDTs, avoiding both OT's $O(n^2)$ offline merge penalty and classic CRDT RAM bloat; **Loro `v1.5.0+`** pairs Fugue text, Rich Text CRDT, and Kleppmann's **Moveable Tree** with transport-agnostic Rust/Wasm bindings. | Benchmark Loro `v1.5+` Wasm footprint vs. Automerge `0.12` Hexane v1 on 100k-edit traces. |

## Starter Drafts Added (`b052`)

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items |
| --- | --- | --- | --- | --- | --- | --- |
| `privacy-pass-anonymous-rate-limiting-on-cloudflare-workers-starter` | Privacy & Edge Auth | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026` |
| `ohttp-privacy-relay-and-chunked-ohttp-for-id-and-fleet-starter` | Privacy Relays & HTTP | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `oblivious-http-rfc9458-and-bhttp-rfc9292-privacy-relays-2026` |
| `eg-walker-and-loro-15-moveable-tree-for-id-starter` | Local-First & CRDTs | `decentralization-and-protocols` | `r1` | `2026-12-24` | `2027-03-24` | `loro-crdt-and-diamond-types-late-2026-refresh` |

## Newly Queued Items for Lane 2 (`lane2-b053+`)

1. **`backstitch-automerge-godot-collab-and-pushwork-directory-sync-2026`** (`queued`, priority: high) — Deep-dive Ink & Switch's Backstitch (local-first Godot collaboration alongside Git) and Pushwork (directory sync over Subduction + Keyhive) for `id` and ROC Arcade.
2. **`iroh-gossip-and-iroh-docs-10-stabilization-2026-refresh`** (`queued`, priority: high) — Refresh Iroh `1.0` modular protocols (`iroh-gossip` HyParView/Plumtree, `iroh-docs`, `iroh-blobs`) and post-Dec-31-2026 relay migration readiness.
3. **`mls-rfc9420-post-quantum-and-mimi-interoperable-messaging-2026`** (`queued`, priority: medium) — Track IETF MIMI (More Instant Messaging Interoperability) + PQ-MLS ciphersuites for decentralized `id` group messaging.
4. **`webtransport-ietf-draft-and-http3-datagrams-rfc9297-2026`** (`queued`, priority: medium) — Evaluate WebTransport over HTTP/3 (`RFC 9297` datagrams + bidirectional streams) for browser-to-Fleet low-latency sync and game netplay.

# Starter Draft: Subduction (`iroh v1.0`) & Cloudflare Durable Objects with Keyhive for `id`

- **Slug**: `subduction-iroh-v1-and-cloudflare-durable-objects-with-keyhive-for-id`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Automerge 0.11–0.12, `samod` 0.15, Subduction (`iroh 1.0`) & Keyhive/BeeKEM (2026 Refresh)](./automerge-012-hexane-v1-samod-015-subduction-iroh-and-keyhive-beekem-2026.md)
- **Related Articles**:
  - [Automerge 3.5 vs. Loro 1.20 Wasm Budget for `id` Web](./automerge-35-vs-loro-120-wasm-budget-for-id-web.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)

## Evaluation Scope

Prototype a dual-path sync topology for **id** using **Automerge `0.12` + Subduction**:

- Native desktop/Android peers sync directly over **`iroh v1.0`**.
- Browser/Wasm peers and offline-catchup nodes connect via **`subduction_hyper`** (mounted in an Axum service) or **Cloudflare Durable Objects**, protected end-to-end by **Keyhive (`Keyline` + `BeeKEM` + `keyhive_content`)**.

## Open Questions to Verify in Next Pass

1. **Wasm Bundle Size**: Measure gzip/brotli Wasm payload of `automerge 0.12` + `@keyhive/keyhive 0.6.0` + `automerge-repo v3.0-alpha` against `id`'s web budget.
2. **Durable Objects Persistence**: Check upstream Subduction Durable Objects PR status (SQLite DO storage vs. `redb` on native servers) and WebSocket hibernation wake latency.
3. **Author Masking UX**: Test `#1581` author masking for soft-revoking a compromised device's edits without rewriting historical CRDT hashes.

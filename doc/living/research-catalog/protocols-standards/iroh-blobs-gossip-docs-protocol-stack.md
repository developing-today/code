# Iroh Modular Protocol Stack: `iroh-blobs`, `iroh-gossip` & `iroh-docs`

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 2 — Decentralization & Protocols (`research-library-lane2-b014-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Built atop Iroh's direct QUIC + relay hole-punching layer ([Iroh](../software-tools/iroh.md)), the modular protocol crates—`iroh-blobs` (BLAKE3/`bao-tree` 16 KiB verified streaming), `iroh-gossip` (broadcast pub/sub), and `iroh-docs` (multi-author KV sync)—enable composable P2P applications without monolithic IPFS daemon overhead ([Iroh: Blob Store Design Challenges](https://www.iroh.computer/blog/blob-store-design-challenges)).

## Research Questions for `r2` Promotion

1. **`iroh-gossip` Mesh Stability**: Measure HyParView/PlumTree fanout, churn recovery, and mobile background/foreground reconnection behavior.
2. **ALPN Protocol Multiplexing**: Document how custom application protocols multiplex alongside `iroh-blobs` and `iroh-gossip` over a single `iroh::Endpoint`.
3. **Browser/Wasm & Cloudflare Relay Path**: Evaluate WebTransport/relay bridging when one peer is in a browser sandbox and another is native Rust/Android.

## Related Catalog Entries

- [Iroh](../software-tools/iroh.md)
- [BLAKE3 Merkle Tree Hashing & Bao Verified Streaming](../protocols-standards/blake3-bao-verified-streaming-content-addressing.md)

## Initial Sources

- [Iroh Blog — Blob Store Design Challenges (Mar 12, 2025)](https://www.iroh.computer/blog/blob-store-design-challenges)
- [Iroh Blog — Iroh and DAGs (Jul 4, 2024)](https://www.iroh.computer/blog/iroh-dag-sync)

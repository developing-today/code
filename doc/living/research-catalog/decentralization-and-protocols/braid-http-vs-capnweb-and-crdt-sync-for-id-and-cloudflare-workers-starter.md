# Braid-HTTP (`draft-05`) vs. Cap'n Web & CRDT Sync for `id` & Cloudflare Workers — Starter Draft

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md](./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md)
- **Related Program**: Research Library (`#20785`)

## Scope

Quick evaluation of **Braid-HTTP (`draft-toomim-httpbis-braid-http-05`, Nov 2026)** as an HTTP-native state-synchronization layer alongside [Cap'n Web](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md) and CRDT engines ([Automerge / Loro](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)) for `id` and Cloudflare Workers.

## Key Takeaways

- **Core Primitives**: `Version`/`Parents` DAG headers, `Subscribe: stream, long-poll` with `209 Multiresponse` + `Incremental: ?1` + `Heartbeats` + `105 Origin-Status`, and pluggable `Merge-Type` (`simpleton` thin clients vs. `dt` Diamond-Types CRDT; Rust `braid_http_rs` on crates.io) ([draft-toomim-httpbis-braid-subscriptions-00](https://datatracker.ietf.org/doc/draft-toomim-httpbis-braid-subscriptions/), [braid-org/braid-spec](https://github.com/braid-org/braid-spec), [braid_http_rs](https://crates.io/crates/braid_http_rs)).
- **Status Caveat**: Still individual IETF Internet-Drafts (not yet RFCs); E2EE workloads give up server-side `simpleton` rebasing and HTTP caching.
- **Next Step**: Read [braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md](./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md) for the full wire-level breakdown and proxy/Workers trade-offs.

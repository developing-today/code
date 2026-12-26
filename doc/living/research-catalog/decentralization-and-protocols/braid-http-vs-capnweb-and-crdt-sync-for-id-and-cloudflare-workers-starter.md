# Braid-HTTP (`draft-05`) vs. Cap'n Web & CRDT Sync for `id` & Cloudflare Workers

- **Slug**: `braid-http-vs-capnweb-and-crdt-sync-for-id-and-cloudflare-workers-starter`
- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Deep Dive & Companion Docs**:
  - [`braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md`](./braid-http-draft-05-subscriptions-209-multiresponse-dag-versions-and-merge-types-2026.md)
  - [`capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md`](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)
  - [`automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md`](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
- **Related Program**: Research Library (`Refs #20785`)

## Executive Summary

Choosing a synchronization and RPC stack for `id`, `Launchpad`, and Cloudflare Workers edge relays requires separating three distinct protocol layers that are often conflated: **HTTP-native resource state synchronization** (Braid-HTTP `draft-05`), **promise-pipelined object-capability RPC** (Cloudflare Cap'n Web), and **offline-first convergent state storage** (CRDT engines such as Automerge 3.5, Loro 1.20, and Yjs 13.6). **Braid-HTTP (`draft-toomim-httpbis-braid-http-05`, Nov 2, 2026)** extends HTTP/1.1–3 with `Version`/`Parents` DAG headers, `Subscribe` streams returning `209 Multiresponse`, and pluggable `Merge-Type` negotiation so standard URLs become reactive, cacheable state channels ([draft-toomim-httpbis-braid-http-05](https://datatracker.ietf.org/doc/html/draft-toomim-httpbis-braid-http), [braid-org/braid-spec](https://github.com/braid-org/braid-spec)). **Cap'n Web** (MIT, pure TypeScript, `< 10 kB` min+gzip, zero dependencies) solves the orthogonal RPC problem: chaining dependent capability calls in a single network round-trip over HTTP batch, WebSockets, or `postMessage()` ([Cloudflare Cap'n Web](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)). Neither replaces a local-first CRDT engine when peers edit offline or require end-to-end encryption (E2EE) opaque to edge relays.

## Architecture, History & Protocol Evolution

1. **Braid-HTTP (`draft-00` through `draft-05`, Nov 2026)**:
   - Evolved from the Braid Working Group's effort to unify REST/HTTP caching with real-time collaborative state sync without abandoning URLs or CDN semantics ([braid-org/braid-spec](https://github.com/braid-org/braid-spec)).
   - Split cleanly into core synchronization (`draft-toomim-httpbis-braid-http-05`) and dedicated subscription framing (`draft-toomim-httpbis-braid-subscriptions-00`), plus `draft-braid-poll-and-push` to survive buffering proxies and serverless runtimes that disallow long-lived streaming connections ([draft-toomim-httpbis-braid-subscriptions-00](https://datatracker.ietf.org/doc/draft-toomim-httpbis-braid-subscriptions/)).
   - Rust ecosystem support exists via `braid_http_rs` (`v0.1.5` on crates.io), which implements `draft-04` framing, `HTTP 209`, Antimatter CRDT, `sync9`, and `braidfs` ([braid_http_rs](https://crates.io/crates/braid_http_rs)).
2. **Cap'n Web (Cloudflare, 2025–2026)**:
   - Brings Cap'n Proto's promise pipelining and object-capability (ocap) security model to JavaScript/TypeScript browsers and Cloudflare Workers without binary schema compilation overhead ([Cloudflare Cap'n Web](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)).
   - Supports bidirectional RPC over persistent WebSockets, single-round-trip HTTP batch requests, and local `postMessage()` channels across iframes/workers.
3. **CRDT Engines (`Automerge 3.5`, `Loro 1.20`, `Yjs 13.6`)**:
   - Provide deterministic, peer-to-peer convergence over arbitrary byte transports (Iroh QUIC, WebRTC, WebSockets, or Braid `209` streams) with local persistence and full E2EE compatibility. See [`automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md`](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md) for memory and Wasm bundle benchmarks.

## Wire Mechanics, State Models & Comparison

| Dimension                   | Braid-HTTP (`draft-05`)                                                             | Cap'n Web (Cloudflare)                                          | CRDT Engine (`Automerge` / `Loro` / `Yjs`)               |
| :-------------------------- | :---------------------------------------------------------------------------------- | :-------------------------------------------------------------- | :------------------------------------------------------- |
| Primary abstraction         | Versioned HTTP resources (`Version` + `Parents` DAG)                                | Promise-pipelined object capabilities (RPC)                     | Convergent local-first replicated document               |
| Wire framing                | RFC 8941 Structured Fields, `209 Multiresponse`, `Incremental: ?1` (RFC 10036)      | JSON-based RPC over HTTP batch, WebSocket, or `postMessage()`   | Binary delta/snapshot sync over any transport            |
| Subscription & liveness     | `Subscribe: stream, long-poll`, `Heartbeats`, `105` + `Origin-Status` (`up`/`down`) | Bidirectional WebSocket or one-shot HTTP batch                  | Application-managed transport (Iroh/WS/Braid)            |
| Conflict resolution         | Pluggable `Merge-Type` (`simpleton` server rebase or `dt`/Antimatter CRDT)          | Application/server-defined method semantics                     | Built-in CRDT (Fugue/RGA/per-field LWW)                  |
| E2EE & zero-knowledge relay | Server cannot run `simpleton` rebase or HTTP diff caching on ciphertext             | Relay can forward opaque payloads or terminate capabilities     | Native: relays only see authenticated ciphertext blobs   |
| Standardization & maturity  | Individual IETF Internet-Drafts (not RFCs); `braid_http_rs` at `draft-04`           | MIT production OSS library from Cloudflare (`< 10 kB` min+gzip) | Production-hardened libraries with Rust/JS/Wasm bindings |

### Key Protocol Mechanics

- **Braid DAG & Multiresponse**: Each state update carries `Version` and `Parents` headers formatted as RFC 8941 Structured Fields. Subscriptions request `Subscribe: stream, long-poll` and receive `209 Multiresponse` with `Cache-Control: no-store` and `Incremental: ?1` (RFC 10036) so intermediaries do not buffer the stream, paired with `Heartbeats` and `105` informational responses carrying `Origin-Status: up` or `down` ([draft-toomim-httpbis-braid-http-05](https://datatracker.ietf.org/doc/html/draft-toomim-httpbis-braid-http)).
- **Cap'n Web Promise Pipelining**: A client invokes `let auth = api.authenticate(token); let profile = auth.getProfile();` and sends both calls in a single HTTP POST batch or WebSocket frame, collapsing sequential auth + query waterfalls into 1 RTT ([Cloudflare Cap'n Web](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)).
- **Composition Pattern**: The three layers are complementary rather than mutually exclusive—Cap'n Web handles control-plane capability RPC (auth, room discovery, billing, ephemeral tokens), a CRDT engine owns local-first document convergence and E2EE state, and Braid-HTTP is an optional edge-cacheable pub/sub transport for public or plaintext collaborative resources.

## Design Trade-Offs, Failure Modes & Benchmarks

- **Cloudflare Workers & Proxy Buffering**: Standard HTTP/1.1–2 reverse proxies and serverless edge isolates frequently reject or normalize unknown `209 Multiresponse` and `105` status codes, or buffer responses unless `Incremental: ?1` is honored. On Cloudflare Workers, Durable Objects with WebSocket Hibernation provide predictable long-lived fan-out without relying on non-standard HTTP status codes; Braid's `draft-braid-poll-and-push` fallback adds polling latency when streaming is stripped.
- **E2EE Incompatibility with Server-Side `Merge-Type`**: Braid's `simpleton` merge type allows ultra-thin clients by delegating operational rebase to the server. Under `id`'s E2EE model, an untrusted Cloudflare Worker cannot inspect plaintext operations, eliminating `simpleton` and forcing client-side CRDT merging (`Automerge`/`Loro`) anyway—at which point Braid reduces to a versioned blob-delivery framing layer.
- **Spec Churn & Rust Lag**: `draft-toomim-httpbis-braid-http-05` and `draft-toomim-httpbis-braid-subscriptions-00` remain individual Internet-Drafts with no IETF HTTPBIS adoption guarantee. Meanwhile `braid_http_rs v0.1.5` still targets `draft-04`, creating wire-drift risk if adopted as a primary protocol.
- **Latency & Payload Profile**: Cap'n Web's `< 10 kB` min+gzip footprint and 1-RTT promise pipelining eliminate RPC waterfall overhead on high-latency mobile/cellular links. CRDT Wasm bundles (`Automerge` / `Loro`) add 200–800 kB compressed to browser clients, making it critical to keep control-plane RPC lightweight so `Launchpad` and web shells stay responsive before the CRDT module hydrates.

## Cross-Platform, Wasm & Android Implications

- **Browser & Wasm (`id` web / `Launchpad`)**: Cap'n Web runs natively in browsers and Workers with zero Wasm startup cost. Braid-HTTP in browsers requires `fetch()` streaming workarounds for `209 Multiresponse` (many browser HTTP stacks and Fetch polyfills treat `209` inconsistently across HTTP/2 and HTTP/3).
- **Android & Native Rust (`id` mobile / desktop)**: Native `reqwest`/`hyper` and Iroh QUIC transports handle binary CRDT sync and custom framing cleanly without browser `fetch()` restrictions. Keeping the canonical wire protocol transport-agnostic (length-prefixed CRDT frames over Iroh QUIC or Durable Object WebSockets) avoids maintaining two incompatible sync engines across Android and Web.
- **Offline Queueing**: Cap'n Web's HTTP batch mode does not provide automatic offline conflict resolution; offline edits must land in the local CRDT log first and flush when connectivity returns.

## Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`id` (Local-First Document & P2P Sync)**: Keep **CRDTs (`Automerge`/`Loro`) over Iroh QUIC + Durable Object WebSockets** as the primary E2EE document sync plane. Do **not** adopt Braid-HTTP `draft-05` as `id`'s core sync protocol while it remains an individual Internet-Draft and conflicts with E2EE `simpleton` rebasing; treat Braid's `Version`/`Parents` DAG headers as a reference pattern only for future public, unencrypted HTTP-cacheable document feeds.
- **`Launchpad` & Cloudflare Workers Edge**: Adopt **Cap'n Web** as the candidate control-plane RPC layer for browser-to-Worker and Worker-to-Durable-Object capability calls (auth handshakes, workspace metadata, Nix cache/relay coordination) to cut mobile/edge waterfalls to 1 RTT with `< 10 kB` client overhead.
- **`Roc` (Platform Effects)**: Model capability-passing RPC (Cap'n Web style) and versioned DAG streams (Braid style) as clean host-platform effect interfaces so Roc apps remain decoupled from HTTP/209 vs. WebSocket transport quirks.
- **`Super` & `Fleet` (Multi-Node Control Plane)**: Use Cap'n Web's object-capability attenuation pattern (passing scoped sub-capabilities rather than ambient bearer tokens) for `Fleet` worker/node management endpoints and `Super` session handoffs.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**:
  - `draft-toomim-httpbis-braid-http-05` (Nov 2, 2026) and `draft-toomim-httpbis-braid-subscriptions-00` are individual IETF Internet-Drafts specifying `Version`/`Parents` DAG headers (RFC 8941), `Subscribe: stream, long-poll`, `209 Multiresponse`, `Incremental: ?1` (RFC 10036), `Heartbeats`, `105` + `Origin-Status`, and pluggable `Merge-Type` ([IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-toomim-httpbis-braid-http), [Subscriptions Draft](https://datatracker.ietf.org/doc/draft-toomim-httpbis-braid-subscriptions/)).
  - `braid_http_rs v0.1.5` on crates.io implements `draft-04`, `HTTP 209`, Antimatter CRDT, `sync9`, and `braidfs` ([crates.io](https://crates.io/crates/braid_http_rs)).
  - Cap'n Web is an MIT-licensed, zero-dependency pure TypeScript library (`< 10 kB` min+gzip) supporting promise pipelining and bidirectional object-capability RPC over HTTP batch, WebSockets, and `postMessage()` ([Cloudflare Blog](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)).
- **Vendor / Project Claims**:
  - Braid's claim that `209 Multiresponse` + `Incremental: ?1` interoperates cleanly across existing CDN/proxy infrastructure depends on proxy RFC 10036 compliance and should be tested directly against Cloudflare's edge proxy before any production reliance.
  - Cap'n Web's single-RTT latency wins depend on call-graph depth; independent single-shot REST calls see minimal benefit.
- **Speculation / Forward-Looking Assessment**:
  - Whether IETF HTTPBIS formally adopts `209 Multiresponse` and Braid subscriptions as Standards Track RFCs remains uncertain; designing `id` around transport-agnostic CRDT frames insulates `developing-today/code` regardless of IETF outcome.

## Primary Citations

- [IETF Datatracker — `draft-toomim-httpbis-braid-http-05` (Nov 2, 2026)](https://datatracker.ietf.org/doc/html/draft-toomim-httpbis-braid-http)
- [IETF Datatracker — `draft-toomim-httpbis-braid-subscriptions-00`](https://datatracker.ietf.org/doc/draft-toomim-httpbis-braid-subscriptions/)
- [GitHub — `braid-org/braid-spec`](https://github.com/braid-org/braid-spec)
- [crates.io — `braid_http_rs` `v0.1.5`](https://crates.io/crates/braid_http_rs)
- [Cloudflare Blog — Cap'n Web: a new RPC system for browsers and web servers](https://blog.cloudflare.com/capnweb-javascript-rpc-library/)

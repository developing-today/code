# Braid-HTTP (`draft-toomim-httpbis-braid-http-05` & `braid-subscriptions-00`, Nov 2026): Extending HTTP with DAG Versions, `209 Multiresponse` Subscriptions, and Pluggable Merge-Types (2026)

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [braid-http-vs-capnweb-and-crdt-sync-for-id-and-cloudflare-workers-starter.md](./braid-http-vs-capnweb-and-crdt-sync-for-id-and-cloudflare-workers-starter.md)
- **Related Program**: Research Library (`#20785`), `id` local-first sync & HTTP/3 edge caching
- **Last Verified**: 2026-12-23

## 1. Executive Summary

**Braid-HTTP** is a modular suite of IETF `httpbis` Internet-Drafts (authored by Michael Toomim, Greg Little, Rafie Walker, Bryn Bellomy, and Seph Gentle) proposing to upgrade HTTP from stateless state transfer to native **state synchronization**—allowing any URL to expose versioned DAG history, incremental patches, live subscriptions, and CRDT/OT conflict convergence over standard HTTP semantics ([IETF Active Drafts](https://datatracker.ietf.org/doc/active/), [braid-org/braid-spec](https://github.com/braid-org/braid-spec)).

As of **November 2, 2026**, the umbrella draft stands at **`draft-toomim-httpbis-braid-http-05`**, split into focused companion drafts including **`draft-toomim-httpbis-versions-04`** (March 2026), **`draft-toomim-httpbis-braid-subscriptions-00`** (November 2, 2026), and **`draft-toomim-httpbis-braid-poll-and-push-00`** (November 2, 2026) ([IETF httpbis Datatracker](https://datatracker.ietf.org/wg/httpbis/), [draft-toomim-httpbis-braid-subscriptions-00](https://datatracker.ietf.org/doc/draft-toomim-httpbis-braid-subscriptions/), [ietf-http-wg Versions-04](https://lists.w3.org/Archives/Public/ietf-http-wg/2026JanMar/0114.html)). _(Standardization status: these remain individual Internet-Drafts with no formal IETF endorsement or RFC status yet.)_

## 2. Protocol Architecture & Wire Mechanics

Braid-HTTP decomposes state sync into five orthogonal HTTP extensions ([braid-org/braid-spec](https://github.com/braid-org/braid-spec), [draft-toomim-httpbis-braid-subscriptions-00](https://datatracker.ietf.org/doc/draft-toomim-httpbis-braid-subscriptions/)):

1. **DAG Versioning (`Version` & `Parents` Headers)**: Resources maintain a partially ordered DAG of opaque Structured Field (RFC 8941) version IDs. `GET`, `PUT`, `PATCH`, and `POST` carry `Version: "..."` and `Parents: "...", "..."` so clients, servers, and caches name identical points in branching/merging history ([draft-toomim-httpbis-versions-01](https://datatracker.ietf.org/doc/html/draft-toomim-httpbis-versions-01)).
2. **Symmetric Updates (Snapshots, Patches & Deletions)**: Requests and responses share a uniform representation for full snapshots, range/structured patches, and deletions so any peer replaying the same update stream converges to the same state ([braid-org/braid-spec](https://github.com/braid-org/braid-spec)).
3. **HTTP Subscriptions (`Subscribe` Header & `209 Multiresponse`)**:
   - A client sends `GET` with `Subscribe: stream` (or `Subscribe: stream, long-poll` for fallback).
   - Each sub-response behaves as an "implied `GET`", preserving HTTP content negotiation (`Accept-Language`, `Vary`), per-subscriber authorization, and HTTP cacheability.
   - `Subscribe: stream` returns a **`209 Multiresponse`** with `Cache-Control: no-store` and `Incremental: ?1` (RFC 10036) so intermediaries flush updates immediately without buffering.
   - Continuous cache validation uses `Heartbeats`, sub-response status **`105`** + **`Origin-Status`** (`up`/`down`), and automatic resubscription using `Parents` set to the client's last known version ([draft-toomim-httpbis-braid-subscriptions-00](https://datatracker.ietf.org/doc/draft-toomim-httpbis-braid-subscriptions/)).
4. **Serverless & Buffering-Proxy Modes (`braid-poll-and-push`)**: Explicitly addresses serverless platforms (like Cloudflare Workers) and legacy proxies that buffer HTTP responses until EOF by defining `long-poll` and push subscription modes ([braid-org/braid-spec](https://github.com/braid-org/braid-spec)).
5. **Pluggable `Merge-Type` Header**: Decouples the wire protocol from the conflict-resolution algorithm. For example, `braid-text` supports both **`simpleton`** (server-rebased OT allowing ~50-line thin clients with zero client history overhead) and **`dt`** (Diamond-Types peer-to-peer CRDT) on the same resource—even letting clients switch merge-types dynamically ([braid-org/braid-text](https://github.com/braid-org/braid-text/blob/master/README.md)). In Rust, `braid_http_rs` (published on crates.io in February 2026) implements Braid-HTTP alongside the Antimatter CRDT and BraidFS ([braid_http_rs on crates.io](https://crates.io/crates/braid_http_rs)).

## 3. Trade-Offs, Failure Modes & Relevance to `id` / Cloudflare

- **Strengths**: Preserves URL addressability, standard HTTP auth/CDNs, and per-resource content negotiation; decouples client weight (`simpleton` thin clients vs. full CRDT peers) from wire framing; `Parents`-based resumption maps cleanly to offline-first reconnection.
- **Limitations & Failure Modes**:
  - **Not Yet an IETF Standard**: Non-standard `209` status codes and `Subscribe: stream` long-lived multiresponses can be stripped or buffered by unmodified corporate proxies or CDNs unless `Incremental: ?1` or `long-poll` fallback is used.
  - **E2EE Tension**: HTTP-level CDN caching and server-side `simpleton` rebasing require plaintext visibility at the server/intermediary; for end-to-end encrypted local-first sync like [Evolu](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md) or [Automerge/Loro](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md), Braid's `Version`/`Parents`/`Subscribe` envelope can still transport opaque encrypted CRDT frames, but loses server-side merge-type rebasing.
- **Fit for `developing-today/code`**: Useful design reference for `id`'s HTTP/Cloudflare Workers sync boundary (alongside [Cap'n Web](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)): `Version`/`Parents` + `Subscribe: stream, long-poll` + `Heartbeats` + `105 Origin-Status` offers a clean, cache-friendly alternative to ad-hoc SSE/WebSocket sync protocols when syncing public or server-visible collaborative documents.

## 4. Cross-References

- Starter draft: [braid-http-vs-capnweb-and-crdt-sync-for-id-and-cloudflare-workers-starter.md](./braid-http-vs-capnweb-and-crdt-sync-for-id-and-cloudflare-workers-starter.md)
- Related local-first & HTTP sync studies:
  - [Cap'n Web Promise-Pipelining RPC & Cloudflare Workers](./capnweb-cloudflare-2025-2026-promise-pipelining-object-capability-rpc-and-workers-2026.md)
  - [Automerge `3.5` vs. Loro `1.20` vs. Yjs `13.6` CRDT Comparison](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Evolu Local-First E2EE SQLite & RBSR Sync](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)

## Living Roc Host ABI Cross-Reference

Synchronized HTTP subscription and DAG-versioned state workloads evaluated for `id` world services under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `408be1470c77`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view` on `x64musl` and `arm64musl`).

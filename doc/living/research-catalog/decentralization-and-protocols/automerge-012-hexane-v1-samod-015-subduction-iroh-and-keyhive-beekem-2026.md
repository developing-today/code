# Automerge 0.11–0.12 (Hexane v1), `samod` 0.15, `automerge-repo` 3.0 on Subduction (`iroh 1.0`) & Keyhive/BeeKEM (2026 Refresh)

- **Slug**: `automerge-012-hexane-v1-samod-015-subduction-iroh-and-keyhive-beekem-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Automerge 3.5 vs. Loro 1.20 vs. Yjs 13.6 CRDT Comparison (2026)](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [OpenMLS 0.7–0.9 and RFC 9420 vs. Keyhive](./openmls-09-vs-keyhive-and-vodozemac-for-id-group-encryption-2026.md)
  - [Starter: Subduction (`iroh v1.0`) & Cloudflare Durable Objects with Keyhive for `id`](./subduction-iroh-v1-and-cloudflare-durable-objects-with-keyhive-for-id.md)

## Executive Summary

Between July and November 2026, the **Automerge** ecosystem underwent its largest architectural leap since the Rust rewrite — moving from a standalone CRDT library into a full **encrypted, multi-transport local-first sync stack** spanning Rust, JS/Wasm, Go, Python, **Iroh 1.0**, and **Cloudflare Durable Objects** ([Automerge July 2026](https://automerge.org/blog/2026-july/), [August 2026](https://automerge.org/blog/2026-august/), [September 2026](https://automerge.org/blog/2026-september/), [November 2026](https://automerge.org/blog/2026-november/)):

1. **Core & `Hexane v1` (`automerge 0.11` -> `0.12` Rust)**: Landed Orion Henry's **Hexane v1** columnar engine (**2–9x faster** across benchmarks), sealed Hexane out of Automerge's public API (`0.11.0`), cut `get_marks` over 100k-character runs from **9.05 ms to 1.6 us** (~5,650x, `#1571`), added **Author Provenance** (`0.12.0`) and **Masking Changes by Author** (`#1581`), and fixed Wasm stack overflows on large list insertions via bounded chunking.
2. **`samod v0.15.0` & `automerge-repo v3.0.0-alpha.1` on Subduction**: **`samod`** (the Rust `automerge-repo` implementation wire-compatible with JS `automerge-repo`) reached `v0.15.0` with authenticated peer ID binding on transports; meanwhile `automerge-repo v3.0.0-alpha.1` rebuilt the JS repo atop **Subduction + Sedimentree**.
3. **Subduction (`iroh v1.0`, `subduction_hyper`, `redb`, Durable Objects)**: Upgraded Subduction's P2P sync transport to **`iroh v1.0`**, added **`subduction_hyper`** (mount Subduction WebSockets inside any `hyper`/`axum` Rust server), replaced inode-exhausting filesystem storage with batched **`redb`**, and began upstreaming **Cloudflare Durable Objects** support.
4. **Keyhive (`Keyline`, `BeeKEM`, Causal Encryption, Canonical Codec)**: Split out **`Keyline`** (authority graph), hardened **`BeeKEM`** (concurrent TreeKEM CGKA merges + certificate verification), moved causal encryption into `keyhive_content` (exposed to Rust & JS, replacing hand-rolled encryption in `automerge-repo-keyhive v0.8.0-alpha.1`), dropped `bincode`/`serde` for a stable canonical byte codec, removed the "World Public" hack (`#284`), and published a formal **Keyhive Threat Model**.

## Architecture & Evolution

### Automerge Core (`0.11` -> `0.12`) & Hexane v1 (Verified)

- **Sealed Columnar Engine**: Prior to `0.11.0`, `Hexane` types leaked through `automerge`'s public Rust API, turning storage refactors into breaking changes. Sealing the boundary lets Hexane evolve (e.g., `i32` column support) without breaking downstream crates (`autosurgeon 0.14.0`, `samod 0.15.0`).
- **Author Provenance & Revocation Substrate**: Unlike ephemeral per-session `actor` IDs, `Automerge.init({ author: "..." })` records a persistent author identity in each actor's first change that survives merges, saves, and loads. Combined with `#1581` (masking an author's changes from a document view) and **Keyhive**, this solves the classic CRDT permission-revocation / abusive-author problem.
- **Multi-Language Interop**: Probo built a **pure-Go Automerge** with full V2 wire/state parity (verified by differential fuzzing against Rust & JS) plus an `automerge-repo` client; `automerge-py` (`0.2.0.dev`) added async `automerge.repo` with authors, ephemeral messages, read-only sync, and per-peer share policies; R bindings (`0.5.0`) dropped CMake.

### Sync Layer: `samod` vs. `Subduction` / `Sedimentree` (Verified)

- **`samod v0.15.0`**: Production-focused Rust implementation of the JS `automerge-repo` wire protocol (superseding the incompatible legacy `automerge-repo-rs`), now supporting authenticated peer-ID transport binding.
- **`Subduction` + `Sedimentree` (`automerge-repo v3.0.0-alpha.1`)**: Moves sync from direct adapter fan-out to a **hierarchical hop-by-hop subscription relay** backed by Sedimentree fragments, fixing a subtle head-boundary bug and adding:
  - **`iroh v1.0` transport** for direct desktop/mobile P2P sync (browser Iroh remains limited, so WebSocket/`subduction_hyper` bridges browsers).
  - **`subduction_hyper`** with an `axum` extractor to embed Subduction directly in existing Rust web services.
  - **`redb`** server storage with write batching (solving `ext4` inode exhaustion and block padding on sync servers).
  - **Cloudflare Durable Objects** integration in active review.

### Keyhive E2EE & Access Control (Verified)

- **Split Architecture**: `Keyline` (capability/authority graph) + `BeeKEM` (concurrent TreeKEM continuous group key agreement) + `keyhive_content` (causal encryption).
- **Hardening**: Concurrent membership changes merge cleanly (`#252`, `#256`, `#305`, `#306`), every key op is verified against authorizing certificates (`#295`, `#302`, `#303`), newly invited members decrypt immediately (`#262`), and invalid secrets are rejected (`#263`, `#293`).
- **Canonical Codec**: Dropping `bincode`/`serde` (`#299`, `#310`, `#311`) locks down a deterministic long-term signed/hashed wire format.

## Design Trade-Offs & Failure Modes

| Dimension                       | Automerge `0.12` + `samod 0.15`                        | Automerge `0.12` + `Subduction` + `Keyhive`                               |
| ------------------------------- | ------------------------------------------------------ | ------------------------------------------------------------------------- |
| **Stability (Dec 2026)**        | Wire-compatible with stable JS `automerge-repo`        | `automerge-repo v3.0.0-alpha.1` & `automerge-repo-keyhive v0.8.0-alpha.1` |
| **Transport & Server**          | WebSocket / TCP adapters                               | **`iroh v1.0`**, `subduction_hyper` (Axum), `redb`, Durable Objects (WIP) |
| **E2EE & AuthZ**                | Transport TLS + authenticated peer IDs                 | Full causal E2EE (`BeeKEM`) + `Keyline` authority graph + author masking  |
| **Convergence vs. Correctness** | Deterministic convergence; app must enforce invariants | Same CRDT invariant caveat (noted via Livelymerge critique)               |

- **Failure Modes & Caveats**:
  1. _Convergence != Application Correctness_: Automerge maintainers explicitly highlight Livelymerge's critique — CRDT convergence guarantees identical state, not domain invariants (e.g., non-negative balances or schema constraints).
  2. _Browser Iroh Gap_: Subduction's `iroh v1.0` transport works well on desktop/mobile but still lacks full browser support, requiring a hybrid `subduction_hyper`/WebSocket or Cloudflare Durable Objects relay for web clients.
  3. _Alpha Wire Churn_: While Keyhive's canonical codec is stabilizing, `automerge-repo v3.0` and `automerge-repo-keyhive v0.8` remain `alpha` — pin versions carefully before persisting long-lived production state.

## Relevance to `developing-today/code` (`id`, Fleet, Cloudflare, ROC Arcade)

- **`id` Local-First Architecture**: `Subduction` (`iroh v1.0` for native desktop/Android + `subduction_hyper` / **Cloudflare Durable Objects** for browser/always-on sync) paired with **Keyhive (`Keyline` + `BeeKEM`)** and **Author Masking** aligns almost 1-to-1 with `id`'s multi-device, local-first, Rust + Wasm + Cloudflare stack.
- **Game Dev Collaboration Pattern (`Backstitch`)**: Ink & Switch's **Backstitch** (real-time Godot collaboration with branching/merging alongside Git over Automerge) provides a concrete blueprint for collaborative level/cartridge editing in **ROC Arcade** and **id**.

## Primary Citations

1. [This Month in Automerge: July 2026](https://automerge.org/blog/2026-july/) — Hexane v1 (2–9x faster), `redb` sync server, `iroh v1.0` Subduction transport, Cloudflare Durable Objects, BeeKEM, Backstitch.
2. [This Month in Automerge: August 2026](https://automerge.org/blog/2026-august/) — `automerge 0.11.0` sealed Hexane boundary, `samod 0.13.0`, `autosurgeon 0.13.0`, Livelymerge convergence critique.
3. [This Month in Automerge: September 2026](https://automerge.org/blog/2026-september/) — `automerge 0.12.0` authors, `samod v0.15.0`, `get_marks` `9.05 ms -> 1.6 us`, `subduction_hyper` (Axum), Keyhive threat model.
4. [This Month in Automerge: November 2026](https://automerge.org/blog/2026-november/) — Masking changes by author (`#1581`), `automerge-repo v3.0.0-alpha.1` on Subduction, `Keyline`, `BeeKEM` hardening, `keyhive_content` causal encryption, canonical codec, pure-Go Automerge.

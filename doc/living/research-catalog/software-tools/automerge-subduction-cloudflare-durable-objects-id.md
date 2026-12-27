---
slug: automerge-subduction-cloudflare-durable-objects-id
title: "Running Automerge Subduction + Keyhive 0.6–0.11 on Cloudflare Durable Objects & iroh 1.0 for id"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - automerge-3-5-keyhive-0-6-subduction-repo-3-2026.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
  - ../crosscutting/offline-sync-revalidation.md
---

# Running `Automerge` `Subduction` + `Keyhive` on Cloudflare Durable Objects & `iroh 1.0` for `id`

- **Slug**: `automerge-subduction-cloudflare-durable-objects-id`
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`
- **Companion Deep-Dive**: [`Automerge 3.5` (`Hexane v1`), `Keyhive 0.6` (`Keyline` & `BeeKEM`) & `automerge-repo 3.0` on `Subduction` (Jul–Nov 2026)](./automerge-3-5-keyhive-0-6-subduction-repo-3-2026.md)

## 1. Executive Summary

By December 2026, **`automerge-repo 3.0`** shipped atop **`Subduction`** and **`Sedimentree`** with optional end-to-end encryption via **`Keyhive`** (`@keyhive/keyhive v0.11.0` / `keyhive_core v0.15.0`) and rolling document history signing + masked view points in **`Automerge 3.6`** ([This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)). For `id`, the split-plane architecture—**Cloudflare SQLite-backed Durable Objects** for browser/edge WebSocket relays paired with **`iroh 1.0`** QUIC P2P transport on native desktop/mobile nodes—is now concretely evaluable against real platform ceilings: SQLite Durable Objects enforce a **10 GB per-object storage cap**, **8 MB max SQLite string/BLOB/row size** (vs. 128 KiB on legacy KV-backed DOs), **32 MiB received WebSocket message limit**, and a **1,000 RPS soft limit per object** ([Cloudflare Durable Objects Limits](https://developers.cloudflare.com/durable-objects/platform/limits/), [Architecture Guidance](https://developers.cloudflare.com/durable-objects/best-practices/architecture-guidance/)). Because both `Subduction` and the `Keyhive` integration remain explicitly pre-production (awaiting a red-team audit), `id` should prototype the DO storage adapter and `Keyhive` revocation UX behind feature flags rather than replacing `id`'s primary sync/store layer today.

## 2. Architecture & Evolution (Jul–Dec 2026)

1. **July–November 2026 Foundation**: `Automerge 3.5` / `Hexane v1` cut columnar workload latency by 2–9x; `Subduction` replaced the legacy repo scheduler with per-document state ownership, 32-byte doc IDs, upstream-only subscription propagation, a **`redb`** server storage backend (eliminating ext4 inode exhaustion), **`iroh v1.0`** P2P transport, and early community Cloudflare Durable Objects adapters ([This Month in Automerge: July '26](https://automerge.org/blog/2026-july/), [Companion `r2`](./automerge-3-5-keyhive-0-6-subduction-repo-3-2026.md)).
2. **December 2026 Release Milestone**:
   - **`automerge-repo 3.0`** shipped rebuilt on `Subduction` (`@automerge/automerge-repo-subduction`, `@automerge/automerge-repo-keyhive`; the old standalone `automerge-repo-keyhive` repository is deprecated) ([This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)).
   - **`KeyhiveBackend`** wraps a `SubductionBackend` and exposes `handle.keyhive()` (for example `revokeMember(aliceId)`).
   - **`@keyhive/keyhive v0.11.0` / `keyhive_core v0.15.0`** replaced the global key with **scoped published keys** (`801 bytes` encoded; one group key leaf per shared document regardless of how many holders possess the key), enabling public invite links and quarantines ([This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)).
   - **`Automerge 3.6`** added rolling change signing (`Automerge.init({ attested: true, author })`, `signingRequests`, `insertSignatures`) and **view points** for reading a document under an author mask ([This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)).

## 3. Mechanics, Storage Adapter & Protocol Design

### Sedimentree Depth-Partitioned Sync (`inkandswitch/subduction`)

`Subduction` organizes encrypted payloads into hierarchical strata via **`Sedimentree`** (`sedimentree_core`), partitioning fragments by the number of leading zero bytes in their content hashes ([inkandswitch/subduction](https://github.com/inkandswitch/subduction)). Peers exchange stratum metadata hashes first to compute minimal diffs without exposing plaintext, and only transfer missing encrypted fragments. The Rust workspace compiles to native (`subduction_core`, `subduction_crypto`, `sedimentree_fs_storage`, `subduction_http_longpoll`) and Wasm (`sedimentree_wasm`, `subduction_wasm`, `automerge_subduction_wasm`).

### Durable Objects SQLite Storage vs. Native `redb`

| Dimension                 | Cloudflare SQLite-Backed Durable Object                                                                         | Native `redb` Server Backend                            | Implications for `id`                                                                      |
| :------------------------ | :-------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------ | :----------------------------------------------------------------------------------------- |
| Max storage per unit      | 10 GB per DO (Workers Paid); 5 GB account total on Free                                                         | Disk-bound (NVMe/local volume)                          | Shard DOs by document or workspace ID (`getByName()`), never one global DO                 |
| Max entry / fragment size | 8 MB max SQLite BLOB/row (note: Nov 2026 KV-API guidance cites 2 MB; legacy KV DOs cap at 128 KiB)              | Unbounded by KV cap (memory/disk bound)                 | Enforce `<= 500 KB`–`1 MB` Sedimentree fragment ceilings; spill large blobs to R2          |
| Network transport         | WebSocket (32 MiB max received frame) + HTTP long-poll                                                          | `subduction_hyper` / `axum` WebSocket + `iroh 1.0` QUIC | Browser/Wasm clients hit DO over WebSocket; native peers sync directly over `iroh 1.0`     |
| Compute & concurrency     | 30s default CPU (configurable to 5 min); 1,000 RPS soft limit; 6 outgoing connections; shared isolates possible | Dedicated OS threads + write batching                   | Keep DO handlers thin (index + fragment store + relay); avoid heavy CRDT merges inside DOs |
| Bound SQL parameters      | 100 per query (`100 KB` max SQL statement)                                                                      | Embedded B-tree KV API                                  | Batch fragment lookups in chunks of `<= 90` hashes per `IN (...)` query                    |

### Author Masking, Rolling Signatures & Revocation Policy

1. **Cryptographic Revocation (`Keyhive`)**: Calling `handle.keyhive().revokeMember(aliceId)` rotates future group key epochs in `BeeKEM` so revoked peers cannot decrypt new fragments, while **scoped published keys** (`801 bytes`) let a workspace grant read-only invite links or quarantine untrusted peers without polluting a global key namespace ([This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)).
2. **Retroactive UI & View-Point Masking (`Automerge 3.6`)**: Because a revoked or malicious author's historical changes remain in the immutable DAG, `Automerge 3.6` pairs **rolling change signatures** (`attested: true`) with **author-masked view points** so clients can deterministically hide unattested or revoked authors' edits from rendered views without rewriting shared history ([This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)).

## 4. Trade-Offs, Failure Modes & Performance

- **Pre-Production Security Risk**: Both `inkandswitch/subduction` ("DO NOT use for production use cases at this time") and the `Keyhive` integration ("still an alpha... red team audit coming next year") explicitly warn against production deployment ([inkandswitch/subduction](https://github.com/inkandswitch/subduction), [This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)).
- **Harvest-Now, Decrypt-Later (Post-Quantum Exposure)**: Keyhive maintainers explicitly note that long-lived secrets and non-rotatable historical signatures create post-quantum exposure, requiring future migration to post-quantum primitives ([This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)).
- **Hot Durable Object & Shared-Isolate Contention**: Multiple DO instances of the same class can share a single V8 isolate, and a single DO soft-caps near 1,000 RPS ([Architecture Guidance](https://developers.cloudflare.com/durable-objects/best-practices/architecture-guidance/)). Fanning out a large workspace through one DO causes event-loop starvation; per-document DO sharding + upstream-only subscription propagation is mandatory.
- **Browser `iroh 1.0` Gap**: `iroh 1.0` delivers strong NAT traversal and QUIC multiplexing on desktop and mobile, but browser support remains immature ([This Month in Automerge: July '26](https://automerge.org/blog/2026-july/)), forcing a hybrid edge-relay (DO WebSocket) + native-P2P (`iroh 1.0`) topology.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm Bundle & WebCrypto**: `@automerge/subduction` (`0.24.0`), `@automerge/sedimentree` (`0.18.0`), and `initKeyhiveWasm()` run in browsers and Node.js using `WebCrypto` signers (`createWebCryptoSigner()`), keeping signing keys non-extractable in browser storage ([inkandswitch/subduction](https://github.com/inkandswitch/subduction), [automerge NPM](https://www.npmjs.com/org/automerge?page=1)).
- **Android & Desktop Native**: Native Rust crates (`subduction_core`, `keyhive_core`, `iroh 1.0`) compile cleanly to Android NDK / desktop targets without JS runtime overhead, avoiding WebView WebSocket stalls during background sync.
- **Offline Revalidation**: Paired with [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md) and [Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md), clients must treat unverified `Keyhive` epochs or missing `Automerge 3.6` signatures as fail-closed until verified.

## 6. Epistemic Classification

- **Verified Facts**:
  - `automerge-repo 3.0` shipped in December 2026 rebuilt on `Subduction` with `KeyhiveBackend` wrapping `SubductionBackend`; the standalone `automerge-repo-keyhive` repo is deprecated ([December '26 Blog](https://automerge.org/blog/2026-december/)).
  - `@keyhive/keyhive v0.11.0` / `keyhive_core v0.15.0` shipped scoped published keys (`801 bytes` encoded, 1 leaf per shared doc); `Automerge 3.6` added rolling history signing and masked view points ([December '26 Blog](https://automerge.org/blog/2026-december/)).
  - SQLite-backed Cloudflare Durable Objects enforce 10 GB per DO, 8 MB max SQLite string/BLOB/row, 32 MiB received WebSocket message, 100 bound SQL parameters, 6 outgoing connections, and 30s default / 5 min max CPU ([Cloudflare Limits](https://developers.cloudflare.com/durable-objects/platform/limits/)).
  - `inkandswitch/subduction` explicitly states not to use it for production yet; `Keyhive` integration is alpha pending a red-team audit ([inkandswitch/subduction](https://github.com/inkandswitch/subduction), [December '26 Blog](https://automerge.org/blog/2026-december/)).
- **Vendor / Maintainer Claims**:
  - `Hexane v1` yields 2–9x speedups across columnar benchmarks; `redb` + write batching resolved sync server ext4 inode exhaustion; `iroh v1.0` shows promising early desktop/mobile P2P results ([July '26 Blog](https://automerge.org/blog/2026-july/)).
- **Speculation / Forward-Looking Estimates**:
  - Capping Sedimentree fragments at `<= 500 KB`–`1 MB` inside per-document SQLite DOs will keep DO cold-start hydration and migration latency acceptable for `id` workspaces; this requires empirical load testing once the red-team audit completes.

## 7. Concrete Relevance to `developing-today/code`

- **`id`**: Directly informs `id`'s hybrid sync plane—use per-document SQLite Durable Objects as opaque `Sedimentree` relays for browser/Wasm peers and `iroh 1.0` for native desktop/Android peers, storing encrypted blobs without giving edge relays plaintext access. Gate `Keyhive` behind an experimental feature flag until the post-alpha red-team audit lands.
- **Roc & ROC Arcade**: Multiplayer turn-based or collaborative editor state in Roc Wasm builds can adopt opaque fragment sync over DO WebSockets without pulling CRDT merge logic into edge workers.
- **Launchpad**: Prototype workspaces can run on Workers Free/Paid SQLite DOs (0–10 GB per doc) with deterministic `getByName()` routing and zero dedicated sync-server VMs.
- **Super**: `Super` remains the authoritative relational/control-plane store; DOs only hold transient or per-doc CRDT fragments, avoiding control-plane/data-plane coupling.
- **Fleet**: Agent worktrees (similar to Ink & Switch's `Braid` Automerge issue tracker) can sync task state across homelab/edge nodes via native `redb` + `iroh 1.0`, using `Automerge 3.6` rolling signatures to attest every agent mutation.

## 8. Primary Citations

- [This Month in Automerge: December '26 (`automerge-repo 3.0`, `Automerge 3.6`, `Keyhive v0.11.0`)](https://automerge.org/blog/2026-december/)
- [This Month in Automerge: November '26 (`Keyhive 0.6` & `automerge-repo 3.0`)](https://automerge.org/blog/2026-november/)
- [This Month in Automerge: July '26 (`Hexane v1`, `redb`, `iroh 1.0`, Cloudflare DOs)](https://automerge.org/blog/2026-july/)
- [`inkandswitch/subduction` Repository (`Sedimentree` & Wasm/Rust crates)](https://github.com/inkandswitch/subduction)
- [Cloudflare Durable Objects — Platform Limits (Dec 22, 2026)](https://developers.cloudflare.com/durable-objects/platform/limits/)
- [Cloudflare Durable Objects — Architecture Guidance (Nov 21, 2026)](https://developers.cloudflare.com/durable-objects/best-practices/architecture-guidance/)
- [`@automerge` NPM Organization Packages](https://www.npmjs.com/org/automerge?page=1)

---
title: "Subduction, Sedimentree & `subduction_iroh` Encrypted P2P CRDT Sync (+ Loro 1.20 Hardening) (2026)"
lane: "decentralization-and-protocols"
batch: "lane2-b061"
status: "r2"
date: "2026-12-24"
refs:
  - "#20785"
tags:
  - "subduction"
  - "sedimentree"
  - "automerge"
  - "iroh"
  - "loro"
  - "crdt"
  - "local-first"
---

# Subduction, Sedimentree & `subduction_iroh` Encrypted P2P CRDT Sync (+ Loro 1.20 Hardening) (2026)

## Executive Summary

**Subduction** (`inkandswitch/subduction`, reaching `v0.23.0` nightly on Nov 28, 2026; `subduction_core v0.20.0`, `@automerge/subduction v0.26.0`, `@automerge/automerge-subduction v0.21.0`) is Ink & Switch's Rust + Wasm synchronization protocol for encrypted, hash-linked CRDT data—and now serves as the backend foundation for **`automerge-repo 3.0 (Alpha)`** ([inkandswitch/subduction](https://github.com/inkandswitch/subduction), [Subduction Releases](https://github.com/inkandswitch/subduction/releases), [This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)). Rather than syncing plaintext CRDT operations directly over ad-hoc network adapters, Subduction layers a hierarchical ciphertext partitioning structure (**Sedimentree**) over pluggable transports—including **`subduction_iroh`** (native Iroh QUIC P2P), **`subduction_websocket`**, **`subduction_hyper`**, and **`subduction_http_longpoll`**.

In parallel, **`loro-crdt 1.20.0`** (Dec 4, 2026) delivered critical memory-safety and DoS hardening for untrusted CRDT sync updates ([Loro Releases](https://github.com/loro-dev/loro/releases)). This note builds on [Automerge Hexane v1 / `redb` / Subduction vs. Loro 1.20](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md) and [Keyhive 0.6 & `automerge-repo 3` Starter](./keyhive-06-relay-access-and-automerge-repo-3-for-id-sync-starter.md).

## Subduction & Sedimentree Architecture

### 1. Sedimentree: Depth-Based Encrypted Strata

**`sedimentree_core`** organizes encrypted log/document fragments into hierarchical strata determined by the **number of leading zero bytes in each fragment's hash** ([inkandswitch/subduction](https://github.com/inkandswitch/subduction)). Peers exchange only compact stratum metadata hashes to compute missing fragments:

- **Zero-Plaintext Relay Sync**: Untrusted relays or sync servers reconcile and store encrypted fragments without ever decrypting document content (pairing naturally with **Keyhive `0.6`**'s Keyline authority graph and causal encryption, [Automerge Nov '26](https://automerge.org/blog/2026-november/)).
- **Incremental Updates**: Only changed encrypted fragments cross the wire.

### 2. Modular Crate & Transport Stack

The Subduction workspace cleanly separates core protocol, crypto, storage, and runtimes (requiring Rust `1.91+`; Wasm via `wasm-pack` and Node.js `22+`):

- **Core & Storage**: `sedimentree_core`, `sedimentree_fs_storage`, `subduction_crypto` (signed payloads and verification witnesses), `subduction_core`, `subduction_tokio` (owned Tokio clients, erased transport connectors, supervised reconnection).
- **Transports**: **`subduction_iroh`** (Iroh QUIC P2P), `subduction_websocket`, `subduction_hyper` (Axum/Tower/Hyper WebSocket upgrades), and `subduction_http_longpoll` (fallback for restrictive corporate firewalls).
- **Wasm & CLI**: `sedimentree_wasm`, `subduction_wasm`, `automerge_subduction_wasm`, and `subduction_cli`—with first-class **Nix flake, NixOS, and Home Manager modules** (`nix run github:inkandswitch/subduction -- server --socket 0.0.0.0:8080`) ([inkandswitch/subduction](https://github.com/inkandswitch/subduction)).

### 3. `automerge-repo 3.0 (Alpha)` Redesign on Subduction

Rebuilding `automerge-repo` on a Sedimentree/Subduction backend simplified the runtime substantially ([Automerge Nov '26](https://automerge.org/blog/2026-november/)):

- **No Central Scheduler**: Each document owns its own state; `Repo` maps **32-byte document IDs** (backward-compatible with 16-byte URL IDs) to documents.
- **Single-Read Parallel Loading & Explicit Errors**: Each document loads in a single storage read with parallel multi-doc loading; edits persist as loose commits and compact asynchronously; write failures surface explicitly instead of retrying silently.
- **New APIs**: `Repo.query()` (observable subscriptions), `DocHandle.hasHeads`, and `DocHandle.changeAt` returning a `Promise` of new heads.
- **Alternative Rust Runtime (`samod`)**: Worth tracking alongside Subduction is `alexjg/samod` (`samod` + sans-IO `samod-core`), an experimental Rust `automerge-repo` implementation targeting JS wire/disk interop and FFI embedding ([alexjg/samod](https://github.com/alexjg/samod)).

## Parallel Benchmark: Loro `1.19.0`–`1.20.0` (Nov–Dec 2026) Sync Hardening

While Automerge is investing in encrypted Sedimentree sync via Subduction, **Loro `1.20.0`** (Dec 4, 2026) focused on untrusted-peer resilience and low-RAM mobile/Wasm footprints ([Loro Releases](https://github.com/loro-dev/loro/releases), [Loro GitHub Org](https://github.com/loro-dev)):

- **Crafted-Update OOM DoS Fix (`#1349`)**: Refuses malformed updates whose run-length columns declare far more rows than their byte payload before allocating memory (previously, a **195-byte** update allocated ~1 GiB and a **207-byte** update requested **16 GiB** before failing).
- **Lazy Container Block Eviction**: Copies small loaded values ($\le 3$ KiB) out of 4 KiB decoded KV blocks so `SharedBlockCache` can evict the parent block—cutting RAM for 75 lazily loaded small containers across 75 blocks from **394 KB to 103 KB** (~74% reduction) while keeping `load_all` zero-copy.
- **SSTable Cache Retention Fix (`#1367`)**: Dropped SSTables now immediately evict their entries from `SharedBlockCache` instead of leaking until `reclaimMemory()`.
- **JSON Binary Interop (`1.19.0`)**: Encodes binary values in JSON updates as `"🦜:binary:<base64>"` while remaining backward-compatible with legacy number-array JSON imports.

## Trade-Offs, Failure Modes & Relevance to `id`, `Fleet`, and `Super`

| Concern                    | Subduction + `automerge-repo 3.0`                                                                                                                                 | Loro `1.20.0`                                                                         |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| Maturity Warning           | Explicitly marked **early release preview / unstable API — do not use in production yet** ([inkandswitch/subduction](https://github.com/inkandswitch/subduction)) | Production `1.20.x` with active Rust, Swift, Python, React Native, and C/FFI bindings |
| Untrusted Relay Encryption | Native via **Sedimentree** + **Keyhive `0.6`**                                                                                                                    | Requires external transport/envelope encryption                                       |
| Native Iroh + NixOS Fit    | First-class **`subduction_iroh`** crate + **NixOS/Home Manager flake modules**                                                                                    | Custom transport glue over `iroh` or `loro-protocol`                                  |

- **Immediate Action (`id` & `Fleet`)**: Stand up an experimental `subduction_iroh` + NixOS test relay for `id` prototype sync (see [Subduction Iroh & NixOS Sync Node Starter](./subduction-iroh-sedimentree-and-nixos-sync-node-for-id-and-fleet-starter.md)), while pinning **Loro `1.20.0+`** for any production-facing CRDT surfaces that ingest untrusted peer updates.

## References

- [inkandswitch/subduction on GitHub](https://github.com/inkandswitch/subduction)
- [Subduction Releases](https://github.com/inkandswitch/subduction/releases)
- [This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)
- [alexjg/samod on GitHub](https://github.com/alexjg/samod)
- [Loro Releases (`loro-dev/loro`)](https://github.com/loro-dev/loro/releases)
- [Loro GitHub Organization](https://github.com/loro-dev)

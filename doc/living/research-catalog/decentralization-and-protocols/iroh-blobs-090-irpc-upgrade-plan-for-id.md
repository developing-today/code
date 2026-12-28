---
slug: iroh-blobs-090-irpc-upgrade-plan-for-id
title: "Migrating id to iroh-blobs 0.90–0.105.0 irpc Namespace APIs & Decoupled Iroh 1.0+ Protocols"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-06-25"
related_items:
  - iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026.md
  - ../protocols-standards/irpc-iroh-local-remote-rpc-framing.md
  - ../software-tools/iroh-blobs-0105-irpc-bao-chunk-groups.md
---

# Migrating `id` to `iroh-blobs` `0.90`–`0.105.0` `irpc` Namespace APIs & Decoupled `Iroh 1.0+` Protocols

- **Revision**: `r2` (deep dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

While the original migration plan targeted `iroh-blobs v0.90` (July 2025), upstream `n0-computer/iroh-blobs` reached **`v0.105.0`** on **November 13, 2026**—bringing **`irpc 1.0`** stabilization (`#335`), **`iroh 1.4.1+`** alignment, a critical **provider event-mask security fix** (an October 2026 bug previously allowed _any peer_ to push blobs into a provider's store), **GC TOCTOU fixes (`0.104.1`)**, **`CrashConsistency::ProcessCrash` / `PowerLoss` (`#352`/`#353`)**, and non-blocking browser `mem-store` hashing (`#323`) ([`iroh-blobs` CHANGELOG](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md), [Iroh Blog](https://www.iroh.computer/blog)).

Therefore, `id` should **skip intermediate `0.90`–`0.103` canary snapshots** and migrate directly to **`iroh-blobs >= 0.105.0` + `irpc 1.0` + `iroh >= 1.4.1`**, decoupling unused `iroh-docs` and `iroh-gossip` crates to shrink native, Android, and Wasm binary footprints.

## 2. Evolution & Mandatory Security/Correctness Milestones (`0.90` → `0.105.0`)

| Version                           | Date         | Critical API, Security & Reliability Changes                                                                                                                                                                                                                                                                                                                                                                        | Why `id` Must Target `>= 0.105.0`                                                                                                                |
| :-------------------------------- | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.90.0`**                      | Jul 4, 2025  | Ground-up rewrite of `fs-store` & `mem-store`; unified `irpc` namespace sub-APIs (`tags`, `remote`, `downloader`, per-blob, store-wide); 16 KiB Bao chunk-group outboards (~0.39% metadata overhead)                                                                                                                                                                                                                | Eliminates `0.35.x`'s two-tier in-process vs. remote API split ([Upgrade Guide](https://www.iroh.computer/blog/iroh-blobs-0-90-changes))         |
| **`0.104.0` / Security Advisory** | Oct 19, 2026 | Fixed **provider event-mask bug** that allowed **any peer to push blobs** into a provider's store; began road to `1.0`                                                                                                                                                                                                                                                                                              | Security floor: never deploy unpatched pre-Oct-2026 `iroh-blobs` providers on public/mesh networks ([Iroh Blog](https://www.iroh.computer/blog)) |
| **`0.104.1`**                     | Nov 4, 2026  | Fixed GC mark-phase TOCTOU (`#248`), captured protect set after mark phase (`#240`), protected live writes during GC (`#324`), stopped GC task keeping store alive (`#331`), **non-blocking browser thread hashing in `mem-store` (`#323`)**, bumped `iroh` to `1.4.1` (`#318`)                                                                                                                                     | Prevents silent live-blob deletion under concurrent writes and UI freezes in `id-web` Wasm                                                       |
| **`0.105.0`**                     | Nov 13, 2026 | **Updated to `irpc 1.0` (`#335`)**; `Store::from_client` for custom backends (`#259`); streaming tag/temp-tag listings (`#344`); consistent event-mask rules with **`observe` disabled by default (`#271`)**; `CrashConsistency::ProcessCrash` (`#353`) & `PowerLoss` (`#352`); sync imported blobs before marking complete (`#351`); protocol rule state machines (`#342`); empty hash answered in client (`#341`) | **Recommended migration target**: combines `irpc 1.0`, safe-by-default event masks, crash durability, and custom store hooks                     |

## 3. Staged Migration Plan for `id`

### Phase 1 — Dependency Decoupling & Version Pinning

1. Pin compatible crate versions together in workspace `Cargo.toml`: `iroh >= 1.4.1`, `iroh-blobs >= 0.105.0`, `irpc >= 1.0`, and `blake3 >= 1.8.9`.
2. Drop unused `iroh-docs` and `iroh-gossip` dependencies from crates that only need blob transfer or raw QUIC streams; record before/after `cargo tree` dependency counts and stripped release binary sizes for Linux, Android, and `wasm32`.
3. Gate any `rand`-using helpers behind `iroh-blobs`'s new `unstable-util` feature (`#305`) only if strictly needed.

### Phase 2 — Mapping `id` Retention & Store Operations to `irpc` Sub-APIs

1. **Tags & GC Handover**: Map every persistent `id` attachment/snapshot to a named tag via the `tags` sub-API, and verify temporary-to-named tag handover (`gc_temp_to_named_handover`, `#340`) so background GC cannot sweep in-flight uploads. Note that `0.105.0` streams tag and temporary-tag listings (`#344`)—update callers expecting `Vec` snapshots to consume async streams.
2. **Crash Consistency**: Configure `fs-store` with `CrashConsistency::ProcessCrash` (default safe desktop/mobile balance) or `CrashConsistency::PowerLoss` on critical `Fleet` storage nodes (`#352`/`#353`), relying on `#351` to `fsync` imported blobs before marking them complete.
3. **Provider Event Mask Hardening**: Explicitly configure provider event masks (now `observe` disabled by default in `#271`) so remote peers cannot push unsolicited blobs into an `id` node's store, and verify push-outcome reporting (`#348`) on authorized sync paths.
4. **Custom Store & Empty-Hash Handling**: Evaluate `Store::from_client` (`#259`) if `id` wraps custom storage/audit hooks, and remove any store-side special-casing for the empty BLAKE3 hash (now answered directly in the client in `#341`).

### Phase 3 — Verification & Rollout Gates

1. Run `fs-store` shutdown tests confirming requests after shutdown return structured errors rather than panicking (`#330`).
2. Verify `id-web` (`mem-store`) large-blob imports do not block the browser main thread (`#323`) and pair with `blake3` `wasm32_simd`.
3. Confirm Windows cross-drive `TryReference` exports fall back cleanly to copy (`#361`) if supporting Windows `id` builds.

## 4. Failure Modes & Trade-Offs

| Risk / Failure Mode                    | Root Cause                                                                                        | Mitigation in `id`                                                                                                            |
| :------------------------------------- | :------------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------- |
| **Unauthorized Remote Blob Push**      | Pre-Oct-2026 event-mask bug allowed any peer to push blobs into a provider store                  | Pin `iroh-blobs >= 0.105.0` (`#271`, `observe` off by default) + add integration test asserting unauthorized push is rejected |
| **GC Sweeping Live Concurrent Writes** | Pre-`0.104.1` mark-phase TOCTOU (`#248`, `#240`, `#324`)                                          | Pin `>= 0.105.0` and always hold temporary tags until named tag handover completes                                            |
| **Pre-1.0 Breaking Churn (`0.105.0`)** | `iroh-blobs` itself is still pre-`1.0` even though `iroh` (`1.4.1`) and `irpc` (`1.0`) are `1.0+` | Isolate `iroh-blobs` behind an internal `id` trait/facade module and pin exact versions in `Cargo.lock`                       |
| **Power-Loss Fsync Latency**           | `CrashConsistency::PowerLoss` syncs data files on every import (`#352`)                           | Use `ProcessCrash` for interactive clients and `PowerLoss` strictly on durable `Fleet` archive nodes                          |

## 5. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm (`id-web`)**: `0.104.1` (`#323`) fixed `mem-store` hashing blocking the browser thread, and decoupling `iroh-docs`/`iroh-gossip` directly trims Wasm bundle size.
- **Android (`id-android` / Launchpad)**: Leaner dependency tree speeds up `cargo-ndk` cross-compiles and reduces `.so` size ahead of 16 KB alignment packaging; `iroh` also announced first-party Kotlin/Swift/Python/JS bindings (June 15, 2026) ([Iroh Blog](https://www.iroh.computer/blog)).
- **Desktop / Homelab (`Fleet` / `Super`)**: `fs-store` crash consistency (`#351`–`#353`) + `irpc 1.0` lets `Super` embed `iroh-blobs` in-process locally and expose the same store over `noq`/`iroh` QUIC in `Fleet` clusters.

## 6. Evidence Classification

### Verified Facts

- `iroh-blobs 0.105.0` (Nov 13, 2026) updated to `irpc 1.0` (`#335`), added `Store::from_client` (`#259`), streamed tag listings (`#344`), disabled `observe` by default with consistent event masks (`#271`), added `CrashConsistency::ProcessCrash` (`#353`) and `PowerLoss` (`#352`), synced imported blobs before completion (`#351`), and answered empty hashes in the client (`#341`) ([`iroh-blobs` CHANGELOG](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)).
- `iroh-blobs 0.104.1` (Nov 4, 2026) fixed GC mark-phase TOCTOU (`#248`, `#240`, `#324`), non-blocking browser `mem-store` hashing (`#323`), and bumped `iroh` to `1.4.1` (`#318`) ([`iroh-blobs` CHANGELOG](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)).
- Upstream published an October 2026 security fix warning that an `iroh-blobs` event-mask bug allowed any peer to push blobs into a provider's store ([Iroh Blog](https://www.iroh.computer/blog)).

### Vendor / Community Claims

- Upstream frames `iroh-blobs 0.104+` as the start of the final road to `iroh-blobs 1.0` ([Iroh Blog](https://www.iroh.computer/blog)).

### Speculation & Open Prototype Questions

- Exact binary-size and compile-time reduction in `pkgs/id` after dropping `iroh-docs`/`iroh-gossip` and bumping to `iroh-blobs 0.105.0` + `irpc 1.0` has not yet been measured in our workspace.

## 7. Relevance to `developing-today/code`

- **`id`**: Execute the 3-phase upgrade directly to `iroh-blobs >= 0.105.0` + `irpc 1.0` + `iroh >= 1.4.1`, closing the unauthenticated-push event-mask flaw and GC TOCTOU races while streamlining tag/GC code.
- **Fleet**: Use `CrashConsistency::PowerLoss` on durable homelab archive nodes and leverage `Store::from_client` + `irpc 1.0` for uniform local/remote Nix and artifact blob serving.
- **Super**: Benefit from `irpc 1.0` zero-serialization local store embedding during dev and leaner workspace builds without unused `iroh-docs`/`iroh-gossip`.
- **Launchpad & Roc (`#28437`)**: Smaller Android `.so` binaries and non-blocking `mem-store` Wasm hashing directly improve mobile/web ROC Arcade cartridge loading.

## 8. Primary Citations & Related Research

- [`n0-computer/iroh-blobs` `CHANGELOG.md` (`0.104.1` & `0.105.0`, Nov 2026)](https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md)
- [Iroh Blog — `iroh-blobs` Security Fix, `irpc 1.0`, & Release Index](https://www.iroh.computer/blog)
- [Iroh Blog — `iroh-blobs v0.90` Upgrade Guide (Jul 4, 2025)](https://www.iroh.computer/blog/iroh-blobs-0-90-changes)
- Parent deep dive: [Iroh `0.90` Canary Series & `1.0` Roadmap](./iroh-090-canary-and-10-roadmap-2025-2026-protocol-decoupling-irpc-rewritten-iroh-blobs-and-browser-wasm-milestones-2026.md)
- Companion deep dives: [`irpc 1.0` Unified Local/Remote QUIC RPC Framing](../protocols-standards/irpc-iroh-local-remote-rpc-framing.md) and [`iroh-blobs` `0.90`–`0.105` & 16 KiB Bao Chunk Groups](../software-tools/iroh-blobs-0105-irpc-bao-chunk-groups.md)

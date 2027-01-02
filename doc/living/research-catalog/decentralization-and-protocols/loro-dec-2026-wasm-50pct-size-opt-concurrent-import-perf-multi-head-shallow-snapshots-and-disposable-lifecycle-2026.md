# Loro CRDT (Dec 2026): ~50% WASM Size Reduction, Concurrent Import Fixes, Multi-Head Shallow Snapshots, and Lifecycle Hardening

- **Series:** `research-library-lane2-b239-v1` (Lane 2 — Decentralization & Protocols)
- **Tracking:** `Refs #20785`
- **Date:** 2027-01-01
- **Scope:** December 2026 engineering updates in [`loro-dev/loro`](https://github.com/loro-dev/loro/releases) ([changelog](https://loro.dev/changelog), [`context/wasm-size-optimization.md`](https://github.com/loro-dev/loro/blob/main/context/wasm-size-optimization.md)), including the ~50% `loro-crdt` `.wasm` shrink with v3 source maps, O(N²)/O(N) sync & import regression fixes, multi-head shallow snapshot Phase 1 support, `fromSnapshotPaged`, and `Awareness`/`EphemeralStore` disposal semantics.

## Executive Summary

Through December 2026, Loro closed several real-world local-first production bottlenecks across **WASM bundle size**, **concurrent sync scaling**, and **browser resource ownership**:

1. **Nearly 50% `.wasm` binary size reduction** (verified 2026-12-07 in [`context/wasm-size-optimization.md`](https://github.com/loro-dev/loro/blob/main/context/wasm-size-optimization.md)) while keeping `[profile.release]` at `opt-level = 3`, preserving `loro-crdt-map` v3 source maps, and retaining **Safari 16.0–16.3 compatibility** (no WebAssembly `reference-types`).
2. **Eliminated quadratic/linear regressions** in concurrent text imports (`#1437`, `4fbd091`), small-container `toJSON()` (`#1434`, `da192eb`), and bidirectional DAG-walk sync (`ad8a3e2`).
3. **Multi-head shallow snapshot import (Phase 1)** (`99e7619`) plus `LoroDoc.fromSnapshotPaged(bytes, true)` buffer-transfer loading and explicit `destroy()` / `free()` / `[Symbol.dispose]()` lifecycle ownership on `Awareness` and `EphemeralStore` wrappers (`ed1fbc0`).

## Technical Breakdown of Dec 2026 Changes

| Area                                   | Commit / PR                                       | Change & Impact                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| -------------------------------------- | ------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| WASM bundle & source maps              | `wasm-size-optimization.md` (verified 2026-12-07) | Cut release `loro-crdt` `.wasm` size by nearly **50%** while preserving full public API, `opt-level = 3`, and no `reference-types` (Safari 16.0–16.3 compat). Extracts v3 sourcemaps into `crates/loro-wasm-map/`, strips DWARF with `loro-wasm-tools strip-dwarf`, and rewrites sourcemaps via pinned Binaryen `version_119` (`wasm-opt -ism/-osm/-osu`).                                                                                                                                                                                                                                                                             |
| Concurrent text import scaling         | `4fbd091` / `#1437`                               | Cached verified cold-block headers inside a scoped `ChangeHeaderReader` during `try_latest_critical_version_below_meet`, eliminating an **O(N²)** cold-block re-parse/re-verify regression after `fork()` and `detach()`/`attach()`. Added a memory-budget-tracked `ConcurrentImportCache` on `DiffCalculator` to keep consecutive small concurrent text imports **O(log N)** (cleared automatically at sync points).                                                                                                                                                                                                                  |
| Small-container `toJSON()`             | `da192eb` / `#1434`                               | Fixed `toJSON()` on individual small containers scaling with whole-document size once encoded state exceeds **1 MiB**; stopped read-only handler queries (`LoroTree.getNodes()`) from marking flushed containers dirty.                                                                                                                                                                                                                                                                                                                                                                                                                |
| Bidirectional sync DAG walk            | `ad8a3e2`                                         | Fixed an **O(N)** per-round DAG walk regression in `_find_meet_and_mode` during concurrent bidirectional syncs by terminating as soon as either side's queue is empty.                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Multi-head shallow snapshots (Phase 1) | `99e7619`                                         | Safely **imports** shallow snapshots rooted at a multi-head critical version while keeping formal exports (`Snapshot`, `ShallowSnapshot`, `StateOnly`) single-head or empty for backward compatibility with older clients.                                                                                                                                                                                                                                                                                                                                                                                                             |
| Paged snapshot & wrapper lifecycle     | `ed1fbc0`                                         | Releases unused history, snapshot buffers, undo provenance/remaps, and ephemeral state sooner; prevents cycles when inserting detached containers; hardens WASM JS/Proxy boundary reads and undo callback cleanup; fixes `PackedText` source compaction. Adds `LoroDoc.fromSnapshotPaged(bytes, true)` buffer transfer and gives `Awareness`/`EphemeralStore` wrappers `destroy()`, `free()`, and `[Symbol.dispose]()` (callers must dispose the wrapper, not `wrapper.inner`). `EphemeralStoreWasm` adds `hasEntries()` (including tombstones awaiting expiration) while `loro.js` aligns `isEmpty()` with live visible entries only. |

## Baseline Context: `v1.9.0` Query & Bundler Stack

These December 2026 patch/optimization updates build on Loro's [`v1.9.0` foundation](https://loro.dev/changelog/v1.9.0) (2026-10-22):

- **RFC 9535 JSONPath** across Rust and WASM (`#848`, commit `21d13218`) with Pest-based parser and `in`/`contains` filters (note: per [`JSONPath docs`](https://loro.dev/docs/advanced/jsonpath), `count()`, `length()`, `value()`, `match()`, and `search()` parse/reserve syntax while returning unimplemented evaluation errors).
- **First-class source maps** via `loro-wasm-tools` (`#836`) and `loro-wasm-map` (`#844`), zero-override `esbuild`/`rsbuild` WASM imports (`#852`, `#851`), and Bun runtime streaming/CI support (`#827`–`#834`).

## Design Trade-Offs & Failure Modes

1. **Backward-compatible shallow snapshot asymmetry (`99e7619`):** Importing multi-head shallow snapshots before exporting them avoids breaking older clients, but heterogeneous fleets must not assume exported shallow snapshots will be multi-head yet.
2. **Double-free / leak trap on WASM wrappers (`ed1fbc0`):** Callers migrating from older Loro code that freed `wrapper.inner` directly must switch to `wrapper.destroy()`, `wrapper.free()`, or JS explicit resource management (`using` / `[Symbol.dispose]()`).
3. **Safari 16 baseline vs. `reference-types`:** Holding back WebAssembly `reference-types` keeps Safari 16.0–16.3 working cleanly, trading away minor JS/WASM call-boundary ergonomics.
4. **Template reuse memory trade-off:** Repeated large-document reads reuse private JS templates automatically—trading higher JS memory/setup cost for faster repeated reads.

## Concrete Relevance to `id`

1. **Re-baseline `id` web WASM budgets.** Our prior comparison (`automerge-35-vs-loro-120-wasm-budget-for-id-web.md`) should be re-measured against the Dec 2026 ~50% `.wasm` reduction while keeping the same DWARF-strip + `wasm-opt -ism/-osm/-osu` sourcemap pipeline idea for `id`'s own Rust/WASM modules.
2. **Adopt `ConcurrentImportCache`-style bounded caching** if `id` implements cold-block verification across forked CRDT histories.
3. **Use `[Symbol.dispose]()` on CRDT host wrappers** in `id`'s browser/TypeScript layer to eliminate leaked ephemeral/awareness handles.
4. **Track `fromSnapshotPaged(bytes, true)`** for zero-copy snapshot transfer when hydrating large local-first documents from IndexedDB/OPFS.

## Related Research Notes

- [Loro CRDT and diamond-types late-2026 refresh](./loro-crdt-and-diamond-types-late-2026-refresh.md)
- [Automerge 3.5 vs Loro 1.20 vs Yjs 13.6 CRDT comparison: memory, Fugue, and WASM bundle trade-offs](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
- [Automerge 3.5 vs Loro 1.20 WASM budget for id web](./automerge-35-vs-loro-120-wasm-budget-for-id-web.md)
- [Automerge Hexane v1, redb, and Subduction vs Loro 1.20 shallow snapshots and WASM](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
- [IETF QUIC NAT traversal (n0 draft-01, Dec 2026), QUIC Address Discovery draft-01, and multipath qlog for iroh/noq](./ietf-quic-nat-traversal-n0-draft-01-dec-2026-quic-address-discovery-draft-01-and-multipath-qlog-for-iroh-noq-id-and-fleet-2026.md)

## Follow-Up Queue (Lane 2)

- **`draft-seemann-quic-nat-traversal-04` vs `draft-bruynooghe-n0-quic-nat-traversal-01` wire-format delta** ([`draft-seemann-04`](https://datatracker.ietf.org/doc/draft-seemann-quic-nat-traversal/), Nov 2, 2026; [`draft-bruynooghe-01`](https://datatracker.ietf.org/doc/draft-bruynooghe-n0-quic-nat-traversal/), Dec 22, 2026): compare `ALTERNATIVE_ADDRESS` / `PUNCH_GRANT` / `MAX_PUNCH_GRANTS` / `PUNCH_DONE` against `noq`'s provisional `ADD_ADDRESS` / `REMOVE_ADDRESS` / `REACH_OUT` (`0x3d7f90..0x3d7f93`) and track convergence before `2027-06-25` draft expiry.
- **`iroh 1.7.0` / `noq 1.7.0` multi-packet PQ `ClientHello` close fix** ([blog](https://www.iroh.computer/blog/iroh-1-7-0), Dec 10, 2026; `noq#892` / PR `#943`): verify `iroh-relay` and `iroh-dns-server` `aws-lc-rs` preference when both `tls-ring` and `tls-aws-lc-rs` features are enabled.

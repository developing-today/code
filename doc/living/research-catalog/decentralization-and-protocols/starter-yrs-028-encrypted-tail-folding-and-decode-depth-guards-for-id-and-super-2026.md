# Starter Draft: `yrs 0.28` Encrypted Tail-Folding & Decode-Depth Guards for `id` and `super`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b049`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [`yrs` (`0.25.0`–`0.28.2`) Deep Dive](./yrs-025-to-028-2025-2026-rust-yjs-crdt-ywasm-c-ffi-deep-nesting-dos-and-reporter-node-rewrite-2026.md)

## Goal

Define a safe, future-proof Rust CRDT wrapper over `yrs 0.28.2` for `id` and `super` that prevents untrusted-peer stack-overflow DoS and isolates callers from the upcoming `y-crdt#795` lockless `Reporter`/`Node` API break.

## Concrete Integration Pattern

1. **Isolate `yrs` behind an internal `SyncDoc` trait**: Do not expose `yrs::Doc: Clone + Sync` or observer closures across crate boundaries; return explicit delta structs from `commit()` so porting to `y-crdt#795`'s `Reporter` trait is a one-module swap.
2. **Ingress Depth & Merge Guards**: Reject untrusted Yjs binary updates whose nested `Any` or shared-type depth exceeds a configurable ceiling (e.g., 64 levels, preventing the ~600-level / 1.2 KB stack overflow noted in [`rinch#3346`](https://github.com/joeleaver/rinch/issues/3346)), and add out-of-order `Update::merge_updates` property tests covering [`y-crdt#798`](https://github.com/y-crdt/y-crdt/issues/798).
3. **Encrypted Snapshot + Append-Only Tail Folding**: Adopt the [FUTO Notes](https://gitlab.futo.org/futo-notes/futo-notes/-/blob/main/docs/plan/crdt-sync-and-sharing.md?ref_type=heads) pattern—store an encrypted compacted `yrs` snapshot + optional plaintext/Markdown fallback alongside an append-only encrypted update tail, allowing any authenticated device to fold tails locklessly.

## Open Questions

- Benchmark `yrs 0.28.2` vs. [Loro 1.20](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md) memory growth on 10K-edit `super` workspaces before committing to long-term tombstone retention.

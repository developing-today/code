# `yrs` (`0.25.0`–`0.28.2`, Nov 2026): Rust Yjs CRDT, `ywasm`, C-FFI, Deep-Nesting DoS & the `#795` Reporter/Node Rewrite

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b049`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Automerge 3.5 vs. Loro 1.20 vs. Yjs 13.6](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [TinyBase v5.4–v7 & Durable Objects](./tinybase-v54-to-v7-2025-2026-reactive-local-first-mergeablestore-lww-crdt-cloudflare-durable-objects-and-tinytick-2026.md)
  - [Starter: `yrs 0.28` Encrypted Tail-Folding & Decode-Depth Guards for `id` and `super`](./starter-yrs-028-encrypted-tail-folding-and-decode-depth-guards-for-id-and-super-2026.md)

## 1. Executive Summary & Ecosystem Position

`yrs` (part of the [y-crdt](https://lib.rs/crates/yrs) polyglot workspace by Bartosz Sypytkowski, Kevin Jahns, and 48 contributors) is the canonical Rust port of the Yjs YATA CRDT algorithm. As of `0.28.2` (November 19, 2026), the crate reaches ~719K monthly downloads across 155 dependent crates (~32K SLoC, MIT) and maintains wire compatibility with Yjs update binary formats `v1` and `v2`, state vectors, delta diffs, subdocuments, undo management, and shared types (`Text`, `Array`, `Map`, `XmlFragment`, `XmlElement`, `XmlText`, `XmlHook`). Its ecosystem spans `ywasm` (WebAssembly bindings for browsers/Workers), C-FFI (Swift/Java/Android), `pycrdt` (Python), and native Ruby bindings like [`yrby`](https://github.com/jpcamara/yrby/blob/main/CHANGELOG.md) (`yrs 0.27.2` + `y-websocket` + Awareness).

Late 2026 surfaces two critical realities for adopters in `id`, `super`, and `launchpad`:

1. **Production convergence & DoS hardening matters**: Recent field reports expose a pending-update retry bug in `Update::merge_updates` on `0.27.3`–`0.28.2` ([`y-crdt#798`](https://github.com/y-crdt/y-crdt/issues/798)) and recursive stack-overflow vectors on untrusted nested updates ([`rinch#3346`](https://github.com/joeleaver/rinch/issues/3346)).
2. **A breaking architectural rewrite (`y-crdt#795`) is in flight**: Upstream plans to remove `Doc`'s internal locking (`Clone`/`Sync`), replace Observers with a commit-time `Reporter` trait, unify transactions into `Transaction<D>`, and replace typed refs with `NodeID`/`NodeRef<Txn>`.

## 2. Architecture & Evolution (`0.25.0` → `0.28.2` → `#795`)

### YATA Block Store & Encoding

- **Verified**: `yrs` models document mutations as composable blocks integrated into a doubly-linked YATA block store, supporting compact `v1`/`v2` binary updates, state-vector diffs, transaction origins, and cross-platform Unicode code-point indexing ([Lib.rs `yrs`](https://lib.rs/crates/yrs)).
- **Verified (Production Adoption Pattern)**: [FUTO Notes' Nov 2026 CRDT sync architecture](https://gitlab.futo.org/futo-notes/futo-notes/-/blob/main/docs/plan/crdt-sync-and-sharing.md?ref_type=heads) adopts `yrs 0.27+` (lifting Rust toolchain pins past `1.89` to fix UTF-16 cursor-position workarounds) with an encrypted three-part frame: plain header (format version, key ID, root CRDT ID), compacted `yrs` snapshot, and plain Markdown fallback, paired with an append-only encrypted update tail (~hundreds of bytes per edit) and lockless client-side folding. Because a `yrs` state is already a compacted snapshot, any client can fold the tail into a new state snapshot without server-side coordination.

### Upcoming `#795` Rewrite (WIP as of Dec 2026)

Documented in downstream porting plans ([`rinch#3346`](https://github.com/joeleaver/rinch/issues/3346), referencing upstream `y-crdt#795` and `y-crdt#800`):

- **Lockless `Doc`**: Drops internal `Arc`/locks so `Doc` is a plain Rust struct (`&Doc` to read, `&mut Doc` to write; neither `Clone` nor `Sync`), removing the `sync` feature and internal async machinery.
- **`Reporter` Replaces Observers**: A `Reporter` trait passed to `commit` reports exact transaction deltas (`Delta` API with `DeltaFormatter` for snapshots, attribution, and diffs), eliminating callback re-entrancy and eager observer allocations.
- **Unified `Transaction<D>` & `NodeID`/`NodeRef<Txn>`**: Replaces `Transaction`/`TransactionMut` and separate `TextRef`/`ArrayRef`/`MapRef`/XML refs; map entries become `attrs`, and `UndoManager` drops internal timers in favor of explicit `track`/`capture`.
- **FFI Shift**: The C-FFI layer is slated to move toward JSON payloads rather than fine-grained pointer handles.

## 3. Failure Modes, Security & Trade-Offs

| Risk Area                                | Verified Detail                                                                                                                                                                                                                                                                                | Mitigation for `id` / `super`                                                                                                                                                                                                                                  |
| :--------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Recursive Delete / GC Stack Overflow** | On `0.28.2`, `TransactionMut::delete` and `ItemContent::gc` recurse over nested shared types; downstream `rinch` carries a work-list patch tested to 5,000 nesting levels on a 1 MiB stack ([`rinch#3346`](https://github.com/joeleaver/rinch/issues/3346)).                                   | Enforce strict nesting-depth caps before applying untrusted peer updates, or patch delete/GC to iterative work lists.                                                                                                                                          |
| **Nested `Any` Decode DoS**              | Decoding, encoding, or dropping nested `Any` payloads recurses and overflows a 1 MiB stack at ~600 levels (~1.2 KB payload) ([`rinch#3346`](https://github.com/joeleaver/rinch/issues/3346)).                                                                                                  | Validate/reject untrusted `yrs` update frames above a bounded nesting depth (e.g., 64 levels) at the sync ingress boundary.                                                                                                                                    |
| **Merged Pending Update Stall**          | [`y-crdt#798`](https://github.com/y-crdt/y-crdt/issues/798) (Dec 8, 2026) reports that an update produced by `Update::merge_updates` can leave pending updates unretried on `0.27.3` and `0.28.2` (whereas `0.21.3` converged).                                                                | Add property-based out-of-order merge convergence tests in CI before upgrading `yrs` minor versions.                                                                                                                                                           |
| **Unbounded History Growth**             | Long-lived collaborative docs accumulate tombstone/metadata overhead; FUTO Notes explicitly designates Loro as its fallback if `yrs` history growth degrades sync ([FUTO Notes](https://gitlab.futo.org/futo-notes/futo-notes/-/blob/main/docs/plan/crdt-sync-and-sharing.md?ref_type=heads)). | Pair `yrs` with periodic snapshot folding and compare against [Loro 1.20 / Automerge 3.5](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md) for long-history docs. |

## 4. Cross-Platform, Wasm & Android Implications

- **Browser & Cloudflare Workers**: `ywasm` compiles `yrs` to WebAssembly, while pure JS Yjs remains lighter for browser-only apps unless Rust-side business logic already runs in Wasm.
- **Android & iOS**: `yrs` avoids embedding Node/V8 on mobile; native Rust cores (via UniFFI or C-FFI) share identical Yjs `v1`/`v2` wire encodings with browser clients. Wait for `#795` stabilization before investing heavily in deep C-FFI bindings, as the FFI boundary is changing.
- **Rust Toolchains**: Moving to `yrs 0.27+` requires modern Rust toolchains (`>= 1.89` in downstream reports).

## 5. Concrete Relevance to `developing-today/code`

- **`id` & `super` local-first sync**: `yrs 0.28.2` enables Rust-native Yjs-compatible collaborative editing and state folding over Iroh or NATS without a JS runtime, while the encrypted-snapshot + append-only update-tail pattern fits zero-knowledge sync relays cleanly.
- **Architecture discipline**: Wrap `yrs` behind an internal `SyncDoc` trait now—avoiding direct exposure of `Doc: Clone + Sync` or `Observer` callbacks—so adopting the `#795` lockless `Reporter`/`Node` API later is a localized adapter swap rather than a repo-wide rewrite.

## 6. Verification & Epistemic Status

- **Verified facts**: `yrs 0.28.2` release date/metrics ([Lib.rs](https://lib.rs/crates/yrs)), `y-crdt#798` merge-update convergence bug ([GitHub](https://github.com/y-crdt/y-crdt/issues/798)), `#795` WIP scope and recursive nesting stack-overflow behavior ([`rinch#3346`](https://github.com/joeleaver/rinch/issues/3346)), FUTO Notes `yrs 0.27+` encrypted-tail folding architecture ([GitLab](https://gitlab.futo.org/futo-notes/futo-notes/-/blob/main/docs/plan/crdt-sync-and-sharing.md?ref_type=heads)).
- **Speculation / Open Questions**: Exact release timeline and final crates.io version number for `#795` (`0.29` vs. `1.0`) remain unannounced as of December 2026.

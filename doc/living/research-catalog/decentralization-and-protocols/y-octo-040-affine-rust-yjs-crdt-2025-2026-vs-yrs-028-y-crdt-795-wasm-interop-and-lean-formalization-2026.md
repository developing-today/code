# `y-octo` (`0.4.0`, AFFiNE Rust Yjs CRDT, `2025`–`2026`) vs. `yrs 0.28.2` & `y-crdt#795`: Architecture, Wasm Interop & Lean Formalization

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b050`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [`yrs` `0.25`–`0.28.2` & `y-crdt#795` Rewrite Deep Dive](./yrs-025-to-028-2025-2026-rust-yjs-crdt-ywasm-c-ffi-deep-nesting-dos-and-reporter-node-rewrite-2026.md)
  - [Automerge 3.5 vs. Loro 1.20 vs. Yjs 13.6 Comparison](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
  - [Starter: `y-octo 0.4.0` vs. `yrs 0.28.2` Interop Matrix & Fallback Eval for `id` and `super`](./starter-y-octo-040-vs-yrs-028-interop-matrix-and-fallback-eval-for-id-and-super-2026.md)

## 1. Executive Summary

Built by the AFFiNE team as an independent, clean-room Rust implementation of the Yjs CRDT wire protocol ([`yjs/yjs` README](https://github.com/yjs/yjs)), **`y-octo`** (`0.4.0` + `y-octo-wasm`) has emerged as the primary Rust alternative to [`yrs` (`0.28.2`)](./yrs-025-to-028-2025-2026-rust-yjs-crdt-ywasm-c-ffi-deep-nesting-dos-and-reporter-node-rewrite-2026.md) for teams needing Yjs binary interoperability across Rust servers, Node.js native addons, and WebAssembly. In late 2026, `y-octo` stands out for two reasons: verified cross-implementation Yjs wire compatibility (`238/238` multi-engine interop/Wasm/thread smoke tests alongside JS `yjs` and `yrs 0.28.2`, per [AFK-surf/pion-packages](https://github.com/AFK-surf/pion-packages)) and formal modeling in Lean (`crdt/y-octo`, 3,100 declarations indexed in MIT CBA's [GigaLean](https://gigalean.org/) directory).

## 2. Architecture & Comparison vs. `yrs 0.28.2` / `y-crdt#795`

| Dimension                     | `y-octo` (`0.4.0`)                                                                                                                        | `yrs` (`0.28.2` → `#795`)                                                                                    |
| :---------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------- |
| **Origin & Stewardship**      | AFFiNE (`toeverything/y-octo`), driven by real-world large workspace/canvas sync in Rust/Node/Wasm                                        | `y-crdt` community (Bartosz Sypytkowski & Kevin Jahns), canonical Rust Yjs port (~719K/mo downloads)         |
| **Wire Compatibility**        | Yjs binary update format (`v1`), tested 238/238 against `yjs` + `yrs 0.28.2` ([pion-packages](https://github.com/AFK-surf/pion-packages)) | Yjs `v1` & `v2` binary formats, state vectors, subdocs, UndoManager                                          |
| **API Stability (Late 2026)** | Compact `0.4.x` API (`y-octo`, `y-octo-wasm`, Node N-API bindings)                                                                        | Undergoing major breaking rewrite in `y-crdt#795` (dropping `Doc` locks/Observers for `Reporter`/`Node` API) |
| **Verification & Safety**     | Modeled in Lean (`crdt/y-octo`, 3,100 decls on [GigaLean](https://gigalean.org/))                                                         | Active fuzzing/issue tracking; `0.28.2` currently has recursive-nesting DoS & `merge_updates` `#798` caveats |

## 3. Trade-Offs & Failure Modes

- **Smaller Community Ecosystem**: Unlike `yrs` (155 dependent crates, `pycrdt`, `yrby`, mature `v2` encoding), `y-octo` is primarily optimized around AFFiNE's workload (BlockSuite/Node/Wasm/server merge paths), so third-party Rust wrappers and niche XML/Undo features lag `yrs`.
- **Same Underlying YATA Tombstone Semantics**: Because both `y-octo` and `yrs` implement Yjs's YATA block store for wire compatibility, neither eliminates long-term tombstone growth on massive edit histories—requiring snapshot folding (or [Loro 1.20 / Automerge 3.5](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)) if full edit history must be retained compactly.

## 4. Concrete Relevance to `developing-today/code`

- **Risk Hedge During `y-crdt#795` Churn**: Wrapping CRDT state behind an internal `SyncDoc` trait in `id` and `super` lets us run **cross-engine differential tests** (`yrs 0.28.2` ↔ `y-octo 0.4.0` ↔ JS `yjs`) in CI—catching convergence bugs like `y-crdt#798` immediately and giving us a clean fallback if `#795` migration stalls.

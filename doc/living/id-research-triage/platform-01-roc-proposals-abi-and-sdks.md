# Research-Inventory Triage — Platform & Language Part 1: Roc Proposals (R1–R7), Plaza ABI v2, & SDKs

- **Snapshot commit**: `2ef13b9bbc30f240ab01d0cdcf7c272167e92957`
- **Generated (UTC)**: `2026-12-09T23:07:08Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 16 un-issued `platform-and-language` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0297`, `IDEA-0298`, `IDEA-0311`, `IDEA-0342`, `IDEA-0580`, `IDEA-0581`, `IDEA-0593`, `IDEA-0606`, `IDEA-0608`, `IDEA-0609`, `IDEA-0610`, `IDEA-0611`, `IDEA-0612`, `IDEA-0613`, `IDEA-0614`, `IDEA-0620`).
- **Dedupe evidence**: Checked live open GitHub issues (`#21539`, `#21451`, `#14056`, `#5970`, `#14731`, `#5849`) and `pkgs/id/book/research/idea-inventory.toml`.
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (16 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Reason                                                                                                                                                                  |
| ----------- | ---- | ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0297` | 3    | **Clustered -> Packet P1-H** | Fetch and verify URL-import library bytes against pinned hash before elevating beyond declared-not-checked.                                                                                              |
| `IDEA-0298` | 3    | **Clustered -> Packet P1-E** | Floating-point determinism policy (NaN canonicalization, signed-zero, SIMD inventory, or canonical integer/fixed-point payloads).                                                                        |
| `IDEA-0311` | 3    | **Clustered -> Packet P1-I** | Native tier vs Wasm accepted-platforms variant trade-off ADR.                                                                                                                                            |
| `IDEA-0342` | 3    | **Clustered -> Packet P1-F** | Extend landed `plaza_abi_version()` v1 admission checking in `sandbox.rs` (plus paired `plaza_compiler_dialect_version()`/`plaza_state_codec_version()` getters) to multi-version ABI v1/v2 negotiation. |
| `IDEA-0580` | 3    | **Deduped -> open `#21539`** | Graceful-degradation `cap_state` bootstrap event and `RocCap` runtime grant probes are covered by `#21539`.                                                                                              |
| `IDEA-0581` | 3    | **Clustered -> Packet P1-A** | Terminal + Scoped HTTP (`curl`) custom composed Roc platform profile (`id-term-http-scoped@1`).                                                                                                          |
| `IDEA-0593` | 3    | **Deduped -> open `#21451`** | Pure-Roc `id-graphql-client` layered over `http.request` and `ws.connect` is covered by `#21451`.                                                                                                        |
| `IDEA-0606` | 3    | **Clustered -> Packet P1-D** | Platform-enforced Asset Slot Contract over graph-referenced blobs (`app.toml` + pure Roc `SlotRef` + default packs).                                                                                     |
| `IDEA-0608` | 3    | **Clustered -> Packet P1-A** | Roc Proposal R1: composer-generated typed `CapReq`/`CapResult` capability & purity profiles replacing stringly-typed `RocCap` JSON (`#14056`).                                                           |
| `IDEA-0609` | 3    | **Clustered -> Packet P1-B** | Roc Proposal R2: Plaza ABI v2 per-viewer projections (`view_for`, `layout_for`, `records_for`) and opaque `Secret(a)`.                                                                                   |
| `IDEA-0610` | 3    | **Clustered -> Packet P1-C** | Roc Proposal R3: typed `id-graph` / `id-journal` Roc packages plus `id schema gen-roc` codegen.                                                                                                          |
| `IDEA-0611` | 3    | **Clustered -> Packet P1-D** | Roc Proposal R4: typed declarative component, layout, and asset-slot DSL (`id-ui` v2 replacing string-keyed `Ui.roc`).                                                                                   |
| `IDEA-0612` | 3    | **Clustered -> Packet P1-E** | Roc Proposal R5: deterministic simulation SDK (`id-sim-sdk`: `BitBoard`, `DenseGrid`, `SparseSet` ECS, fixed-point) + fixed-array RFC.                                                                   |
| `IDEA-0613` | 3    | **Clustered -> Packet P1-F** | Roc Proposal R6: upgrade toolchain pin to Roc 0.1.0 + Plaza ABI v2 binary Postcard/CBOR host codec.                                                                                                      |
| `IDEA-0614` | 3    | **Clustered -> Packet P1-G** | Roc Proposal R7 (upstream RFC): stable `roc inspect --json` CLI and exploratory effect-row granularity.                                                                                                  |
| `IDEA-0620` | 3    | **Clustered -> Packet P1-H** | Level 2 (`ReproducibleWithDeps`) pinned content-addressed dependency closure and `dep.read` provider.                                                                                                    |

## 2. Issue-Ready Packets

### Packet P1-A: Roc Proposal R1 — Composer-generated typed capability/purity profiles and `id-term-http-scoped@1`

- **Proposed title**: `feat(roc-composer): generate closed typed CapReq/CapResult capability profiles (R1) and id-term-http-scoped@1`
- **Covers**: `IDEA-0608`, `IDEA-0581`
- **Problem statement**: `RocCap` currently uses stringly-typed JSON envelopes, and terminal apps needing scoped outbound HTTP lack a composed platform profile (`id-term-http-scoped@1`) backed by exact `host[:port]` allowlists.
- **Acceptance criteria**:
  1. `roc-platform-composer` (`#14056`) generates closed `CapReq`/`CapResult` Roc unions from `PROVIDER_REGISTRY.entries()` per declared Track D capability expression.
  2. Ship `id-term-http-scoped@1` exposing `pf.HttpFetch` enforced by `id_caps::http_fetch_url`.

### Packet P1-B: Roc Proposal R2 — Plaza ABI v2 per-viewer projections and opaque `Secret(a)`

- **Proposed title**: `feat(plaza-abi): add Plaza ABI v2 per-viewer projections (view_for, layout_for, records_for) and opaque Secret(a) (R2)`
- **Covers**: `IDEA-0609`
- **Problem statement**: Hidden-information worlds cannot enforce viewer-scoped projection or secret redaction in the type system without Plaza ABI v2 entrypoints and an opaque `Secret(a)` wrapper. (`id_worlds::program_bundle::Viewer` now defines the pre-v2 tagged JSON wire contract for `seat`, `role`, `spectator`, and `public_archive` in `pkgs/id/examples/roc-world/ABI.md`, but ABI v2 projection exports `view_for`, `layout_for`, and `records_for` and opaque `Secret(a)` remain unimplemented.)
- **Acceptance criteria**:
  1. Negotiate optional `view_for`, `layout_for`, and `records_for` entrypoints in Plaza ABI v2.
  2. Provide opaque `Secret(a)` enforcement preventing accidental leakage into public projections.

### Packet P1-C: Roc Proposal R3 — Typed `id-graph`/`id-journal` SDK and `id schema gen-roc` codegen

- **Proposed title**: `feat(roc-sdk): ship typed id-graph and id-journal Roc packages with id schema gen-roc codegen (R3)`
- **Covers**: `IDEA-0610`
- **Problem statement**: World authors hand-encode graph queries, live subscriptions, and linked-list journal entries without compile-time schema checking.
- **Acceptance criteria**:
  1. Publish pure `id-graph` and `id-journal` Roc packages exposing `JournalHandle(entry)`, `GraphQuery(row)`, and `GraphDelta(row)`.
  2. Add `id schema gen-roc` generating typed Roc encoders/decoders from world schemas.

### Packet P1-D: Roc Proposal R4 — Typed `id-ui` v2 DSL and platform-enforced Asset Slot Contract

- **Proposed title**: `feat(id-ui): build typed Ui.Node(msg) declarative DSL (R4) and platform-enforced Asset Slot Contract`
- **Covers**: `IDEA-0611`, `IDEA-0606`
- **Problem statement**: `Ui.roc`'s 1,456-line string-keyed `Element` builder allows runtime attribute mistakes (`#5849`) and lacks compile-time binding to app-declared Asset Slots (`app.toml` + `SlotRef` over graph-referenced default packs).
- **Acceptance criteria**:
  1. Replace string-keyed element construction with a closed `Ui.Node(msg)` DSL enforcing `#5849` attribute rules.
  2. Enforce declared Asset Slots with content-addressed default packs and `SlotRef` validation.

### Packet P1-E: Roc Proposal R5 — Deterministic simulation SDK (`id-sim-sdk`) and floating-point determinism policy

- **Proposed title**: `feat(id-sim-sdk): build pure Roc deterministic simulation SDK (R5) and declare floating-point determinism policy`
- **Covers**: `IDEA-0612`, `IDEA-0298`
- **Problem statement**: Deterministic games and simulations need O(1) bitboard/grid/ECS primitives in pure Roc (using Roc 0.1.0 `var`/`for` FBIP) alongside an explicit floating-point determinism policy (NaN canonicalization, signed-zero, SIMD, or fixed-point mandate).
- **Acceptance criteria**:
  1. Ship `pkgs/id/packages/id-sim-sdk/` (`BitBoard`, `DenseGrid`, `SparseSet` ECS, fixed-point math) and draft fixed-array RFC.
  2. Publish the Wasmtime/Wasm floating-point determinism policy covering NaN canonicalization, signed zero, and SIMD.

### Packet P1-F: Roc Proposal R6 — Roc 0.1.0 toolchain pin, `plaza_abi_version()` negotiation, and binary codec

- **Proposed title**: `feat(roc-toolchain,plaza-abi): upgrade pin to Roc 0.1.0, negotiate plaza_abi_version(), and add Postcard/CBOR host codec (R6)`
- **Covers**: `IDEA-0613`, `IDEA-0342`
- **Problem statement**: The pinned nightly compiler exhibits wasm32 `Str.to_utf8`/`Str.split_on` memory bugs, `plaza_abi_version()` now enforces v1 admission in `pkgs/id/crates/id-worlds/src/sandbox.rs` (alongside the paired `plaza_compiler_dialect_version()` / `plaza_state_codec_version()` profile getters, rejecting non-`1` returns before `plaza_init`) but does not yet negotiate ABI v1/v2, and JSON host serialization adds avoidable overhead.
- **Acceptance criteria**:
  1. Upgrade toolchain pin to released Roc 0.1.0 and pass all guest conformance tests.
  2. Use `plaza_abi_version()` for ABI v1/v2 negotiation and wire the Postcard/CBOR binary host codec.

### Packet P1-G: Roc Proposal R7 — Upstream RFC for `roc inspect --json` and effect-row granularity

- **Proposed title**: `rfc(roc-upstream): draft upstream proposals for roc inspect --json and exploratory effect-row granularity (R7)`
- **Covers**: `IDEA-0614`
- **Problem statement**: Static capability and purity auditing currently relies on fragile source heuristics rather than a stable compiler boundary dump.
- **Acceptance criteria**:
  1. Draft and submit the narrow upstream RFC for `roc inspect --json` (exports, effectfulness, hosted functions, package hashes) and effect-row exploration.

### Packet P1-H: Level 2 (`ReproducibleWithDeps`) pinned CA dependency closure, `dep.read`, and URL-import hash verification

- **Proposed title**: `feat(id-caps,id-worlds): implement Level 2 pinned CA dependency closure (dep.read) and URL-import hash verification`
- **Covers**: `IDEA-0620`, `IDEA-0297`
- **Problem statement**: URL-imported libraries remain `declared-not-checked` until fetched and hash-verified, and Level 2 worlds need `[dependencies.pinned]` verified via `ProfileDispatch::verify_content` before guest execution.
- **Acceptance criteria**:
  1. Fetch and verify URL-import library bytes against pinned hashes before trusting declared requirements.
  2. Implement `dep.read` and `[dependencies.pinned]` pre-execution digest verification.

### Packet P1-I: Native tier vs Wasm accepted-platforms variant ADR

- **Proposed title**: `docs(adr): decide native tier vs Wasm accepted-platforms variant trade-off`
- **Covers**: `IDEA-0311`
- **Problem statement**: Whether to ship an "accepted platforms" native-tier variant (trading Wasm determinism and distribution safety for native speed) remains an unresolved architectural decision.
- **Acceptance criteria**:
  1. Publish an ADR specifying whether an accepted-platforms native tier is supported, its trust boundary, and conformance criteria.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Reason |
     | --- | --- | --- | --- |
     | `IDEA-0297` | 3 | **Clustered -> Packet P1-H** | Fetch and verify URL-import library bytes against pinned hash before elevating beyond declared-not-checked. |
     | `IDEA-0298` | 3 | **Clustered -> Packet P1-E** | Floating-point determinism policy (NaN canonicalization, signed-zero, SIMD inventory, or canonical integer/fixed-point payloads). |
     | `IDEA-0311` | 3 | **Clustered -> Packet P1-I** | Native tier vs Wasm accepted-platforms variant trade-off ADR. |
     | `IDEA-0342` | 3 | **Clustered -> Packet P1-F** | Use `plaza_abi_version()` return value to negotiate ABI versions rather than only allowlisting it. |
     | `IDEA-0580` | 3 | **Deduped -> open `#21539`** | Graceful-degradation `cap_state` bootstrap event and `RocCap` runtime grant probes are covered by `#21539`. |
     | `IDEA-0581` | 3 | **Clustered -> Packet P1-A** | Terminal + Scoped HTTP (`curl`) custom composed Roc platform profile (`id-term-http-scoped@1`). |
     | `IDEA-0593` | 3 | **Deduped -> open `#21451`** | Pure-Roc `id-graphql-client` layered over `http.request` and `ws.connect` is covered by `#21451`. |
     | `IDEA-0606` | 3 | **Clustered -> Packet P1-D** | Platform-enforced Asset Slot Contract over graph-referenced blobs (`app.toml` + pure Roc `SlotRef` + default packs). |
     | `IDEA-0608` | 3 | **Clustered -> Packet P1-A** | Roc Proposal R1: composer-generated typed `CapReq`/`CapResult` capability & purity profiles replacing stringly-typed `RocCap` JSON (`#14056`). |
     | `IDEA-0609` | 3 | **Clustered -> Packet P1-B** | Roc Proposal R2: Plaza ABI v2 per-viewer projections (`view_for`, `layout_for`, `records_for`) and opaque `Secret(a)`. |
     | `IDEA-0610` | 3 | **Clustered -> Packet P1-C** | Roc Proposal R3: typed `id-graph` / `id-journal` Roc packages plus `id schema gen-roc` codegen. |
     | `IDEA-0611` | 3 | **Clustered -> Packet P1-D** | Roc Proposal R4: typed declarative component, layout, and asset-slot DSL (`id-ui` v2 replacing string-keyed `Ui.roc`). |
     | `IDEA-0612` | 3 | **Clustered -> Packet P1-E** | Roc Proposal R5: deterministic simulation SDK (`id-sim-sdk`: `BitBoard`, `DenseGrid`, `SparseSet` ECS, fixed-point) + fixed-array RFC. |
     | `IDEA-0613` | 3 | **Clustered -> Packet P1-F** | Roc Proposal R6: upgrade toolchain pin to Roc 0.1.0 + Plaza ABI v2 binary Postcard/CBOR host codec. |
     | `IDEA-0614` | 3 | **Clustered -> Packet P1-G** | Roc Proposal R7 (upstream RFC): stable `roc inspect --json` CLI and exploratory effect-row granularity. |
     | `IDEA-0620` | 3 | **Clustered -> Packet P1-H** | Level 2 (`ReproducibleWithDeps`) pinned content-addressed dependency closure and `dep.read` provider. |
- **Problem statement**: Hidden-information worlds cannot enforce viewer-scoped projection or secret redaction in the type system without Plaza ABI v2 entrypoints (`Viewer = Seat | Role | Spectator | PublicArchive`) and an opaque `Secret(a)` wrapper.
- **Problem statement**: The pinned nightly compiler exhibits wasm32 `Str.to_utf8`/`Str.split_on` memory bugs, `plaza_abi_version()` is allowlisted without version negotiation, and JSON host serialization adds avoidable overhead.

# Cambria Bidirectional Schema Lenses for Local-First CRDT Evolution

- **Status:** `r2` (promoted primary-source research article)
- **Category:** `topic-concept`
- **Lane:** `lane-2 (decentralization-and-protocols)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`local-first-crdt-tombstone-compaction-schema-evolution.md`](./local-first-crdt-tombstone-compaction-schema-evolution.md), [`crdts-vs-operational-transform.md`](./crdts-vs-operational-transform.md)
- **Last Updated:** `2026-12-27`
- **Next Refresh:** `2027-06-27`

## 1. Executive Summary

In centralized web applications, schema migrations run once in lockstep against a single database. In local-first CRDT applications—where offline devices, pinned mobile builds, and peer-to-peer replicas concurrently edit the same document across months—lockstep migrations are impossible. **Project Cambria** (Ink & Switch, October 2020) addresses this by modeling schema evolution as a **graph of schema versions connected by bidirectional lenses** declared in YAML/JSON ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/), [`inkandswitch/cambria-project`](https://github.com/inkandswitch/cambria-project)). Rather than rewriting stored CRDT history in place, Cambria translates incremental **JSON Patches** lazily at read/write boundaries so an older client and a newer client can collaborate on the same live document simultaneously.

While Cambria's TypeScript prototype proved the ergonomics of bidirectional lens graphs—and inspired Wasm-portable successors like **LensVM** (`lens-vm/spec`)—its patch-atomization architecture carries measurable runtime overhead and fundamental mathematical limits on non-bijective (lossy) transformations. For `id` and `Super`, the practical takeaway is to adopt Cambria's **declarative lens graph + lazy translation boundary**, compiled to direct Rust/Wasm structural adapters rather than JSON-Patch round-tripping.

## 2. Architecture, History & Evolution

### 2.1 Core Cambria Model (Ink & Switch, 2020)

Published by Geoffrey Litt, Peter van Hardenberg, and Orion Henry at Ink & Switch, Project Cambria treats schema migration as a **translation problem** rather than a destructive upgrade ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/)):

- **Single source of truth per version edge**: Developers write a declarative YAML/JSON lens describing how schema $V_n$ relates to $V_{n+1}$ (e.g., `rename` `assignee` → `assignees`, `wrap` scalar into array, `add`/`remove` defaulted fields, `hoist`/`plunge` nested properties, `convertValue` enum mappings).
- **Three compiled outputs**: From a single lens definition, Cambria compiles: (1) a runtime lens graph for bidirectional translation, (2) TypeScript interfaces for compile-time app safety, and (3) JSON Schema validators for runtime integrity checks ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/)).
- **Graph routing**: Lenses compose along the shortest path between any two schema nodes in the graph—supporting both linear version upgrades ($V_1 \leftrightarrow V_2 \leftrightarrow V_3$) and parallel app-specific forks (two different apps sharing one underlying CRDT document with different views).

### 2.2 Patch Evolution vs. Document Evolution

A defining architectural insight of Cambria is implementing **document evolution as a special case of patch evolution**:

1. Every incoming document or CRDT change is atomized into a sequence of **RFC 6902 JSON Patches**.
2. Each lens operation transforms the patch stream forward or backward along the graph path.
3. The target client applies the translated patches to its local materialized view (e.g., integrated with **Automerge**).

Because patches operate incrementally, an older client editing a field it understands (`title`) produces a patch that leaves new-schema fields (`assignees[1..]`, `priority`) untouched in the underlying CRDT—preventing the classic "old client overwrites and destroys unknown fields" failure mode.

### 2.3 Post-Cambria Evolution (`LensVM` and Wasm Adapters)

Cambria's reference TypeScript implementation (`inkandswitch/cambria-project`) is a research prototype. Subsequent ecosystem work such as [`lens-vm/spec`](https://github.com/lens-vm/spec) generalizes the Cambria lens concept into a language-agnostic **WebAssembly ABI** where individual lens transformations execute as sandboxed Wasm modules across Rust, Go, TypeScript, and mobile runtimes—solving Cambria's JavaScript-only lock-in while preserving composable lens pipelines.

## 3. Mechanics, Lens Laws & Failure Modes

### 3.1 Bidirectional Lens Combinators & Lossy Boundaries

| Lens Operation     | Forward ($V_1 \to V_2$)            | Reverse ($V_2 \to V_1$)       | Bijective?     | Failure Mode / Data Loss Risk                                                      |
| ------------------ | ---------------------------------- | ----------------------------- | -------------- | ---------------------------------------------------------------------------------- |
| `rename`           | Moves field `a` to `b`             | Moves field `b` to `a`        | Yes            | Key collision if `b` already exists in concurrent CRDT edit                        |
| `add` / `remove`   | Inserts default value              | Drops field on old view       | Partial        | Old client cannot see/edit field; underlying CRDT must preserve it                 |
| `wrap` / `head`    | Scalar `x` → `[x]`                 | `[x, y, ...]` → `x`           | No (Lossy)     | Reverse view hides elements `1..n`; overwriting scalar must not silently wipe tail |
| `hoist` / `plunge` | Moves nested key up/down           | Moves key back down/up        | Conditional    | Fails if intermediate container is null/missing in partial CRDT state              |
| `convertValue`     | Maps enum/type (`"done"` → `true`) | Maps back (`true` → `"done"`) | Only if 1-to-1 | Many-to-one mappings (e.g., 3 states → boolean) lose state on round-trip           |

### 3.2 Documented Hard Limits in Cambria

Ink & Switch explicitly documents several hard limits of bidirectional schema lenses ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/)):

1. **Non-bijective / lossy transformations**: When a new schema adds richer semantics (e.g., turning a single `assignee` into a multi-user `assignees` list, or adding a new rich-text block type), no bidirectional lens can make an old client fully understand the new data. The best a lens can guarantee is **graceful degradation without corrupting unseen fields**.
2. **Recursive schemas**: Lenses over arbitrarily nested recursive structures (trees, nested folders, block editors) complicate path matching and cycle termination.
3. **Patch-atomization performance overhead**: Atomizing entire documents into JSON Patches, running interpreter passes per graph hop, and reassembling documents is substantially slower than direct structural transformation; Ink & Switch explicitly notes that a direct structural implementation would be more efficient ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/)).
4. **Lens distribution & discovery**: Embedding every historical lens inside every CRDT document bloats storage; lenses are better distributed via content-addressed lens registries or bundled with client binaries while documents carry only compact schema version identifiers.

## 4. Trade-Offs, Benchmarks & Cross-Platform Implications

- **Lazy read/write lenses vs. eager CRDT compaction**: Lenses allow indefinite backwards compatibility without breaking peer sync, whereas eager compaction/re-encoding (covered in [`local-first-crdt-tombstone-compaction-schema-evolution.md`](./local-first-crdt-tombstone-compaction-schema-evolution.md)) reclaims tombstone and historical-field storage once all active peers pass a minimum epoch. Production local-first systems need **both**: lazy lenses for rolling compatibility and epoch-gated compaction for long-term storage hygiene.
- **Rust / Wasm / Android implications**:
  - **Direct Rust structural lenses**: In Rust (and compiled to Wasm for browsers or UniFFI/JNI for Android), compiling declarative lens graphs into typed `enum` / `struct` adapters avoids JSON-Patch allocation churn and delivers zero-copy or single-pass translation suitable for 60 FPS UI state and large documents.
  - **Wasm sandboxing (`LensVM` pattern)**: For user-extensible plugins or third-party schema dialects, executing untrusted lenses inside a deterministic Wasm sandbox ensures a buggy lens cannot crash the host or exfiltrate document state.

## 5. Evidence Classification

- **Verified Facts**:
  - Project Cambria (Ink & Switch, Oct 6, 2020) uses YAML/JSON bidirectional lenses in a schema graph, compiles each lens into a runtime graph, TypeScript types, and JSON Schema validators, and integrates with Automerge via lazy translation on read ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/), [`inkandswitch/cambria-project`](https://github.com/inkandswitch/cambria-project)).
  - Cambria implements document evolution by atomizing documents into JSON Patches, running lenses over the patches, and reassembling them, and explicitly notes that a direct structural implementation would be more efficient ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/)).
  - `lens-vm/spec` defines a WebAssembly ABI for composable single-transformation lenses inspired by Cambria ([`lens-vm/spec` — GitHub](https://github.com/lens-vm/spec)).
- **Vendor / Upstream Claims**:
  - Ink & Switch argues that bidirectional lens graphs enable multi-version collaboration and multi-app interoperability over shared local-first CRDT documents without centralized migration downtime ([Project Cambria — Ink & Switch](https://www.inkandswitch.com/cambria/)).
- **Speculation / Open Engineering Questions**:
  - Exact memory and latency savings of code-generated Rust/Wasm structural lenses vs. JSON-Patch Cambria lenses on `id`/`Super` document workloads have not yet been benchmarked.
  - Optimal UX for surfacing "read-only / partially degraded field" indicators when an older `Super` client encounters a lossy `wrap`/`convertValue` lens remains to be designed.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id` & `Super`**: Local-first documents and collaborative workspaces evolve continuously across desktop, web/Wasm, and Android clients. Pairing a compact schema-version tag per document with compiled Rust/Wasm bidirectional lenses prevents older mobile/desktop clients from corrupting newly added fields while avoiding forced lockstep upgrades.
- **`Roc`**: Pure functional Roc record transformations map naturally onto total bidirectional lens functions (`V1 -> V2`, `V2 -> V1`) with exhaustive tag-union checking, making Roc a strong candidate for expressing and fuzz-testing lens round-trip invariants (`get-put` / `put-get` laws).
- **`Launchpad`**: Content-addressed lens bundles can be published alongside static app builds so web clients dynamically fetch only the migration edges needed to read older shared documents.
- **`Fleet`**: Server-side sync relays and indexers in `Fleet` can remain schema-agnostic (storing opaque CRDT ops) or run Wasm lenses in background workers to project multi-version documents into a uniform search/index schema.

## 7. Primary Citations & Cross-Links

- [Project Cambria: Translate Your Data with Lenses — Ink & Switch](https://www.inkandswitch.com/cambria/)
- [`inkandswitch/cambria-project` — GitHub](https://github.com/inkandswitch/cambria-project)
- [`lens-vm/spec`: LensVM Specifications and ABI Definition — GitHub](https://github.com/lens-vm/spec)
- Related catalog entries:
  - [Local-First CRDT Tombstone Compaction & Schema Evolution](./local-first-crdt-tombstone-compaction-schema-evolution.md)
  - [CRDTs vs. Operational Transform](./crdts-vs-operational-transform.md)

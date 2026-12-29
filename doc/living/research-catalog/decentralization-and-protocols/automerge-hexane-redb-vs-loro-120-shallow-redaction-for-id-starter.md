# Automerge Hexane/redb vs. Loro `1.20` Shallow Redaction for `id`

- **Slug**: `automerge-hexane-redb-vs-loro-120-shallow-redaction-for-id-starter`
- **Category**: Local-First CRDT Selection & Privacy Hygiene
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (Deep Research Promotion from `r1`, `2026-12-27`)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-03-27`
- **Related Items**:
  - [Automerge Mid-2026 (Hexane v1, redb, Iroh v1.0 Subduction & BeeKEM) vs. Loro 1.20 (Shallow Redaction & Wasm Hygiene)](./automerge-hexane-v1-redb-subduction-vs-loro-120-shallow-snapshots-and-wasm-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary & Selection Thesis

By December 2026, **Automerge** (`Hexane v1`, `automerge 0.11+` / JS `3.6`, `automerge-repo 3.0-alpha` on `Subduction`/`Sedimentree`, `redb` sync server, `Keyhive` + `BeeKEM`) and **Loro `1.20.0`** (MIT, `Fugue` text, cycle-free `Movable Tree`, `ensureMergeable*` containers, `shallow-snapshot` history trimming) have diverged into distinct architectural sweet spots for **`id`**:

- **Choose Automerge + Subduction/Keyhive** when turnkey **cryptographic access control, author provenance, and E2EE group sync** (`KeyhiveBackend` + `BeeKEM` + Automerge `3.6` signed history) over `redb` sync servers or `iroh v1.0` desktop/mobile peers are the primary requirement—accepting that `Keyhive` remains **alpha** pending a 2027 red-team audit ([Automerge Dec 2026](https://automerge.org/blog/2026-december/), [Automerge July 2026](https://automerge.org/blog/2026-july/)).
- **Choose Loro `1.20.0`** when **rich data structures (`Movable Tree`, `Movable List`, `ensureMergeable*`), compact `shallow-snapshot` PII redaction (`70–90%` smaller), hardened untrusted-update parsing, and first-class Cloudflare Workers (`workerd`) Wasm hygiene** matter most—wiring access control and sync externally (e.g., over `id`'s own `iroh` + capability layer) ([Loro Releases `1.20.0`](https://github.com/loro-dev/loro/releases), [Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).

## 2. History & Evolution (July–December 2026)

### 2.1 Automerge Stack (July–December 2026)

- **Hexane v1 & Sealed API (`July–Aug 2026`)**: Automerge replaced its columnar storage internals with **Hexane v1** (`~2–9x` faster across benchmarks, e.g., `7.4x` on text/mark operations) and sealed Hexane types out of `automerge 0.11.0`'s public Rust API so future storage changes no longer break downstream crates ([Automerge July 2026](https://automerge.org/blog/2026-july/), [Automerge Aug 2026](https://automerge.org/blog/2026-august/)).
- **`redb` Sync Server & `iroh v1.0` Subduction (`July–Nov 2026`)**: To eliminate inode exhaustion and `ext4` block-padding waste on sync servers, Automerge added a write-batched **`redb`** storage backend and upgraded the Subduction P2P transport to **`iroh v1.0`** (promising on desktop/mobile, though browser Iroh support remained limited). In November 2026, **`automerge-repo 3.0` (alpha)** rebuilt `Repo` atop a `Sedimentree`/`Subduction` backend with single-read document loading, 32-byte doc IDs, loose-commit compaction, and fail-loud write errors ([Automerge July 2026](https://automerge.org/blog/2026-july/), [Automerge Nov 2026](https://automerge.org/blog/2026-november/)).
- **Keyhive, BeeKEM & Signed History (`Nov–Dec 2026`)**: **BeeKEM** (concurrent TreeKEM for decentralized continuous group key agreement without a central server) underpins **Keyhive** (`@keyhive/keyhive v0.11.0`, `keyhive_core v0.15.0`). Keyhive landed the `Keyline` authority graph, causal encryption, scoped published keys (removing the DoS-prone global "World Public" user), and `KeyhiveBackend` wrapping `SubductionBackend`, while **Automerge `3.6`** added rolling signed document history (`Automerge.init({ attested: true, author })`, `signingRequests`, `insertSignatures`) and masked view points ([Automerge Nov 2026](https://automerge.org/blog/2026-november/), [Automerge Dec 2026](https://automerge.org/blog/2026-december/)).

### 2.2 Loro `1.20.0` (June–December 2026)

- **Mergeable Containers (`ensureMergeable*`, June 2026)**: Solved concurrent offline child-container creation in maps using a deterministic flattened Container ID (`parent + key + type`, linear in path depth after PR `#1002`) paired with a bound binary activation marker in the parent map slot ([Loro Blog — Mergeable Containers](https://loro.dev/blog/mergeable-containers)).
- **Hardening, Memory & `workerd` Fixes (`v1.20.0`, Dec 4, 2026)**: Refused crafted run-length-inflated updates without allocating (`#1349` — previously a 195-byte update allocated `~1 GiB` and a 207-byte update requested `16 GiB`), copied small (`<= 3 KiB`) lazily loaded containers out of `4 KiB` KV blocks (`394 KB` → `103 KB` across 75 containers), fixed `UndoManager` `Cycle move` loops on concurrent tree moves (`737772f`), and routed `workerd`/`worker` package export conditions to `./bundler/index.js` before `browser` to stop Cloudflare Workers crashes from synchronous `XMLHttpRequest` WASM loading (`df95d82`) ([Loro Releases `1.20.0`](https://github.com/loro-dev/loro/releases)).

## 3. Mechanics, Protocols & State Models

| Dimension                          | Automerge (`Hexane v1` + `Subduction` + `Keyhive`)                                                                           | Loro `1.20.0`                                                                                            |
| :--------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------- |
| **Storage Engine**                 | Hexane v1 columnar engine; `redb` write-batched server store; `Sedimentree` fragment sync                                    | OpLog + DocState SSTable blocks (`4 KiB` KV blocks with `<= 3 KiB` copy-out)                             |
| **Access Control & E2EE**          | Native **Keyhive** (`BeeKEM` CGKA + `Keyline` authority + scoped published keys, alpha) + Automerge `3.6` rolling signatures | External (bring-your-own transport/capability envelope, e.g., `id` capabilities + Iroh QUIC)             |
| **History Redaction / GC**         | Document Anonymizer (for bug-report structure stripping); no peer-trimmed shallow-snapshot primitive                         | `export({ mode: "shallow-snapshot", frontiers })` (`70–90%` smaller; permanently drops pre-frontier PII) |
| **Concurrent Map Children & Undo** | Standard map/list/text CRDTs; concurrent map-key sub-object creation requires app conventions                                | `ensureMergeable*` keeps deterministic CID across concurrent creation and undo of key deletion           |
| **Tree / Move Semantics**          | App-level encoding over maps/lists                                                                                           | Native cycle-free `Movable Tree` + `Movable List` (with `1.20.0` `UndoManager` cycle-skip fix)           |

### 3.1 Loro `1.20` `ensureMergeable*` Undo Rules & Shallow-Snapshot Redaction

1. **`ensureMergeable*` vs. `setContainer` on Undo**: When undoing the deletion of a map key that held a child container, a regular child (`map.setContainer(key, new LoroMap())`) is reconstructed with a **brand-new container ID**, so concurrent remote edits sent to the original ID stay orphaned. A mergeable child (`map.ensureMergeableMap(key)` / `ensureMergeableText(key)`) retains the same deterministic `(parent, key, type)` identity on undo, resurfacing concurrent edits—provided the parent itself was not a reconstructed regular container ([jsDelivr — `loro-crdt` `1.20.0`](https://www.jsdelivr.com/package/npm/loro-crdt), [Loro Blog — Mergeable Containers](https://loro.dev/blog/mergeable-containers)).
2. **Peer-Coordinated `shallow-snapshot` Redaction**: Deleting sensitive text and exporting `doc.export({ mode: "shallow-snapshot", frontiers: doc.frontiers() })` permanently removes pre-frontier history. **Critical sync constraint**: peers can only sync with the redacted document if they hold versions _after_ the shallow snapshot frontier; any lagging offline peer must discard/re-clone or reconcile against a cold-archived full snapshot first ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).

### 3.2 Loro `1.20` Production Web / Wasm Hygiene (`sourceMappingURL`)

`loro-crdt` publishes DWARF-derived v3 source maps separately in `loro-crdt-map`, and every shipped `loro_wasm_bg.wasm` (including `loro-crdt/base64`, which inlines the Wasm binary into JS) embeds a `sourceMappingURL` custom section pointing to `https://unpkg.com/loro-crdt-map@<version>/<target>/loro_wasm_bg.wasm.map` ([jsDelivr — `loro-crdt` `1.20.0`](https://www.jsdelivr.com/package/npm/loro-crdt)). For strict-CSP or privacy-sensitive `id` / `Launchpad` web builds, production pipelines must strip the `sourceMappingURL` custom section from `loro_wasm_bg.wasm` (and avoid `loro-crdt/base64` unless stripping pre-inline).

## 4. Trade-Offs, Failure Modes & Benchmarks

- **Security & DoS Surface**: Loro `1.20.0` closed a severe OOM DoS (`#1349`: `195 B` → `1 GiB`, `207 B` → `16 GiB`) by validating run-length columns lazily before allocating. Automerge's `Keyhive` removed its "World Public" DoS vector (`#284`) and added wire-metadata bounds (`#348`), but its authors explicitly warn that Keyhive is **alpha** with a red-team audit still pending and long-lived secrets requiring future post-quantum migration ("harvest now, decrypt later") ([Automerge Dec 2026](https://automerge.org/blog/2026-december/)).
- **Split-Brain After Shallow Redaction**: Triggering Loro `shallow-snapshot` without confirming all active peers have crossed the frontier breaks incremental delta sync for stragglers, forcing a full snapshot replacement.
- **Sync-Server Storage Footprint**: Automerge's move from per-file ext4 storage to write-batched `redb` eliminates inode exhaustion on high-document-count relays, whereas Loro leaves server persistence strategy to the host application.

## 5. Cross-Platform, Wasm & Android Implications

- **Cloudflare Workers (`workerd`)**: Loro `1.20.0` explicitly fixed `workerd`/`worker` package exports (`df95d82`), making it immediately safe in `Launchpad` Workers once `sourceMappingURL` is stripped. Automerge `automerge-repo 3.0` + `KeyhiveBackend` (`initKeyhiveWasm`) also targets Wasm (`get_head(id)` added to Wasm storage API), while `iroh v1.0` Subduction targets native desktop/mobile first ([Automerge July 2026](https://automerge.org/blog/2026-july/), [Automerge Nov 2026](https://automerge.org/blog/2026-november/)).
- **Android & Native Rust**: Both crates compile natively to Rust (`aarch64-linux-android`, `x86_64-unknown-linux-gnu`); Automerge's `iroh v1.0` Subduction transport aligns directly with native mobile P2P, while Loro's copy-out KV block fix (`394 KB` → `103 KB` for 75 small containers) directly curbs mobile RAM pressure.

## 6. Epistemic Hygiene: Verified Facts vs. Claims vs. Speculation

- **Verified Facts**:
  - Automerge shipped Hexane v1, `redb` sync-server storage, `iroh v1.0` Subduction transport, `automerge-repo 3.0-alpha`, Automerge `3.6` signed history, and `@keyhive/keyhive v0.11.0` / `keyhive_core v0.15.0` (alpha, red-team audit pending) ([Automerge July 2026](https://automerge.org/blog/2026-july/), [Automerge Nov 2026](https://automerge.org/blog/2026-november/), [Automerge Dec 2026](https://automerge.org/blog/2026-december/)).
  - Loro `1.20.0` (Dec 4, 2026) shipped `#1349` OOM-DoS rejection, `<= 3 KiB` block copy-out, `UndoManager` cycle-skip fix, `workerd` export routing, `ensureMergeable*` deterministic CIDs, and `shallow-snapshot` trimming with embedded `unpkg.com` `sourceMappingURL` ([Loro Releases `1.20.0`](https://github.com/loro-dev/loro/releases), [jsDelivr — `loro-crdt` `1.20.0`](https://www.jsdelivr.com/package/npm/loro-crdt)).
- **Vendor / Author Claims**:
  - Automerge reports `2–9x` speedups from Hexane v1 (`7.4x` on highlighted benchmark) ([Automerge July 2026](https://automerge.org/blog/2026-july/)).
  - Loro docs state `shallow-snapshot` typically yields `70–90%` size reduction ([Loro Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)).
- **Speculation & Unverified Hypotheses**:
  - Whether `id` should standardize on Loro `1.20.0` wrapped in `id`'s own capability/Iroh layer vs. adopting `automerge-repo 3.0` + `Keyhive` once Keyhive completes its 2027 red-team audit depends on whether `id` needs native `Movable Tree` outlines and immediate `shallow-snapshot` PII compliance before Keyhive stabilizes.

## 7. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id`**: Near-term, Loro `1.20.0` is the safer production CRDT engine for `id`'s collaborative trees/docs (thanks to `Movable Tree`, `ensureMergeable*` undo safety, `#1349` DoS hardening, and `shallow-snapshot` PII redaction), while `id` should track `Keyhive` + `BeeKEM` + `Subduction` (`iroh v1.0`) as a post-audit reference design for decentralized E2EE group key agreement.
- **`Launchpad`**: Benefits immediately from Loro `1.20.0`'s `workerd` export fix (`df95d82`) in Cloudflare Workers; add a CI build gate verifying `sourceMappingURL` is stripped from `loro_wasm_bg.wasm`.
- **`Fleet` & `Super`**: `Fleet` can use `redb`-backed sync storage patterns for lightweight coordinator relays and adopt Loro's peer-coordinated frontier check before any automated PII-redaction compaction job; `Super` desktop/Android clients benefit from Loro's `4 KiB` block copy-out RAM reduction.
- **`Roc`**: Indirect relevance—any Roc-backed collaborative editor or live-patchable game-state inspector in `Super` should enforce `ensureMergeable*` for lazily created map children so undo never orphans concurrent edits.

## 8. Primary Citations

- [Automerge Blog — This Month in Automerge: July '26](https://automerge.org/blog/2026-july/)
- [Automerge Blog — This Month in Automerge: August '26](https://automerge.org/blog/2026-august/)
- [Automerge Blog — This Month in Automerge: November '26](https://automerge.org/blog/2026-november/)
- [Automerge Blog — This Month in Automerge: December '26](https://automerge.org/blog/2026-december/)
- [Loro Releases (`loro-crdt@1.20.0`, Dec 4, 2026) — GitHub](https://github.com/loro-dev/loro/releases)
- [Loro Blog — Mergeable Containers: Fixing Concurrent Child Creation (June 9, 2026)](https://loro.dev/blog/mergeable-containers)
- [Loro Docs — Shallow Snapshots](https://loro.dev/docs/concepts/shallow_snapshots)
- [`loro-crdt` `1.20.0` Package Docs (`ensureMergeable*` Undo & `sourceMappingURL`) — jsDelivr](https://www.jsdelivr.com/package/npm/loro-crdt)

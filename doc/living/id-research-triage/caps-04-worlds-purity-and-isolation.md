# Research-Inventory Triage — Capabilities Part 4: Worlds, Purity, & Isolation

- **Snapshot commit**: `fda11789d8be868630ee3c46b8b3ef4e1776a406`
- **Generated (UTC)**: `2026-12-09T19:05:29Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 14 un-issued `capabilities` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0070`, `IDEA-0071`, `IDEA-0078`, `IDEA-0084`, `IDEA-0085`, `IDEA-0086`, `IDEA-0556`, `IDEA-0582`, `IDEA-0607`, `IDEA-0615`, `IDEA-0619`, `IDEA-0621`, `IDEA-0622`, `IDEA-0653`).
- **Dedupe evidence**: Checked GitHub issues (`PurityLevel OR composition_purity OR FetchImpure`, `id-caps OR certification OR attenuation`, `capability id`), closed `#18744`, open `#21498`, and `pkgs/id/crates/id-caps/src/composition_purity.rs` (1,795 lines).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (14 Entries)

| Entry ID    | Tier | Disposition                  | Target Packet / Existing Issue / Landed Code                                                                                                                           |
| ----------- | ---- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0070` | 3    | **Clustered -> Packet C4-D** | Group-commit batching for world journal durable-append ceiling (~193 appends/s unbatched vs 2,000 appends/s target).                                                   |
| `IDEA-0071` | 3    | **Clustered -> Packet C4-E** | Hostable-by-anyone portable import (independent host verifies chain, negotiates capabilities, serves peer without central backstop).                                   |
| `IDEA-0078` | 3    | **Clustered -> Packet C4-C** | Program update apply act, migration probe, apply-time quota re-check, install event, and signed bundle changelog metadata (`#8546` remainder).                         |
| `IDEA-0084` | 3    | **Clustered -> Packet C4-B** | World capability ceilings with operator CLI controls (not config-only).                                                                                                |
| `IDEA-0085` | 3    | **Clustered -> Packet C4-C** | World function host crash recovery, in-flight draining on swap, per-function budgets, and persistence.                                                                 |
| `IDEA-0086` | 3    | **Clustered -> Packet C4-B** | World isolation modes and named file-scoped cross-world writes.                                                                                                        |
| `IDEA-0556` | 2    | **Deduped -> open `#21498`** | Isolated `fs.scoped` (`cap-std`/`openat2`) and `fs.host.explicit` escape hatch is already filed as `#21498`.                                                           |
| `IDEA-0582` | 2    | **Deduped -> open `#21498`** | Compound-risk `fs.scoped` + `http.fetch` exfiltration disclosure is already filed as part of `#21498`.                                                                 |
| `IDEA-0607` | 3    | **Clustered -> Packet C4-F** | Three-scope asset substitution visibility rules (`local-only`, `opt-in-peers`, `world-broadcast`) and viewer overrides.                                                |
| `IDEA-0615` | 2    | **Clustered -> Packet C4-A** | Partially landed in `id-caps/src/composition_purity.rs` (1,795 lines) & closed `#18744`; finish 6-level `PurityLevel` lattice mapping across all production providers. |
| `IDEA-0619` | 3    | **Clustered -> Packet C4-A** | Level 5 (`FetchImpure`) declarative `[[purity.fetch_allow]]` manifest policy & optional fetch-response recording (`id-caps/src/http_fetch_url.rs`).                    |
| `IDEA-0621` | 3    | **Clustered -> Packet C4-A** | `app.toml` / `world.toml` `purity_level` schema, `used_caps` admission gate, and transposition invariance.                                                             |
| `IDEA-0622` | 3    | **Clustered -> Packet C4-A** | Static & runtime `Embed` non-interference and shared-channel breach detector (Breach Conditions B1–B3).                                                                |
| `IDEA-0653` | 3    | **Clustered -> Packet C4-A** | Purity-envelope regression gate and per-slot diff badges for embedded worlds (`WorldPurityVector`).                                                                    |

## 2. Issue-Ready Packets

### Packet C4-A: Complete 6-level PurityLevel lattice, FetchImpure policy, manifest schema, and Embed breach/regression gates

- **Proposed title**: `feat(id-caps): complete 6-level PurityLevel lattice, [[purity.fetch_allow]], Embed breach detector, and purity-envelope regression gate`
- **Covers**: `IDEA-0615`, `IDEA-0619`, `IDEA-0621`, `IDEA-0622`, `IDEA-0653`
- **Problem statement**: `#18744` landed initial app purity declarations and `id-caps/src/composition_purity.rs` (1,795 lines) implements structural purity algebra, but five tightly coupled pieces remain un-issued: full 6-level lattice mapping across all production providers, Level 5 `[[purity.fetch_allow]]` rules + response recording, `app.toml`/`world.toml` `purity_level` + transposition invariance, `Embed` Breach Conditions B1–B3 detection, and per-slot `WorldPurityVector` regression gating.
- **Dedupe evidence**: Searched `PurityLevel OR composition_purity OR FetchImpure`; only closed `#18744` and umbrella `#18437` matched.
- **Acceptance sketch**:
  1. Map all production capability providers to `PurityLevel` L1–L6 (fail-closed `unscoped_impure` top).
  2. Add `[[purity.fetch_allow]]` validation in `http_fetch_url.rs` and `purity_level` parsing in `app_manifest.rs` / `world_manifest.rs`.
  3. Add static/runtime tests for Embed Breach Conditions B1–B3 and `WorldPurityVector` slot-regression refusal.

### Packet C4-B: Operator CLI controls for world capability ceilings and named cross-world writes

- **Proposed title**: `feat(id-worlds,id-cli): expose operator CLI controls for world capability ceilings, isolation postures, and named cross-world writes`
- **Covers**: `IDEA-0084`, `IDEA-0086`
- **Problem statement**: Worlds and programs are bounded by authority-set capability ceilings and named isolation postures, and cross-world writes must be explicit file-scoped operations rather than ambient side effects — but operator CLI controls to inspect and adjust ceilings/postures are not yet wired end-to-end.
- **Dedupe evidence**: Checked open issues for `capability id` and `id-caps`; `#21488` covers PennMUSH `@lock`/`@power`, not host-operator CLI ceiling controls.
- **Acceptance sketch**:
  1. Add `id world ceiling` and isolation-posture CLI subcommands backed by `world_caps.rs` / `world_limits.rs`.
  2. Enforce explicit named cross-world write grants with file scope and refusal tests for ambient writes.

### Packet C4-C: World function host lifecycle hardening and program update apply act (`#8546` remainder)

- **Proposed title**: `impl(id-worlds): complete program update apply act (#8546) and world function host crash recovery, draining, and budgets`
- **Covers**: `IDEA-0078`, `IDEA-0085`
- **Problem statement**: Dynamic world programs and functions still lack the apply-time update lifecycle (migration probe, apply-time quota re-check, install event, signed bundle changelog) and function-host operational hardening (crash recovery from last good snapshot, in-flight call draining on swap, per-function budgets).
- **Dedupe evidence**: Checked open issues for `capability id` and `id-caps`; no open issue tracks the remaining `#8546` apply-act slices or function-host draining/recovery.
- **Acceptance sketch**:
  1. Implement apply-time migration probe, quota re-check, install event, and signed bundle metadata verification.
  2. Add crash-recovery, swap-draining, and per-function budget enforcement tests in `id-worlds`.

### Packet C4-D: Group-commit batching for world journal durable-append throughput

- **Proposed title**: `perf(id-worlds): implement group-commit batching for FileJournal to meet 2,000 appends/sec fleet target`
- **Covers**: `IDEA-0070`
- **Problem statement**: Unbatched journal append + `fsync` measures ~5,180 µs median (~193 appends/sec), an order of magnitude below the 2,000 appends/sec 1x fleet target.
- **Dedupe evidence**: Checked open issues; no open issue tracks `FileJournal` group-commit batching.
- **Acceptance sketch**:
  1. Implement bounded group-commit batching in `crates/id-worlds/src/world_store.rs` preserving crash-replay atomicity.
  2. Add durability/crash-recovery tests and a benchmark demonstrating >= 2,000 appends/sec under concurrent writers.

### Packet C4-E: Independent hostable-by-anyone portable world/state import

- **Proposed title**: `feat(id): enable independent hostable-by-anyone portable state import and capability negotiation without central backstop`
- **Covers**: `IDEA-0071`
- **Problem statement**: A fresh, independently operated ID host should be able to import portable state, verify the cryptographic chain, negotiate capabilities, and serve peers with zero dependency on a central backstop.
- **Dedupe evidence**: Checked open issues; `#20791` audited `hosted_export`/`world_export` admission wiring, while no open issue tracks end-to-end backstop-free independent host import.
- **Acceptance sketch**:
  1. Add an end-to-end integration test importing portable state into a fresh isolated host with network backstops disabled.
  2. Verify chain validation, capability negotiation, and peer serving succeed offline from any central service.

### Packet C4-F: Three-scope asset substitution visibility rules and viewer overrides

- **Proposed title**: `feat(id-worlds): enforce three-scope asset substitution visibility (local-only, opt-in-peers, world-broadcast) and viewer overrides`
- **Covers**: `IDEA-0607`
- **Problem statement**: User-supplied asset slot substitutions need explicit privacy and trust boundaries (`local-only` zero broadcast, `opt-in-peers` WriterSet-filtered P2P fetch, `world-broadcast` host-mediated) plus viewer-side override controls.
- **Dedupe evidence**: Checked open issues; no open issue covers three-scope asset substitution visibility.
- **Acceptance sketch**:
  1. Add visibility-scope declarations to asset slot bindings and enforce zero-broadcast for `local-only` bindings.
  2. Enforce `WriterSet` trust filtering on `opt-in-peers` fetches and expose viewer override toggles.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Landed Code |
     | --- | --- | --- | --- |
     | `IDEA-0070` | 3 | **Clustered -> Packet C4-D** | Group-commit batching for world journal durable-append ceiling (~193 appends/s unbatched vs 2,000 appends/s target). |
     | `IDEA-0071` | 3 | **Clustered -> Packet C4-E** | Hostable-by-anyone portable import (independent host verifies chain, negotiates capabilities, serves peer without central backstop). |
     | `IDEA-0078` | 3 | **Clustered -> Packet C4-C** | Program update apply act, migration probe, apply-time quota re-check, install event, and signed bundle changelog metadata (`#8546` remainder). |
     | `IDEA-0084` | 3 | **Clustered -> Packet C4-B** | World capability ceilings with operator CLI controls (not config-only). |
     | `IDEA-0085` | 3 | **Clustered -> Packet C4-C** | World function host crash recovery, in-flight draining on swap, per-function budgets, and persistence. |
     | `IDEA-0086` | 3 | **Clustered -> Packet C4-B** | World isolation modes and named file-scoped cross-world writes. |
     | `IDEA-0556` | 2 | **Deduped -> open `#21498`** | Isolated `fs.scoped` (`cap-std`/`openat2`) and `fs.host.explicit` escape hatch is already filed as `#21498`. |
     | `IDEA-0582` | 2 | **Deduped -> open `#21498`** | Compound-risk `fs.scoped` + `http.fetch` exfiltration disclosure is already filed as part of `#21498`. |
     | `IDEA-0607` | 3 | **Clustered -> Packet C4-F** | Three-scope asset substitution visibility rules (`local-only`, `opt-in-peers`, `world-broadcast`) and viewer overrides. |
     | `IDEA-0615` | 2 | **Clustered -> Packet C4-A** | Partially landed in `id-caps/src/composition_purity.rs` (1,795 lines) & closed `#18744`; finish 6-level `PurityLevel` lattice mapping across all production providers. |
     | `IDEA-0619` | 3 | **Clustered -> Packet C4-A** | Level 5 (`FetchImpure`) declarative `[[purity.fetch_allow]]` manifest policy & optional fetch-response recording (`id-caps/src/http_fetch_url.rs`). |
     | `IDEA-0621` | 3 | **Clustered -> Packet C4-A** | `app.toml` / `world.toml` `purity_level` schema, `used_caps` admission gate, and transposition invariance. |
     | `IDEA-0622` | 3 | **Clustered -> Packet C4-A** | Static & runtime `Embed` non-interference and shared-channel breach detector (Breach Conditions B1–B3). |
     | `IDEA-0653` | 3 | **Clustered -> Packet C4-A** | Purity-envelope regression gate and per-slot diff badges for embedded worlds (`WorldPurityVector`). |

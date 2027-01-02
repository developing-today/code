# Research-Inventory Triage — Capabilities Part 1: Core Model, Registry, & Providers

- **Snapshot commit**: `fda11789d8be868630ee3c46b8b3ef4e1776a406`
- **Generated (UTC)**: `2026-12-09T19:05:29Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 12 un-issued `capabilities` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0001`, `IDEA-0002`, `IDEA-0004`, `IDEA-0022`, `IDEA-0059`, `IDEA-0061`, `IDEA-0062`, `IDEA-0065`, `IDEA-0069`, `IDEA-0072`, `IDEA-0079`, `IDEA-0080`).
- **Dedupe evidence**: Checked GitHub issues (`capability id`, `id-caps OR certification OR attenuation`) and checked-in `pkgs/id/crates/id-caps/src/` (`used_caps.rs`, `declaration.rs`, `cap_class.rs`, `cap_diff.rs`, `app_level.rs`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`). Packets are proposals for fleet review; no GitHub issues were filed by the producer.

> **Status update (2026-12-30, verified at `b45fefb9a0`)**: Cited `id-caps` modules and `pkgs/id/book/research/idea-inventory.toml` have progressed since the `2026-12-09` snapshot (`fda11789d8`):
>
> - **Landed (`IDEA-0061`, `IDEA-0080`)**: `IDEA-0061` (`#22112` / PR `#21662`) landed with `http.request` and `ws.connect` mapped to `CLASS_NET_OUT` in `pkgs/id/crates/id-caps/src/cap_class.rs` (677 lines, `CAP_CLASS_TABLE_VERSION = 3`; unknown names still fail closed to `CLASS_UNKNOWN`). `IDEA-0080` (`#26112`, pure-package import policy across capability tiers) is now `status = "landed"` in `idea-inventory.toml`.
> - **Partially landed (`IDEA-0002`, `IDEA-0059`, `IDEA-0062`, `IDEA-0065`, `IDEA-0072`, `IDEA-0079`)**: `IDEA-0059` (`#22110` / PR `#22517`, certification exception policy), `IDEA-0062` (`#22114`, local-per-registry federation admission oracle in `pkgs/id/crates/id-caps/src/declaration.rs`, 2,174 lines; rotated keys remain new provider identities without key-lineage proofs), `IDEA-0065` (`#22117`, historical CSV validator landed; registry-driven regeneration and execution evidence remain open), and `IDEA-0079` (`#22132` / `#5899`, scoped discovery, pre-grant narrowing terms, and declaration-epoch staleness specified; live provider pools/failover remain open) are now `status = "partially-landed"` alongside `IDEA-0002` (`#22046`) and `IDEA-0072`.
> - **Verified `id-caps` modules & line counts**: `pkgs/id/crates/id-caps/src/used_caps.rs` (`IDEA-0001` / `#10923`, 2,548 lines), `pkgs/id/crates/id-caps/src/declaration.rs` (`IDEA-0004` / `#5898` / `#8362`, 2,174 lines), `pkgs/id/crates/id-caps/src/world_caps/catalog.rs` (1,503 lines: `CATALOG_ENTRIES`, `TEST_PROVIDER_NAME`), `pkgs/id/crates/id-caps/src/world_caps/client.rs` (117 lines, `#13057`: `CLIENT_CATALOG_ENTRIES`, `CLIENT_FILE_READ_NAME`, `CLIENT_NOTIFY_NAME`), `pkgs/id/crates/id-caps/src/conformance_kit.rs` (1,252 lines: `ConformanceSuite`, `ConformanceReport`, `run_core_conformance_kit`), `pkgs/id/crates/id-caps/src/cap_baseline.rs` (772 lines), `pkgs/id/crates/id-caps/src/cap_diff.rs` (743 lines), and `pkgs/id/crates/id-caps/src/app_level.rs` (687 lines).
> - **Still open**: Automated provider-registry crosswalk generation (`IDEA-0069`), plus the unlanded runtime/policy slices of `IDEA-0059` (runtime `CertificationException` enforcement), `IDEA-0062` (key-lineage proofs), `IDEA-0065` (registry-driven catalogue regeneration and execution evidence), `IDEA-0079` (live provider-pool failover), and `IDEA-0002` / `IDEA-0022`.

## 1. Entry Accounting Table (12 Entries)

| Entry ID    | Tier | Disposition                                    | Target Packet / Landed Code / Reason                                                                                                                                                                                       |
| ----------- | ---- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0001` | 1    | **Superseded (partially landed)**              | Static used-capability derivation landed in `pkgs/id/crates/id-caps/src/used_caps.rs` (`#10923`, 2,419 lines) and diffing in `cap_diff.rs` (`#5999`). Remaining certification-exception policy is folded into Packet C1-B. |
| `IDEA-0002` | 1    | **Clustered -> Packet C1-A**                   | Core v1 app model & minimum capability baseline (`id-caps/src/cap_baseline.rs`, `app_level.rs`).                                                                                                                           |
| `IDEA-0004` | 1    | **Superseded (largely landed)**                | Provider declaration lifecycle landed in `pkgs/id/crates/id-caps/src/declaration.rs` (`#5898`, 1,586 lines). Open questions (`IDEA-0062`) and registry crosswalk (`IDEA-0065`, `IDEA-0069`) are packetised below.          |
| `IDEA-0022` | 2    | **Clustered -> Packet C1-A**                   | First provider family (`kv`, `blob`, `http.fetch`, `notify`) completion relative to `#1062`.                                                                                                                               |
| `IDEA-0059` | 3    | **Clustered -> Packet C1-B**                   | Capability-certification exception policy (recorded policy, never bypass).                                                                                                                                                 |
| `IDEA-0061` | 3    | **Clustered -> Packet C1-C**                   | Capability-class assignment pass for newly registered names (`CLASS_UNKNOWN` in `id-caps/src/cap_class.rs`).                                                                                                               |
| `IDEA-0062` | 3    | **Clustered -> Packet C1-B**                   | Provider declaration open questions: key rotation & federation-scope admission (routed to `#5686`).                                                                                                                        |
| `IDEA-0065` | 3    | **Clustered -> Packet C1-C**                   | Catalogue regeneration discipline (`CLIENT_CATALOG_ENTRIES` + host macro, rejecting duplicates/unclassified kinds).                                                                                                        |
| `IDEA-0069` | 3    | **Clustered -> Packet C1-C**                   | Generated provider-registry crosswalk from `PROVIDER_REGISTRY.entries()`.                                                                                                                                                  |
| `IDEA-0072` | 3    | **Flagged: process discipline (not an issue)** | Standing doc-hygiene rule ("keep reference and research in sync on publish"); better enforced via CI/PR checklist than a standalone feature issue.                                                                         |
| `IDEA-0079` | 3    | **Clustered -> Packet C1-D**                   | Provider discovery, negotiation, per-capability routing, and failover (`#5899`).                                                                                                                                           |
| `IDEA-0080` | 3    | **Clustered -> Packet C1-A**                   | Pure-package import policy across capability tiers with compile fixtures.                                                                                                                                                  |

## 2. Issue-Ready Packets

### Packet C1-A: Complete ID core v1 minimum capability baseline, first provider family, and pure-package import policy

- **Proposed title**: `impl(id-caps): finalize v1 app capability baseline, first provider family (kv/blob/http.fetch/notify), and pure-package import fixtures`
- **Covers**: `IDEA-0002`, `IDEA-0022`, `IDEA-0080`
- **Problem statement**: `id-caps` already carries `cap_baseline.rs`, `app_level.rs`, and `http_fetch_url.rs`, yet the v1 minimum capability set an ID app can assume, the complete first provider family (`kv`, `blob`, `http.fetch`, `notify`, Refs `#1062`), and tier-enforced pure-package import compile fixtures remain unfinished across design docs and runtime wiring.
- **Dedupe evidence**: Checked open issues for `capability id` and `id-caps`; `#5955` is the umbrella design program and no open issue tracks the concrete v1 baseline + first-family completion gate.
- **Acceptance sketch**:
  1. Freeze the v1 minimum capability table in `id-caps/src/cap_baseline.rs` and document it in `pkgs/id/book/design/capabilities-providers.md`.
  2. Verify all four first-family providers (`kv`, `blob`, `http.fetch`, `notify`) have conformance tests and registry entries.
  3. Add compile-fixture tests verifying pure-package import policy per capability tier.

### Packet C1-B: Capability-certification exception policy and provider key-rotation / federation-scope admission

- **Proposed title**: `design(id-caps): specify capability-certification exception records and provider key-rotation / federation-scope admission`
- **Covers**: `IDEA-0059`, `IDEA-0062` (with residual certification policy from `IDEA-0001`)
- **Problem statement**: `id-caps/src/declaration.rs` implements the `#5898` provider declaration lifecycle, but two security-critical boundaries remain unspecified: how exceptions to capability certification are recorded as auditable policy objects (never silent bypasses), and how provider key rotation and federation-scope admission behave (currently conservatively treating a rotated key as a new provider identity, routed to `#5686`).
- **Dedupe evidence**: Checked open issues for `id-caps OR certification OR attenuation`; no open issue covers certification exception records or provider key-rotation semantics.
- **Acceptance sketch**:
  1. Define a signed `CertificationException` record schema with expiry, scope, and audit trail in `id-caps`.
  2. Resolve key-rotation continuity vs new-identity semantics and federation-scope admission rules for `declaration.rs`.

### Packet C1-C: Automated capability-catalogue generation, registry crosswalk, and `CLASS_UNKNOWN` assignment audit

- **Proposed title**: `chore(id-caps): generate provider-registry crosswalk and enforce catalogue regeneration + cap_class coverage`
- **Covers**: `IDEA-0061`, `IDEA-0065`, `IDEA-0069`
- **Problem statement**: Newly registered capability names default to `CLASS_UNKNOWN` (always disclosing) in `id-caps/src/cap_class.rs`, and the published capability catalogue risks drifting from `PROVIDER_REGISTRY.entries()` and `CLIENT_CATALOG_ENTRIES`. Automating the crosswalk and failing tests on missing, duplicate, or unclassified rows eliminates manual drift.
- **Dedupe evidence**: Checked closed doc-audit issues (`#18934`, `#19187`, `#17650`); no open issue implements automated crosswalk generation or a `CLASS_UNKNOWN` design pass.
- **Acceptance sketch**:
  1. Add a generator/check test joining `PROVIDER_REGISTRY.entries()` and `CLIENT_CATALOG_ENTRIES` against `cap_class.rs`.
  2. Fail CI on duplicate rows, unclassified capability kinds, or undocumented `CLASS_UNKNOWN` entries.

### Packet C1-D: Provider discovery, negotiation, and failover protocol

- **Proposed title**: `impl(id-caps): implement consumer/provider discovery, negotiation, and per-capability failover (#5899)`
- **Covers**: `IDEA-0079`
- **Problem statement**: Provider declarations exist in `id-caps/src/declaration.rs`, but runtime discovery, capability negotiation, per-capability routing, and failover across provider pools (`#5899`) remain design-only models.
- **Dedupe evidence**: Checked open issues for `capability id` and `id-caps`; `#21464` covers platform specialization pre-connect, not runtime provider-pool routing/failover.
- **Acceptance sketch**:
  1. Define the wire/local negotiation handshake between consumers and provider pools.
  2. Implement deterministic failover selection with refusal codes when no eligible provider satisfies the capability constraints.

## 3. Fleet Schedule Registry Cross-Reference

Periodic capability-catalogue, crosswalk, and triage checks are governed by the schedule inventory in [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (required per-schedule schema in `## Fields`, L54–L65; GitHub Actions schedules in Surface 4, L792–L912). At snapshot `d5d7ef1d61b6740df5c57497aa5f19c02cce811d` (`2027-01-02T17:13:19Z`), Surface 4 accounted for `106/107` top-level `on.schedule` workflows across `202` `.github/workflows/*.yml` files (`.github/workflows/tofu-cloudflare.yml` unregistered). No `id-caps` code, registry entries, or schedules were modified by this doc-only cross-reference.

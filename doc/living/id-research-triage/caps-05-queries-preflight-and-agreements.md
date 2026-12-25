# Research-Inventory Triage — Capabilities Part 5: Queries, Pre-Flight, & Agreements

- **Snapshot commit**: `fda11789d8be868630ee3c46b8b3ef4e1776a406`
- **Generated (UTC)**: `2026-12-09T19:05:29Z`
- **Tracking**: Refs #20788, Refs #18437, Refs #20785
- **Scope**: 10 un-issued `capabilities` entries from `pkgs/id/book/research/idea-inventory.toml` (`IDEA-0003`, `IDEA-0446`, `IDEA-0447`, `IDEA-0500`, `IDEA-0502`, `IDEA-0534`, `IDEA-0535`, `IDEA-0571`, `IDEA-0583`, `IDEA-0651`).
- **Dedupe evidence**: Checked GitHub issues (`ShortfallNode OR SessionCapabilityAgreement OR cap_agreement`, `NI-1 OR non-interference OR ceiling_audit`, `id-caps OR certification OR attenuation`), closed `#18873`, `#18318`, `#7944`, open `#21539`, `#21464`, `#21467`, and `pkgs/id/crates/id-caps/src/` (`cap_expr.rs`, `cap_agreement.rs`, `query_cap.rs`, `query_ceiling.rs`, `specialization.rs`, `ceiling_audit.rs`, `preflight.rs`).
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`).

## 1. Entry Accounting Table (10 Entries)

| Entry ID    | Tier | Disposition                                                            | Target Packet / Existing Issue / Landed Code                                                                                                                                                              |
| ----------- | ---- | ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDEA-0003` | 1    | **Clustered -> Packet C5-A**                                           | SQL/PGQ graph query as a capability boundary (`#5909`) with table sensitivity classification (`#5817`).                                                                                                   |
| `IDEA-0446` | 3    | **Deduped -> open `#21539` (and landed in `cap_expr.rs`)**             | `id-caps/src/cap_expr.rs` (2,728 lines) implements the bounded monotonic expression language citing `IDEA-0446`; runtime probe ABI is tracked in `#21539`.                                                |
| `IDEA-0447` | 3    | **Deduped -> open `#21464` (and landed in `specialization.rs`)**       | Platform specialization declarations and client pre-flight are partially landed in `id-caps/src/specialization.rs` (1,413 lines) and tracked in `#21464` / `#21467`.                                      |
| `IDEA-0500` | 1    | **Superseded / closed `#18873`**                                       | Query capabilities (`IDEA-0500`) were filed as `#18873` (closed) and landed in `id-caps/src/query_cap.rs` (845 lines) & `query_ceiling.rs` (550 lines). Update `idea-inventory.toml` status/issues field. |
| `IDEA-0502` | 2    | **Clustered -> Packet C5-A**                                           | Wire every graph read under a grant or query capability into `id-caps/src/ceiling_audit.rs` (extending `#18318` / `#7944`).                                                                               |
| `IDEA-0534` | 1    | **Deduped -> open `#21539` (and landed in `cap_expr.rs`)**             | Preference-ordered capability requirement clauses are landed in `id-caps/src/cap_expr.rs` (citing `IDEA-0534`) and tracked for runtime ABI in `#21539`.                                                   |
| `IDEA-0535` | 2    | **Clustered -> Packet C5-B**                                           | Server-generated exact capability sets for a session (evaluated from requirement expression + operator policy, intersected, journaled).                                                                   |
| `IDEA-0571` | 1    | **Clustered -> Packet C5-A**                                           | Paired-world NI-1 non-interference suite closing query existence, step-budget, cursor, and hidden-hop side channels across Falcor, Datalog, SQL/PGQ, and WGPS PIO.                                        |
| `IDEA-0583` | 2    | **Superseded (partially landed in `cap_agreement.rs`) -> Packet C5-B** | `id-caps/src/cap_agreement.rs` (2,547 lines) already implements `SessionCapabilityAgreement` and shortfall remediation; remaining runtime handshake/journal integration belongs in Packet C5-B.           |
| `IDEA-0651` | 2    | **Superseded (partially landed in `cap_agreement.rs`) -> Packet C5-B** | `id-caps/src/cap_agreement.rs` already implements agreement diffing; remaining silent-narrowing auto-approval policy on upgrade/lease renewal belongs in Packet C5-B.                                     |

## 2. Issue-Ready Packets

### Packet C5-A: Graph-query capability boundary, ceiling-audit wiring, and paired-world NI-1 non-interference suite

- **Proposed title**: `feat(id-caps,graph): enforce SQL/PGQ capability boundaries, wire graph reads to ceiling_audit, and add NI-1 non-interference suite`
- **Covers**: `IDEA-0003`, `IDEA-0502`, `IDEA-0571`
- **Problem statement**: While `query_cap.rs` and `ceiling_audit.rs` exist in `id-caps`, graph queries across Falcor, Datalog, SQL/PGQ, and WGPS PIO still need three end-to-end security guarantees: treating SQL/PGQ graph access as a sensitivity-classified capability boundary (`#5909`/`#5817`), recording every delegated graph read in `ceiling_audit`, and proving NI-1 non-interference (pushing capability/writer-set filters to scan leaves before joins/aggregates/ORDER BY/LIMIT so existence, step-budget, cursor, and hidden-hop side channels cannot leak).
- **Dedupe evidence**: Searched `NI-1 OR non-interference OR ceiling_audit`; `#18318` and `#7944` (closed) covered only the registry leg of ceiling audit, and no open issue covers NI-1 paired-world non-interference or graph-read audit wiring.
- **Acceptance sketch**:
  1. Require a verified `QueryCap` + table sensitivity classification on every SQL/PGQ query entry point.
  2. Emit a `ceiling_audit` record for every graph read executed under a grant or query capability.
  3. Add a paired-world NI-1 test suite asserting identical observable results, error codes, cursors, and step budgets when inaccessible triples are added or removed.

### Packet C5-B: Runtime session capability-set synthesis, journaled `SessionCapabilityAgreement` handshake, and silent-narrowing renewal policy

- **Proposed title**: `impl(id-caps,worlds): wire server-generated session capability sets, journaled SessionCapabilityAgreement handshake, and silent-narrowing policy`
- **Covers**: `IDEA-0535`, plus runtime wiring remainders of `IDEA-0583` and `IDEA-0651`
- **Problem statement**: `id-caps/src/cap_expr.rs` and `cap_agreement.rs` provide the pure constraint solver, shortfall tree, and agreement diffing, but runtime session startup still needs server-side synthesis of the exact granted capability set (intersected with operator policy and journaled) and automatic silent-narrowing approval on routine app upgrades and lease renewals.
- **Dedupe evidence**: Searched `ShortfallNode OR SessionCapabilityAgreement OR cap_agreement` (0 issues); `#21539` covers the `id-cap-expr/1` language and RocCap probe ABI, not the server-side journaled handshake or upgrade silent-narrowing policy.
- **Acceptance sketch**:
  1. Synthesize and journal the exact BLAKE3-hashed `SessionCapabilityAgreement` during session handshake.
  2. Auto-approve upgrades/renewals when `cap_agreement` diff proves strict narrowing (`new <= old`); require explicit approval on any widening.
     | Entry ID | Tier | Disposition | Target Packet / Existing Issue / Landed Code |
     | --- | --- | --- | --- |
     | `IDEA-0003` | 1 | **Clustered -> Packet C5-A** | SQL/PGQ graph query as a capability boundary (`#5909`) with table sensitivity classification (`#5817`). |
     | `IDEA-0446` | 3 | **Deduped -> open `#21539` (and landed in `cap_expr.rs`)** | `id-caps/src/cap_expr.rs` (2,728 lines) implements the bounded monotonic expression language citing `IDEA-0446`; runtime probe ABI is tracked in `#21539`. |
     | `IDEA-0447` | 3 | **Deduped -> open `#21464` (and landed in `specialization.rs`)** | Platform specialization declarations and client pre-flight are partially landed in `id-caps/src/specialization.rs` (1,413 lines) and tracked in `#21464` / `#21467`. |
     | `IDEA-0500` | 1 | **Superseded / closed `#18873`** | Query capabilities (`IDEA-0500`) were filed as `#18873` (closed) and landed in `id-caps/src/query_cap.rs` (845 lines) & `query_ceiling.rs` (550 lines). Update `idea-inventory.toml` status/issues field. |
     | `IDEA-0502` | 2 | **Clustered -> Packet C5-A** | Wire every graph read under a grant or query capability into `id-caps/src/ceiling_audit.rs` (extending `#18318` / `#7944`). |
     | `IDEA-0534` | 1 | **Deduped -> open `#21539` (and landed in `cap_expr.rs`)** | Preference-ordered capability requirement clauses are landed in `id-caps/src/cap_expr.rs` (citing `IDEA-0534`) and tracked for runtime ABI in `#21539`. |
     | `IDEA-0535` | 2 | **Clustered -> Packet C5-B** | Server-generated exact capability sets for a session (evaluated from requirement expression + operator policy, intersected, journaled). |
     | `IDEA-0571` | 1 | **Clustered -> Packet C5-A** | Paired-world NI-1 non-interference suite closing query existence, step-budget, cursor, and hidden-hop side channels across Falcor, Datalog, SQL/PGQ, and WGPS PIO. |
     | `IDEA-0583` | 2 | **Superseded (partially landed in `cap_agreement.rs`) -> Packet C5-B** | `id-caps/src/cap_agreement.rs` (2,547 lines) already implements `SessionCapabilityAgreement` and shortfall remediation; remaining runtime handshake/journal integration belongs in Packet C5-B. |
     | `IDEA-0651` | 2 | **Superseded (partially landed in `cap_agreement.rs`) -> Packet C5-B** | `id-caps/src/cap_agreement.rs` already implements agreement diffing; remaining silent-narrowing auto-approval policy on upgrade/lease renewal belongs in Packet C5-B. |

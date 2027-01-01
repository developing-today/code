# ID Docs Drift Audit — Slice 24: Research Part 4 (Authority, Catalogue, Clients, Contracts, Data)

- **Snapshot commit**: `f2e658cac83d969dd73ffe9743e4b0b803616fa2` (prior snapshot `4b6a3aad2b5895b0124074a60fa7d8ebdb30eb5c`)
- **Generated (UTC)**: `2027-01-01T01:40:00Z` (prior `2026-12-28T00:00:00Z`)
- **Tracking**: Refs #20792, Refs #18437, Refs #20785
- **Producer verification**: `compiled_by_producer: false` (`statically_audited_only`)

> **Status update (`f2e658cac8`, 2027-01-01 UTC):** Re-audited statically against `f2e658cac83d969dd73ffe9743e4b0b803616fa2` (`compiled_by_producer: false`). All 17 cited source files across `RS4-01` (6/6), `RS4-02` (5/5), `RS4-03` (5/5), and `RS4-05` (`pkgs/id/crates/id-pg/src/refusal.rs`, 1/1) continue to **hold** at their documented paths; `RS4-04` remains unverifiable. Reconciled shifted doc line anchors across `research-authority.md:74-79`, `research-catalogue.md:53-57`, `research-clients.md:94-98`, and `research-data.md:14,48`.

## Coverage Statement

- **Audited docs**: `pkgs/id/book/research/research-authority.md`, `pkgs/id/book/research/research-catalogue.md`, `pkgs/id/book/research/research-clients.md`, `pkgs/id/book/research/research-contracts.md`, `pkgs/id/book/research/research-data.md`
- **Total checkable behavioural/structural claims extracted**: 5
- **Verdicts**: `4` holds | `0` drifted | `1` unverifiable

## Claim Verification Matrix

| ID       | Doc `file:line`                                     | Claim summary                                                                                                                                                              | Code `file:line` (symbol)                                                                                                                                                                              | Verdict          | Disposition / Notes                                                               |
| -------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------- | --------------------------------------------------------------------------------- |
| `RS4-01` | `pkgs/id/book/research/research-authority.md:74-79` | Cites `id-core/src/petname.rs`, `id-directory/src/invites/{invitation,event}.rs`, `id-core/src/graph/{delegation,cross_signing}.rs`, and `id-caps/src/agent_delegation.rs` | `pkgs/id/crates/{id-core,id-directory,id-caps}/src/... (6 files)`                                                                                                                                      | **holds**        | Exact match: all six cited authority/delegation source files exist.               |
| `RS4-02` | `pkgs/id/book/research/research-catalogue.md:53-57` | Cites `id-caps/src/world_caps.rs`, `id-worlds/src/world/actor/execution.rs`, `examples/roc-world/{RocCap,platform}.roc`, and `id-worlds/src/world/actor.rs`                | `pkgs/id/crates/id-caps/src/world_caps.rs`, `pkgs/id/crates/id-worlds/src/world/actor/execution.rs`, `pkgs/id/crates/id-worlds/src/world/actor.rs`, `pkgs/id/examples/roc-world/{RocCap,platform}.roc` | **holds**        | Exact match: all five cited capability-catalogue files exist.                     |
| `RS4-03` | `pkgs/id/book/research/research-clients.md:94-98`   | Cites `id-native-shell/src/{main,widget}.rs`, `capability-statement.json`, `tests/capability_statement.rs`, and `id-core/src/world_presentation.rs`                        | `pkgs/id/crates/id-native-shell/{src/main.rs,src/widget.rs,capability-statement.json,tests/capability_statement.rs}`, `pkgs/id/crates/id-core/src/world_presentation.rs`                               | **holds**        | Exact match: all five cited native-shell and presentation files exist.            |
| `RS4-04` | `pkgs/id/book/research/research-contracts.md:11`    | Prescriptive contract guidance on peer-class metadata visibility before comparing stores                                                                                   | `N/A (research guidance)`                                                                                                                                                                              | **unverifiable** | Normative design recommendation rather than a checkable claim about current code. |
| `RS4-05` | `pkgs/id/book/research/research-data.md:14,48`      | `id-pg` translates and refuses rather than passing raw SQL through (citing `refusal.rs`)                                                                                   | `pkgs/id/crates/id-pg/src/refusal.rs:1`                                                                                                                                                                | **holds**        | Exact match: `pkgs/id/crates/id-pg/src/refusal.rs` exists in the workspace.       |

## Re-runnable Verification Method

```bash
test -f pkgs/id/crates/id-core/src/petname.rs && test -f pkgs/id/crates/id-caps/src/world_caps.rs && echo OK
test -f pkgs/id/crates/id-pg/src/refusal.rs && test -f pkgs/id/crates/id-native-shell/capability-statement.json && echo OK
```

## Notes

- All 17 cited source files across authority, catalogue, clients, and `id-pg` exist at their documented paths.

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../fleet-schedule-registry.md) (Verification log L66–L297 and Surface 4 GitHub Actions schedules L732–L841 audited at `15a61b64e1b3`: 95/96 cron workflows matched across 190 workflows; `.github/workflows/id-mark-assets.yml` pending registry addition).
- Scheduled `id` and drift verification workflows: [`id-docs.yml`](../../../.github/workflows/id-docs.yml) (`name: id docs`, cron `17 7 * * *` UTC, `workflow_dispatch`), [`id-check.yml`](../../../.github/workflows/id-check.yml) (`name: id`, cron `41 8 * * *` UTC, `workflow_dispatch`), and [`drift-census.yml`](../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`).
- Patch-series exchange contract: [`doc/living/patch-series-exchange.md`](../patch-series-exchange.md).

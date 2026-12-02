# Bedside & Away implementation work graph

Updated **2026-11-30T10:28Z** (live GitHub GraphQL snapshot; originally published 2026-11-13). Native parent epic: [#11967](https://github.com/developing-today/code/issues/11967) (`epic: Bedside & Away program`, 9 open native sub-issues: `#9359` and `BA-W01..BA-W08` `#9365–#9372`). Design intake tracker: [#9359](https://github.com/developing-today/code/issues/9359) (open, child of `#11967`); intake PR [#9361](https://github.com/developing-today/code/pull/9361) **merged** at `fd1d1e617c42c0eb98c3f324e9a30e39b50efad7`; intake-status reconciliation [#16849](https://github.com/developing-today/code/issues/16849) closed 2026-11-29 via [PR #16867](https://github.com/developing-today/code/pull/16867).

The owner authorized full implementation. This graph preserves all 102 source requirements (`BA-001..BA-102`) across **13 live open** `epic/bedside-and-away` issues (`#11967`, `#9359`, `#9365–#9372`, `#11754`, `#11756`, `#11757`) plus 5 closed `BA-W01` slices (`#11750–#11753`, `#11755`). All **22** live open→open native GitHub `blockedBy` edges across `BA-W01..BA-W08` are verified below. Issue creation is not implementation completion; requirements retain their original requested/optional/research classifications.

| Key    | Published work item                                                                                                         | BA scope                                       | Live native `blockedBy` (22 edges total)                          | Live state & hygiene (`2026-11-30T10:28Z`)                                                                                                                                                                                    |
| ------ | --------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------- | ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| BA-W01 | [#9365 identity, store membership and granular authorization](https://github.com/developing-today/code/issues/9365)         | BA-003, BA-043–046, BA-078–089                 | Foundation (`[]`)                                                 | Open (`status/triaged`); root workstream; 5 of 8 slices closed (L1–L4, L6), 3 open (L5 `#11754`, L7 `#11756` ready, L8 `#11757`)                                                                                              |
| BA-W02 | [#9366 canonical item graph, variants, ordering and annotations](https://github.com/developing-today/code/issues/9366)      | BA-014–042                                     | `#9365`, `#9367` (2)                                              | Open (`status/blocked`, `status/triaged`); native edges exact                                                                                                                                                                 |
| BA-W03 | [#9367 versioned commands, durable history and safe replay](https://github.com/developing-today/code/issues/9367)           | BA-017–018, BA-035–036, BA-047–051, BA-100     | Foundation (`[]`)                                                 | Open (`status/triaged`); root workstream                                                                                                                                                                                      |
| BA-W04 | [#9368 defaults, research jobs, evidence and scoped refresh](https://github.com/developing-today/code/issues/9368)          | BA-059–075                                     | `#9365`, `#9366`, `#9367` (3)                                     | Open (`status/blocked`, `status/triaged`, `task/triage`); native edges exact                                                                                                                                                  |
| BA-W05 | [#9369 decision UX, inventory, receipt staging and reports](https://github.com/developing-today/code/issues/9369)           | BA-048, BA-052–058, BA-092                     | `#9365`, `#9366`, `#9367`, `#9368` (4)                            | Open (`queue/blocked`, `status/blocked`); clean                                                                                                                                                                               |
| BA-W06 | [#9370 general and contextual steering with verified orchestration](https://github.com/developing-today/code/issues/9370)   | BA-097–100                                     | `#9365`, `#9366`, `#9367`, `#9368` (4)                            | Open (`status/triaged`); **label hygiene gap:** natively blocked (4 open blockers) but missing `status/blocked`                                                                                                               |
| BA-W07 | [#9371 backend integration, private release and operational evidence](https://github.com/developing-today/code/issues/9371) | BA-076–077, BA-090–091, BA-093–096, BA-101–102 | `#9365`, `#9366`, `#9367`, `#9368`, `#9369`, `#9370`, `#9372` (7) | Open (`status/triaged`); second-pass verification in [release evidence](design/release-evidence.md) (PR `#14289`); production promotion blocked on GitHub Environment config; **label hygiene gap:** missing `status/blocked` |
| BA-W08 | [#9372 source-list recovery and product-research acceptance gates](https://github.com/developing-today/code/issues/9372)    | BA-001–013                                     | `#9366`, `#9368` (2)                                              | Open (`status/triaged`, `task/triage`); **label hygiene gap:** natively blocked (2 open blockers) but missing `status/blocked`                                                                                                |

## BA-W01 (#9365) authorization slices (L1–L8)

All eight slices (`#11750–#11757`) are native sub-issues of [#9365](https://github.com/developing-today/code/issues/9365), governed by the BA-W01 identity, membership and authorization contract landed in [PR #11749](https://github.com/developing-today/code/pull/11749):

| Slice | Issue                                                           | State (`2026-11-30T10:28Z`) | Live labels / native `blockedBy`              | Evidence & next check                                                                                                                                                                                                                                                                                |
| ----- | --------------------------------------------------------------- | --------------------------- | --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| L1    | [#11750](https://github.com/developing-today/code/issues/11750) | **CLOSED** (`2026-11-18`)   | `status:done`                                 | Principal and installation separation ([PR #11784](https://github.com/developing-today/code/pull/11784)).                                                                                                                                                                                            |
| L2    | [#11751](https://github.com/developing-today/code/issues/11751) | **CLOSED** (`2026-11-24`)   | `status:done`                                 | Stores, membership, roles, provisioning, display names ([PR #11832](https://github.com/developing-today/code/pull/11832)).                                                                                                                                                                           |
| L3    | [#11752](https://github.com/developing-today/code/issues/11752) | **CLOSED** (`2026-11-18`)   | `status:done`                                 | Invitation lifecycle ([PR #11786](https://github.com/developing-today/code/pull/11786)).                                                                                                                                                                                                             |
| L4    | [#11753](https://github.com/developing-today/code/issues/11753) | **CLOSED** (`2026-11-24`)   | `status:done`                                 | Policy evaluator and query scopes ([PR #11993](https://github.com/developing-today/code/pull/11993), [PR #11994](https://github.com/developing-today/code/pull/11994)).                                                                                                                              |
| L5    | [#11754](https://github.com/developing-today/code/issues/11754) | **OPEN**                    | `status/blocked`; native `blockedBy: []`      | Guest claim and sign-in linking. L1/L3 closed; external gate: account-link proofs and provider setup.                                                                                                                                                                                                |
| L6    | [#11755](https://github.com/developing-today/code/issues/11755) | **CLOSED** (`2026-11-18`)   | `status:done`                                 | Unicode structural validator ([PR #11785](https://github.com/developing-today/code/pull/11785)).                                                                                                                                                                                                     |
| L7    | [#11756](https://github.com/developing-today/code/issues/11756) | **OPEN** (**ready**)        | `queue/queued`; native `blockedBy: []`        | **Unblocked & ready to finish:** enforcement on history, media, exports, summaries, jobs (`Depends on: L4. Gate: none.`; L4 `#11753` closed 2026-11-24; slice 1 landed via [PR #15761](https://github.com/developing-today/code/pull/15761) on 2026-11-26).                                          |
| L8    | [#11757](https://github.com/developing-today/code/issues/11757) | **OPEN**                    | `status/needs-triage`; native `blockedBy: []` | Negative-test suite and cache clearing (partial §8 tests 4 & 8 in [PR #11997](https://github.com/developing-today/code/pull/11997)). Body states `Depends on: L4, L5` (L5 `#11754` is open & blocked) — **graph hygiene gap:** missing native `blockedBy: [#11754]` edge and `status/blocked` label. |

## Dependency graph

All **22** live open→open native `blockedBy` edges across `BA-W01..BA-W08` (`#9365–#9372`, solid `-->`) plus the `#11967` parent hierarchy and open `BA-W01` slices (dashed `-.->`), verified at **2026-11-30T10:28Z**:

```mermaid
flowchart LR
  subgraph Epic["Program Hierarchy (#11967)"]
    i11967["#11967 Bedside & Away Epic"] -.->|"parent of"| i9359["#9359 Design intake"]
  end
  subgraph Workstreams["Core Workstreams (22 live native blockedBy edges)"]
    w01["#9365 BA-W01 Identity & Auth"] --> w02["#9366 BA-W02 Canonical Item Graph"]
    w03["#9367 BA-W03 Commands & History"] --> w02
    w01 --> w04["#9368 BA-W04 Research & Defaults"]
    w02 --> w04
    w03 --> w04
    w01 --> w05["#9369 BA-W05 Decision UX & Reports"]
    w02 --> w05
    w03 --> w05
    w04 --> w05
    w01 --> w06["#9370 BA-W06 Steering & Orchestration"]
    w02 --> w06
    w03 --> w06
    w04 --> w06
    w02 --> w08["#9372 BA-W08 Source Recovery & Gates"]
    w04 --> w08
    w01 --> w07["#9371 BA-W07 Backend & Release Evidence"]
    w02 --> w07
    w03 --> w07
    w04 --> w07
    w05 --> w07
    w06 --> w07
    w08 --> w07
  end
  subgraph BAW01Slices["BA-W01 (#9365) Open Slices"]
    l5["#11754 L5 Guest Claim (external gate)"] -.->|"prose dep (unwired)"| l8["#11757 L8 Negative Tests & Cache"]
    l7["#11756 L7 Surface Enforcement (ready)"]
  end
  w01 -.->|"parent of"| l5
  w01 -.->|"parent of"| l7
  w01 -.->|"parent of"| l8
```

## Execution order and gates

1. W01/W03 define identity, policy and command contracts together. W07 may inventory infrastructure in parallel; its final acceptance depends on all workstreams.
2. W02 implements the canonical graph against those contracts.
3. W04 scoped research/defaults and W05 decision/reporting follow the graph and authority model; prototype UI modules may be reviewed in parallel without declaring integration complete.
4. W06 steering uses the same commands and visibility checks. Manual mode remains explicitly manual until delivery/callback receipts prove connected mode.
5. W08 private evidence/research progresses independently where access permits. Missing source facts block only their research acceptance, not the generic application.
6. W07 reconciles every requirement with tests, PRs, merge and deployment evidence. Optional/deferred/externally blocked rows remain explicit and cannot count as fulfilled.

## Actual versus pending

**Actual (landed on `main` as of `2026-11-30T10:28Z`):**

- Design intake ([PR #9361](https://github.com/developing-today/code/pull/9361)), versioned private tracker implementation + component contracts ([PR #9379](https://github.com/developing-today/code/pull/9379)), and native `cf` Worker packaging ([PR #9383](https://github.com/developing-today/code/pull/9383)).
- `BA-W01` identity, membership and authorization contract ([PR #11749](https://github.com/developing-today/code/pull/11749)); five of eight `BA-W01` slices closed — L1 (`#11750`, [PR #11784](https://github.com/developing-today/code/pull/11784)), L2 (`#11751`, [PR #11832](https://github.com/developing-today/code/pull/11832)), L3 (`#11752`, [PR #11786](https://github.com/developing-today/code/pull/11786)), L4 (`#11753`, [PR #11993](https://github.com/developing-today/code/pull/11993) & [PR #11994](https://github.com/developing-today/code/pull/11994)), and L6 (`#11755`, [PR #11785](https://github.com/developing-today/code/pull/11785)); plus L7 slice 1 ([PR #15761](https://github.com/developing-today/code/pull/15761)) and L8 partial §8 tests 4 & 8 ([PR #11997](https://github.com/developing-today/code/pull/11997)).
- Staged protected `cf` release workflow ([PR #12563](https://github.com/developing-today/code/pull/12563)), `BA-W07` second-pass external/gateway test suite (25 passing test files) + restore rehearsal in [release evidence](design/release-evidence.md) ([PR #14289](https://github.com/developing-today/code/pull/14289)), accessible dialog names ([PR #14992](https://github.com/developing-today/code/pull/14992)), intake-status reconciliation closing `#16849` ([PR #16867](https://github.com/developing-today/code/pull/16867)), and Code Book `systems/bedside-and-away.md` chapter ([PR #16897](https://github.com/developing-today/code/pull/16897)).

**Pending:**

- Remaining `BA-W01` slices: finish L7 ([#11756](https://github.com/developing-today/code/issues/11756), unblocked/ready), satisfy external account-link/provider gate for L5 ([#11754](https://github.com/developing-today/code/issues/11754)), and complete L8 negative tests/cache clearing ([#11757](https://github.com/developing-today/code/issues/11757), blocked on L5).
- End-to-end workstream acceptance across `BA-W01..BA-W08` and production GitHub Environment configuration/promotion under `BA-W07` ([#9371](https://github.com/developing-today/code/issues/9371)).
- Tracker hygiene follow-ups: wire native `blockedBy` edge `#11757 ← #11754` and add `status/blocked` to `#9370`, `#9371`, `#9372`, and `#11757`. Check live issue/PR status rather than treating this snapshot as a perpetual completion record.

## External gates retained

- Private source-list access and item-specific facts are not public issue payloads and cannot be fabricated.
- Provider authentication and secret lifecycle; proof of both accounts for linking; new audience/security grants.
- Verified Archer endpoint, scoped outbound payload and signed callback/receipt contract before connected steering.
- Optional ChatGPT surface through supported authentication, never cookie/session passthrough.
- Atlas/Snowflake is explicitly deferred; D1/Turso placement is not a dual-write or synchronization promise.

## Queue ownership

Deliberately not externally enqueued while Aster's internal implementation lanes coordinate this request. Every issue contains that disposition to prevent duplicate writers. If work is handed off, explicitly transfer queue ownership; creation alone does not dispatch Archer/Muse.

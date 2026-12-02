# Issue map and dependency graph

This chapter is the Lab Book's live issue inventory and native
dependency graph, captured from GitHub GraphQL on **2026-11-30**
(`2026-11-30T10:29Z`). It enumerates every open core Lab issue,
separates **physical / on-site / hands gates** from **software /
cluster native-blocked tasks**, documents the
`#6073 ↔ #6067/#6068` cycle-inversion trap, and records live graph
hygiene items awaiting remediation.

The programme tracker
[#13905 — Code Book + Lab Book programme](https://github.com/developing-today/code/issues/13905)
closed `COMPLETED` on **2026-11-26** after all four initial
deliverables landed; no active open Lab Book tracker issue
currently exists, and follow-up work continues on its own owning
issues (`#13910`, `#13920`, `#17071`, and the cluster programme below).
This chapter expands the 46-issue 7-label (`app/lab-cluster`, `epic/lab-cluster*`, `primary-parent/lab-cluster*`, `roadmap/lab-cluster`) census with the full 49-issue union, native dependency DAG, `#6073 ↔ #6067/#6068` cycle-inversion guard, and hygiene ledger.

## Scope and snapshot summary (`2026-11-30T10:29Z`)

| Metric                                           | Live count | Notes                                                                                                                                                                                                                                                                                                                                                     |
| ------------------------------------------------ | ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Core open Lab issues                             | **49**     | **42** `epic/lab-cluster` (`12` in milestone `Lab cluster program`, `28` in milestone `Lab cluster`, `2` unmilestoned: `#1813`, `#14017`) + **7** Lab-scoped non-epic issues (`#1280`, `#5783`, `#10417`, `#12461`, `#13643`, `#13910`, `#13920`). Reconciles the earlier review count of 48 by accounting for all `42 + 7 = 49` live open union members. |
| Internal open→open native `blockedBy` edges      | **35**     | Across 3 graph components (14 cluster spine + 14 inventory/firmware/egress/storage/power + 7 switches/routing/mesh/interconnect).                                                                                                                                                                                                                         |
| Cross-program open→open native `blockedBy` edges | **1**      | `#6066 → #6052` (Atlas search storage/deployment wait on home lab physical build-out).                                                                                                                                                                                                                                                                    |
| Cycles in native graph                           | **0**      | Must remain 0 — see the `#6073 ↔ #6067/#6068` cycle-inversion warning below.                                                                                                                                                                                                                                                                              |
| Closed native parents                            | **0**      | Every live parent reference on core Lab issues is open.                                                                                                                                                                                                                                                                                                   |
| Stale closed `blockedBy` edges                   | **1**      | `#1086 ← #1084` (`#1084` closed `2026-11-10` via PR `#7763`).                                                                                                                                                                                                                                                                                             |
| `status/in-progress` with open native blockers   | **0**      | Reduced from 1 after `#5203` was corrected live on `2026-11-30T09:20Z` (`status/in-progress` → `status/blocked`).                                                                                                                                                                                                                                         |
| Open native `blockedBy` missing `status/blocked` | **4**      | `#1105`, `#1811`, `#6068`, `#14017`.                                                                                                                                                                                                                                                                                                                      |
| Blocked label without open native `blockedBy`    | **18**     | 13 physical/on-site/hands roots + `#1093` (`status/waiting-dependency`, parked) + 3 cross-repo/unreconciled (`#4904`, `#10417`, `#13643`) + 1 prose-only dep (`#1810` on `#1080`).                                                                                                                                                                        |

### Gate partition (physical / hands vs software / cluster)

Every open core Lab issue falls into one of two operational
partitions so agents and operators can see immediately what requires
physical presence in Osseo versus what is blocked in the native
dependency graph:

- **Physical / on-site / human gates (18 open issues without open native blockers):**
  - **13 physical / hands roots:** `#1080`, `#1083`, `#1095`, `#1096`, `#1097`, `#1099`, `#1280`, `#6070`, `#6071`, `#6073`, `#6074`, `#6075`, `#13920`.
  - **2 logistics / access gates:** `#1104` (electrician quotes/schedule, `user/owned`), `#13910` (AliExpress purchase-history access from Drew).
  - **3 human-decision / external / unreconciled gates:** `#4904` (OCI tenancy browser/support escalation, Gap 9), `#5030` (egress strategy `user/review` ratification), `#8873` (P9 lab integration unratified draft, Gap 13).
- **Software / cluster native-blocked tasks (21 open issues with ≥ 1 open native `blockedBy`):**
  `#1081`, `#1085`, `#1086`, `#1087`, `#1088`, `#1090`, `#1092`, `#1098`, `#1100`, `#1101`, `#1102`, `#1105`, `#1106`, `#1811`, `#1813`, `#5203`, `#6067`, `#6068`, `#6077`, `#8408`, `#14017` (of which `#1085`, `#1101`, `#1105`, `#1106`, `#6067`, `#6068`, and `#6077` also require physical work once their native blockers clear).
- **Umbrella trackers, prose-gated overlap, parked, and cross-domain items (10 open issues):**
  `#1817` (programme umbrella), `#6066` (physical build-out tracker), `#12461` (maintenance umbrella), `#1091` (cloud extension epic, Gap 9), `#1810` (prose-gated by `#1080`, overlaps `#1080`/`#1095–#1098`), `#1093` (ESP32 wing, parked), `#5772` (declarative VMs, parked), `#5783` (ESP32 platform line), `#10417` (cross-repo ESP32 format workflow), `#13643` (Tanmatsu ESP32-P4 presenter).

---

## Cycle-inversion warning: `#6073 ↔ #6067/#6068`

> **CRITICAL — DO NOT WIRE `#6073 blockedBy #6067, #6068` NAIVELY.**
> The live native dependency graph and the live prose on `#6073`
> point in **opposite directions**. Adding `#6073 blockedBy #6067`
> and `#6073 blockedBy #6068` without first removing
> `#6067 blockedBy #6073` creates **both a 2-node cycle
> (`#6073 ↔ #6067`) and a 3-node cycle
> (`#6073 → #6067 → #6068 → #6073`)**.

### Live state verified `2026-11-30T10:27Z`

**Live native GraphQL edges (switches BEFORE router and mesh Wi-Fi):**

| Issue                                                                                 | Native `blockedBy`        | Native `blocking` | Safety labels                                                                 |
| ------------------------------------------------------------------------------------- | ------------------------- | ----------------- | ----------------------------------------------------------------------------- |
| [#6073](https://github.com/developing-today/code/issues/6073) — rack Dell switch 1    | _(none)_                  | `#6067`, `#6077`  | `status/blocked`, `mode/physical`, `user/escalated`                           |
| [#6074](https://github.com/developing-today/code/issues/6074) — rack Dell switch 2    | _(none)_                  | `#6067`, `#6077`  | `status/blocked`, `mode/physical`, `user/escalated`                           |
| [#6075](https://github.com/developing-today/code/issues/6075) — rack Dell switch 3    | _(none)_                  | `#6067`, `#6077`  | `status/blocked`, `mode/physical`, `user/escalated`                           |
| [#6067](https://github.com/developing-today/code/issues/6067) — edge routing & rewire | `#6073`, `#6074`, `#6075` | `#6068`           | `status/blocked`, `mode/physical`                                             |
| [#6068](https://github.com/developing-today/code/issues/6068) — mesh Wi-Fi rewire     | `#6067`                   | _(none)_          | `queue/queued`, `mode/physical`, `work/assigned` _(missing `status/blocked`)_ |
| [#6077](https://github.com/developing-today/code/issues/6077) — cluster interconnect  | `#6073`, `#6074`, `#6075` | _(none)_          | `status/blocked`, `mode/physical`                                             |

**Contradictory prose records (unreconciled):**

1. **`#6073` body `hands:v1` marker (router and mesh BEFORE switch 1):**
   `action="After #6067 and #6068 close, rack Dell switch 1 on its rails in the server room and record its model, hostname, and management address here."`
2. **`#6073` comments citing Drew's `2026-11-12` answer** (census comment `7257135697` on `2026-11-29T14:13:23Z` and Felix safety-stop comment `7274171504` on `2026-11-30T09:24:45Z`): switches go in `"sometime soon but after ap mesh and router"`, aligning with Drew's `2026-11-05` networking priority (`router and Wi-Fi first`, recorded in [The Osseo site](../site/the-osseo-site.md)).
3. **`#6067` body (filed `2026-11-04`, switches BEFORE router):**
   `"Sequencing: after the Dell switches are racked and configured (see #6066)."` (Consistent with the live native edges; `#6074` and `#6075`'s `hands:v1` markers do not carry the `"After #6067 and #6068 close"` prefix.)
4. **`#6068` body:** `"after edge routing"` (consistent with native `#6067 → #6068`).

**Live safety stop:** On `2026-11-30T09:24:45Z` (comment `7274171504` on `#6073`), automation verified the live GraphQL edges and intentionally **did not flip them** because `#6073`, `#6074`, and `#6075` carry `user/escalated` and prose contradicts itself across `#6073` versus `#6067`/`#6066`. Per [Keeping this book current](../development/keeping-this-book-current.md), this book flags the contradiction as unreconciled and does not pick a winner editorially.

### Mandatory P1.1 remove-before-add safe-flip sequence

Execute the graph mutation **only after Drew posts an explicit owner ruling** on `#6073` (clarifying whether `#6067 → #6068` precedes `#6073` alone or all three Dell switches `#6073–#6075`, or whether `#6066`'s switches-first order stands):

1. **Confirm owner ruling (hard gate):** Do not mutate any `user/escalated` issue (`#6073`, `#6074`, `#6075`) without Drew's explicit sign-off on `#6073`.
2. **Remove conflicting native edges first:** Delete `#6067 blockedBy #6073` (and delete `#6067 blockedBy #6074` and `#6067 blockedBy #6075` if Drew rules that all three Dell switches follow router and mesh Wi-Fi).
3. **Add inverted native edges second:** Only after Step 2 succeeds, add `#6073 blockedBy #6067` and `#6073 blockedBy #6068` (plus `#6074`/`#6075` if included in Drew's ruling).
4. **Verify zero cycles and label hygiene:** Confirm the updated subgraph has 0 cycles (either `#6067 → #6068 → #6073/#6074/#6075 → #6077` or `#6074/#6075 → #6067 → #6068 → #6073 → #6077`) and add `status/blocked` to `#6068`.
5. **Synchronize prose and book chapters:** Update `#6067`'s body sequencing line (or `#6073`'s `hands:v1` marker if switches-first is reaffirmed) and update [The Osseo site](../site/the-osseo-site.md), [Switches](../network/switches.md), and this chapter in the same pass.

---

## Live native dependency DAG

Solid arrows (`-->`) show the **35 internal open→open native `blockedBy` edges** plus the **1 cross-program native edge (`#6066 → #6052`)** live on `2026-11-30T10:29Z`. Dashed arrows (`-.->`) show prose-only dependencies, the stale closed edge (`#1084 → #1086`), and the `#6073 ↔ #6067/#6068` inversion conflict.

```mermaid
flowchart LR
  subgraph C1["Component 1: Cluster Spine (14 native edges)"]
    n1080["#1080 Hardware inventory (physical root)"]
    n1083["#1083 Basement power & space (physical root)"]
    n1084["#1084 Network fabric (CLOSED 2026-11-10)"]
    n1081["#1081 Firmware/BIOS/BMC audit"]
    n1085["#1085 Storage assembly & validation"]
    n1086["#1086 TALM + Talos bootstrap"]
    n1087["#1087 Cozystack platform"]
    n14017["#14017 Cozystack Phase 2 net (missing status/blocked)"]
    n1088["#1088 Platform services"]
    n1090["#1090 Observability, backup & recovery"]
    n1092["#1092 First workload - ID app"]

    n1080 --> n1081
    n1080 --> n1085
    n1080 --> n1086
    n1083 --> n1085
    n1083 --> n1086
    n1085 --> n1086
    n1085 --> n1088
    n1084 -. "STALE CLOSED edge" .-> n1086
    n1086 --> n1087
    n1086 --> n14017
    n1087 --> n1088
    n1087 --> n1090
    n1087 --> n1092
    n1088 --> n1090
    n1088 --> n1092
  end

  subgraph C2["Component 2: Inventory, Firmware, Egress, Power & Storage (14 native edges)"]
    n1095["#1095 Stats: core Threadrippers (physical)"]
    n1096["#1096 Stats: remaining + HDDs (physical)"]
    n1097["#1097 Verify NIC & switch facts (physical)"]
    n1098["#1098 Rank & pick first 3-5 nodes"]
    n1106["#1106 Basement cleanup & rack layout"]
    n1811["#1811 BMC/BIOS audit + KVM verify (missing status/blocked)"]
    n5030["#5030 Egress strategy (user/review)"]
    n5203["#5203 Measured egress budgets (status/blocked)"]
    n8408["#8408 Egress admission & priorities"]
    n1099["#1099 Collect BIOS/BMC versions (physical)"]
    n1100["#1100 Define golden firmware baseline"]
    n1101["#1101 Bring core machines to baseline"]
    n1102["#1102 Routine KVM screenshot verification"]
    n1104["#1104 Engage electrician (human root)"]
    n1105["#1105 Install 20A circuits (missing status/blocked)"]
    n1810["#1810 Pick first 3-5 cluster machines (overlaps #1080)"]
    n1813["#1813 Storage pools: RAID10 HDD + LINSTOR/DRBD"]

    n1095 --> n1098
    n1095 --> n1811
    n1096 --> n1098
    n1096 --> n1811
    n1097 --> n1098
    n1097 --> n5203
    n1098 --> n1106
    n5030 --> n8408
    n5203 --> n8408
    n5030 -. "prose-only" .-> n5203
    n1099 --> n1100
    n1100 --> n1101
    n1100 --> n1102
    n1104 --> n1105
    n1810 --> n1813
  end

  subgraph C3["Component 3: Switches, Edge Routing, Mesh & Interconnect (7 native edges - INVERSION WARNING)"]
    n6073["#6073 Dell switch 1 (physical, escalated)"]
    n6074["#6074 Dell switch 2 (physical, escalated)"]
    n6075["#6075 Dell switch 3 (physical, escalated)"]
    n6067["#6067 Edge routing & rewire (physical)"]
    n6068["#6068 Mesh Wi-Fi rewire (missing status/blocked)"]
    n6077["#6077 Cluster interconnect (physical)"]

    n6073 --> n6067
    n6074 --> n6067
    n6075 --> n6067
    n6067 --> n6068
    n6073 --> n6077
    n6074 --> n6077
    n6075 --> n6077
    n6067 -. "INVERSION CONFLICT (prose)" .-> n6073
    n6068 -. "INVERSION CONFLICT (prose)" .-> n6073
  end

  subgraph XPROG["Cross-Program Seams"]
    n6066["#6066 Lab physical build-out epic"]
    n6052["#6052 Atlas search deployment (Atlas)"]
    n10697["#10697 ID hosted-worlds P5 pack (ID)"]

    n6066 --> n6052
  end

  n1080 -. "prose-only" .-> n1810
  n6077 -. "prose-only" .-> n1086
  n6077 -. "prose-only" .-> n1087
  n1086 -. "prose-only (Lab to ID)" .-> n10697
```

---

## Complete core Lab open issue inventory (49 issues)

All 49 issues below were verified **OPEN** via GitHub GraphQL on
`2026-11-30T10:29Z`.

### Group A — Programme umbrella and cluster epics (13 issues)

12 open epics in milestone `Lab cluster program` (all carrying
`epic/lab-cluster`) plus maintenance umbrella `#12461` (`parent: #1817`).
Note that former fabric epic
[#1084](https://github.com/developing-today/code/issues/1084) closed
on `2026-11-10` via PR `#7763` and is therefore excluded from the open
count (see [Closed reference summary](#closed-reference-summary)).

| #                                                               | Title                                                            | Milestone           | Parent      | Native `blockedBy`                                      | Native `blocking`                      | Key status / mode / priority labels                                                   | Gate class                                                                                           |
| --------------------------------------------------------------- | ---------------------------------------------------------------- | ------------------- | ----------- | ------------------------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| [#1817](https://github.com/developing-today/code/issues/1817)   | EPIC: Basement Talos/Cozystack cluster program                   | Lab cluster program | `#8986` (O) | —                                                       | —                                      | `status/triaged`, `priority/normal`, `epic/lab-cluster`                               | Programme umbrella                                                                                   |
| [#1080](https://github.com/developing-today/code/issues/1080)   | epic(cluster): hardware inventory & first-node selection         | Lab cluster program | `#1817` (O) | —                                                       | `#1081`, `#1085`, `#1086`, `#1084` (C) | `status/blocked`, `mode/hybrid`, `user/escalated`, `priority/normal`                  | Physical / hands root                                                                                |
| [#1081](https://github.com/developing-today/code/issues/1081)   | epic(cluster): firmware / BIOS / BMC audit & standardization     | Lab cluster program | —           | `#1080`                                                 | —                                      | `status/blocked`, `mode/hybrid`, `priority/normal`                                    | Software/cluster native-blocked (`#1080`)                                                            |
| [#1083](https://github.com/developing-today/code/issues/1083)   | epic(cluster): basement power & space                            | Lab cluster program | —           | —                                                       | `#1085`, `#1086`                       | `status/blocked`, `mode/physical`, `user/owned`, `priority/normal`                    | Physical / hands root                                                                                |
| [#1085](https://github.com/developing-today/code/issues/1085)   | epic(cluster): storage assembly & design validation              | Lab cluster program | —           | `#1080`, `#1083`                                        | `#1086`, `#1088`                       | `status/blocked`, `mode/physical`, `priority/normal`                                  | Native-blocked (`#1080`, `#1083`) + physical                                                         |
| [#1086](https://github.com/developing-today/code/issues/1086)   | epic(cluster): TALM + Talos bootstrap                            | Lab cluster program | —           | `#1080`, `#1083`, `#1085`, **`#1084` (CLOSED — stale)** | `#1087`, `#14017`                      | `status/blocked`, `status/parked`, `mode/hybrid`, `user/escalated`, `priority/normal` | Native-blocked + stale `#1084`; prose-gated by `#6077`; prose-gates ID `#10697`                      |
| [#1087](https://github.com/developing-today/code/issues/1087)   | epic(cluster): Cozystack platform                                | Lab cluster program | —           | `#1086`                                                 | `#1088`, `#1090`, `#1092`              | `status/blocked`, `mode/online`, `priority/normal`                                    | Software/cluster native-blocked (`#1086`); prose-gated by `#6077`                                    |
| [#1088](https://github.com/developing-today/code/issues/1088)   | epic(cluster): platform services                                 | Lab cluster program | —           | `#1085`, `#1087`                                        | `#1090`, `#1092`                       | `status/blocked`, `mode/online`, `priority/normal`                                    | Software/cluster native-blocked (`#1085`, `#1087`)                                                   |
| [#1090](https://github.com/developing-today/code/issues/1090)   | epic(cluster): observability, backup & recovery                  | Lab cluster program | —           | `#1087`, `#1088`                                        | —                                      | `status/blocked`, `mode/online`, `priority/normal`                                    | Software/cluster native-blocked (`#1087`, `#1088`)                                                   |
| [#1091](https://github.com/developing-today/code/issues/1091)   | epic(cluster): cloud extension (OCI free fleet & egress offload) | Lab cluster program | —           | —                                                       | —                                      | `status/triaged`, `mode/online`, `priority/normal`                                    | Unreconciled Gap 9 (OCI stood down `2026-10-31`, `#1091`/`#4904` open; `#5030` awaits `user/review`) |
| [#1092](https://github.com/developing-today/code/issues/1092)   | epic(cluster): first workload - the ID app                       | Lab cluster program | —           | `#1087`, `#1088`                                        | —                                      | `status/blocked`, `status/triaged`, `mode/online`, `priority/normal`                  | Software/cluster native-blocked (`#1087`, `#1088`) + Gap 12                                          |
| [#1093](https://github.com/developing-today/code/issues/1093)   | epic(cluster): ESP32 wing                                        | Lab cluster program | —           | —                                                       | —                                      | `status/parked`, `status/waiting-dependency`, `mode/hybrid`, `priority/low`           | Parked / side-line (Ideas horizon)                                                                   |
| [#12461](https://github.com/developing-today/code/issues/12461) | epic(lab-cluster): maintenance                                   | —                   | `#1817` (O) | —                                                       | —                                      | `app/lab-cluster`, `epic/lab-cluster-maintenance`, `kind/tracker`, `priority/low`     | Maintenance umbrella (parent of `#1280`)                                                             |

### Group B — Hardware inventory, firmware, power and storage tasks (14 issues)

| #                                                             | Title                                                                                     | Milestone   | Parent      | Native `blockedBy`        | Native `blocking` | Key status / mode / priority labels                                                      | Gate class / hygiene notes                                        |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ----------- | ----------- | ------------------------- | ----------------- | ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| [#1095](https://github.com/developing-today/code/issues/1095) | task(cluster): gather stats - core Threadripper machines                                  | Lab cluster | `#1080` (O) | —                         | `#1098`, `#1811`  | `status/blocked`, `status/triaged`, `mode/hybrid`, `user/escalated`, `priority/normal`   | Physical / hands gate (Gap 1)                                     |
| [#1096](https://github.com/developing-today/code/issues/1096) | task(cluster): gather stats - remaining machines + boxed HDD baseline                     | Lab cluster | `#1080` (O) | —                         | `#1098`, `#1811`  | `status/blocked`, `status/triaged`, `mode/physical`, `user/escalated`, `priority/normal` | Physical / hands gate (Gap 1)                                     |
| [#1097](https://github.com/developing-today/code/issues/1097) | task(cluster): verify NIC and switch-gear facts                                           | Lab cluster | `#1080` (O) | —                         | `#1098`, `#5203`  | `status/blocked`, `mode/hybrid`, `user/escalated`, `priority/normal`                     | Physical / hands gate (Gap 2)                                     |
| [#1098](https://github.com/developing-today/code/issues/1098) | task(cluster): rank machines and name the first 3-5 nodes                                 | Lab cluster | `#1080` (O) | `#1095`, `#1096`, `#1097` | `#1106`           | `status/blocked`, `mode/online`, `priority/normal`                                       | Software/cluster native-blocked                                   |
| [#1099](https://github.com/developing-today/code/issues/1099) | task(cluster): collect current BIOS/BMC versions and settings - core machines             | Lab cluster | `#1081` (O) | —                         | `#1100`           | `status/blocked`, `mode/hybrid`, `priority/normal`                                       | Physical / hands gate                                             |
| [#1100](https://github.com/developing-today/code/issues/1100) | task(cluster): define the golden firmware/settings baseline                               | Lab cluster | `#1081` (O) | `#1099`                   | `#1101`, `#1102`  | `status/blocked`, `mode/online`, `priority/normal`                                       | Software/cluster native-blocked                                   |
| [#1101](https://github.com/developing-today/code/issues/1101) | task(cluster): bring core machines to the golden baseline                                 | Lab cluster | `#1081` (O) | `#1100`                   | —                 | `status/blocked`, `mode/hybrid`, `user/escalated`, `priority/normal`                     | Native-blocked + physical                                         |
| [#1102](https://github.com/developing-today/code/issues/1102) | task(cluster): routine KVM screenshot verification + reappliable config                   | Lab cluster | `#1081` (O) | `#1100`                   | —                 | `status/blocked`, `mode/online`, `priority/normal`                                       | Software/cluster native-blocked                                   |
| [#1104](https://github.com/developing-today/code/issues/1104) | task(cluster): engage an electrician (quotes + schedule)                                  | Lab cluster | `#1083` (O) | —                         | `#1105`           | `status/needs-triage`, `mode/hybrid`, `user/owned`, `priority/normal`                    | Human / logistics root (Gap 6)                                    |
| [#1105](https://github.com/developing-today/code/issues/1105) | task(cluster): install and verify the dedicated 20A circuits                              | Lab cluster | `#1083` (O) | `#1104`                   | —                 | `status/needs-triage`, `mode/physical`, `user/owned`, `priority/normal`                  | Native-blocked (`#1104`) + physical; **missing `status/blocked`** |
| [#1106](https://github.com/developing-today/code/issues/1106) | task(cluster): basement cleanup + rack layout for the first nodes                         | Lab cluster | `#1083` (O) | `#1098`                   | —                 | `status/blocked`, `mode/physical`, `user/owned`, `priority/normal`                       | Native-blocked (`#1098`) + physical                               |
| [#1810](https://github.com/developing-today/code/issues/1810) | Hardware inventory + hardware-stats gathering: pick the first 3–5 cluster machines        | Lab cluster | `#1817` (O) | —                         | `#1813`           | `status/blocked`, `priority/normal`                                                      | Prose-only dep on `#1080` (overlaps `#1080`/`#1095–#1098`)        |
| [#1811](https://github.com/developing-today/code/issues/1811) | BMC/BIOS configuration audit + routine KVM screenshot verification system                 | Lab cluster | `#1817` (O) | `#1095`, `#1096`          | —                 | `status/triaged`, `work/assigned`, `priority/normal`                                     | Native-blocked (`#1095`, `#1096`); **missing `status/blocked`**   |
| [#1813](https://github.com/developing-today/code/issues/1813) | Storage pools: RAID10 HDD tier for RustFS + striped/mirrored NVMe tiers with LINSTOR/DRBD | —           | `#1817` (O) | `#1810`                   | —                 | `status/blocked`, `priority/low`, `epic/lab-cluster`                                     | Software/cluster native-blocked (`#1810`)                         |

### Group C — Physical build-out, switches, edge routing, mesh and interconnect (11 issues)

| #                                                               | Title                                                                                                    | Milestone   | Parent       | Native `blockedBy`            | Native `blocking`      | Key status / mode / priority labels                                                     | Gate class / hygiene notes                                                                       |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | ----------- | ------------ | ----------------------------- | ---------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| [#6066](https://github.com/developing-today/code/issues/6066)   | epic(lab): home lab build-out — racking, switches, edge routing, mesh Wi-Fi, cluster bring-up (tracking) | Lab cluster | —            | —                             | **`#6052` (Atlas, O)** | `meta/epic`, `status/triaged`, `priority/normal`                                        | Physical build-out tracker (natively blocks Atlas `#6052`)                                       |
| [#6070](https://github.com/developing-today/code/issues/6070)   | ops(lab): another 4 each of racking (as dictated)                                                        | Lab cluster | —            | —                             | —                      | `status/blocked`, `mode/physical`, `user/escalated`, `priority/normal`                  | Physical / hands gate (Gap 5)                                                                    |
| [#6071](https://github.com/developing-today/code/issues/6071)   | ops(lab): install 3 more Celestia DX010 units                                                            | Lab cluster | —            | —                             | —                      | `status/blocked`, `mode/physical`, `user/escalated`, `priority/normal`                  | Physical / hands gate (Gap 4); prose-related to `#6073`                                          |
| [#6073](https://github.com/developing-today/code/issues/6073)   | ops(lab): rack Dell switch 1 — rails, firmware, initial config, config stored, labels                    | Lab cluster | —            | —                             | **`#6067`**, `#6077`   | `status/blocked`, `mode/physical`, `user/escalated`, `priority/normal`                  | **CYCLE-INVERSION TRAP** (`#6073 ↔ #6067/#6068`); physical root                                  |
| [#6074](https://github.com/developing-today/code/issues/6074)   | ops(lab): rack Dell switch 2 — rails, firmware, initial config, config stored, labels                    | Lab cluster | —            | —                             | `#6067`, `#6077`       | `status/blocked`, `mode/physical`, `user/escalated`, `priority/normal`                  | Physical / hands gate; part of `#6073–#6075` switch group                                        |
| [#6075](https://github.com/developing-today/code/issues/6075)   | ops(lab): rack Dell switch 3 — rails, firmware, initial config, config stored, labels                    | Lab cluster | —            | —                             | `#6067`, `#6077`       | `status/blocked`, `mode/physical`, `user/escalated`, `priority/normal`                  | Physical / hands gate; part of `#6073–#6075` switch group                                        |
| [#6067](https://github.com/developing-today/code/issues/6067)   | ops(lab): reconfigure the edge routing and rewire                                                        | Lab cluster | —            | **`#6073`, `#6074`, `#6075`** | `#6068`                | `status/blocked`, `mode/physical`, `priority/normal`                                    | **CYCLE-INVERSION TRAP** — native-blocked by `#6073–#6075`; contradicts `#6073` prose            |
| [#6068](https://github.com/developing-today/code/issues/6068)   | ops(lab): rewire the mesh Wi-Fi                                                                          | Lab cluster | —            | `#6067`                       | —                      | `queue/queued`, `mode/physical`, `work/assigned`, `priority/normal`                     | Native-blocked (`#6067`) + physical; **missing `status/blocked`**; part of `#6073` inversion set |
| [#6077](https://github.com/developing-today/code/issues/6077)   | ops(lab): cluster interconnect — connect the dozen cluster machines + 2–3 mini PCs                       | Lab cluster | —            | `#6073`, `#6074`, `#6075`     | —                      | `status/blocked`, `mode/physical`, `priority/normal`                                    | Native-blocked by switches + physical; prose-only gates `#1086` & `#1087`                        |
| [#13920](https://github.com/developing-today/code/issues/13920) | Lab: switches — complete the inventory, then integrate and rack                                          | —           | —            | —                             | —                      | `status/blocked`, `roadmap/lab-cluster`, `priority/normal`                              | Physical / hands gate; owns merged-list item 4 (overlaps `#6073–#6075`)                          |
| [#1280](https://github.com/developing-today/code/issues/1280)   | Home network: IPv6 uplink stalls on payload transfers (PMTUD/router/ISP)                                 | —           | `#12461` (O) | —                             | —                      | `status/blocked`, `user/escalated`, **`priority/high`**, `epic/lab-cluster-maintenance` | Home WAN / router / ISP physical gate                                                            |

### Group D — Egress, cloud extension, platform design, inventory and microcontrollers (11 issues)

| #                                                               | Title                                                                                                                        | Milestone   | Parent      | Native `blockedBy` | Native `blocking` | Key status / mode / priority labels                                                 | Gate class / hygiene notes                                                                                                                      |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ----------- | ----------- | ------------------ | ----------------- | ----------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| [#4904](https://github.com/developing-today/code/issues/4904)   | ops(cluster): OCI tenancy access + Always Free fleet provisioning (child of `#1091`)                                         | Lab cluster | `#1091` (O) | —                  | —                 | `status/blocked`, `mode/online`, `user/escalated`, `priority/low`                   | **Unreconciled Gap 9** (Oracle refs `CPCOE-29381` / `261024-000583` / `261026-001280` vs `2026-10-31` OCI stand-down)                           |
| [#5030](https://github.com/developing-today/code/issues/5030)   | design(cluster): egress strategy for 2 Gbps home fiber — budgets, tunnel topology, failure matrix                            | Lab cluster | `#1091` (O) | —                  | `#8408`           | `status/triaged`, `user/review`, `priority/normal`                                  | Human review gate (PR `#8399` merged, awaits Drew ratification); prose-only blocker on `#5203`                                                  |
| [#5203](https://github.com/developing-today/code/issues/5203)   | impl(cluster): establish measured egress budgets and alerting                                                                | Lab cluster | `#5030` (O) | `#1097`            | `#8408`           | `status/blocked`, `work/assigned`, `priority/normal`                                | Software/cluster native-blocked (`#1097`); **fixed live `2026-11-30T09:20Z`** (`status/in-progress` → `status/blocked`); prose-gated by `#5030` |
| [#8408](https://github.com/developing-today/code/issues/8408)   | impl(cluster): enforce egress admission and degraded-link priorities                                                         | Lab cluster | —           | `#5030`, `#5203`   | —                 | `status/blocked`, `work/assigned`, `priority/low`                                   | Software/cluster native-blocked (`#5030`, `#5203`)                                                                                              |
| [#5772](https://github.com/developing-today/code/issues/5772)   | VMs: declarative guest definitions (nixvirt / microvm.nix) + mutable carve-out list                                          | Lab cluster | —           | —                  | —                 | `status/parked`, `work/assigned`, `priority/normal`                                 | Parked                                                                                                                                          |
| [#8873](https://github.com/developing-today/code/issues/8873)   | design(P9): Lab integration — DRAFT for Drew's ratification                                                                  | Lab cluster | —           | —                  | —                 | `status/in-progress`, `kind/design`, `priority/normal`                              | Unratified draft (Gap 13)                                                                                                                       |
| [#14017](https://github.com/developing-today/code/issues/14017) | design(cluster): Cozystack bring-up + platform networking (Phase 2)                                                          | —           | `#1087` (O) | `#1086`            | —                 | `status/needs-review`, `epic/lab-cluster`, `roadmap/lab-cluster`, `priority/normal` | Software/cluster native-blocked (`#1086`); **missing `status/blocked`**                                                                         |
| [#13910](https://github.com/developing-today/code/issues/13910) | Lab: aggregate AliExpress purchase history into a hardware inventory                                                         | —           | —           | —                  | —                 | `status/needs-info`, `roadmap/lab-cluster`, `priority/low`                          | Human access gate (Drew AliExpress access, Gap 11)                                                                                              |
| [#5783](https://github.com/developing-today/code/issues/5783)   | id: design: ESP32 hardware platform line — boards, provisioning, firmware lifecycle, OTA, power                              | —           | —           | —                  | —                 | `status/triaged`, `app/id`, `epic/id-program`, `priority/low`                       | Cross-domain Lab/ID (merged-list item 24)                                                                                                       |
| [#10417](https://github.com/developing-today/code/issues/10417) | replicate: format auto-fix workflow to `dezren39/muse-esp32-screen` (from code PoC `#2015`; target repo has issues disabled) | —           | —           | —                  | —                 | `queue/blocked`, `app/fleet`, `epic/fleet-orchestration`, `priority/normal`         | Cross-repo ESP32 workflow                                                                                                                       |
| [#13643](https://github.com/developing-today/code/issues/13643) | id: embedded presenter slice (Tanmatsu class A) — world presenter as an AppFS app on ESP32-P4                                | —           | —           | —                  | —                 | `status/blocked`, `app/id`, `epic/id-program`, `priority/normal`                    | Cross-domain ESP32-P4 / ID                                                                                                                      |

---

## Cross-program seams

| External issue                                                  | Domain                       | Relationship to Lab                                                                                                                                         | Live state (`2026-11-30T10:29Z`)                     |
| --------------------------------------------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| [#6052](https://github.com/developing-today/code/issues/6052)   | Atlas (`epic/atlas-program`) | **Native edge:** `blockedBy: [#6066]` (home lab physical build-out tracker)                                                                                 | Open (`status/blocked`, `status/waiting-dependency`) |
| [#10697](https://github.com/developing-today/code/issues/10697) | ID (`epic/id-platform`)      | **Prose-only seam:** ID hosted-worlds v1 P5 basement-cluster deployment pack depends on Lab `#1086` (Talos bootstrap); no native `blockedBy` edge wired yet | Open (`priority/normal`, `blockedBy: []`)            |
| [#2292](https://github.com/developing-today/code/issues/2292)   | ID (`epic/id-program`)       | TigerBeetle cluster provisioning (broad Lab thematic seam only)                                                                                             | Open (`status/deferred`)                             |

---

## Live graph hygiene ledger

The following graph-hygiene items were verified live on
`2026-11-30T10:29Z` and tracked for automated/manual remediation
(playbook phases P0–P1):

- **`status/in-progress` with open blockers (0 remaining):** `#5203`
  was corrected live on `2026-11-30T09:20:14Z` (`status/in-progress` →
  `status/blocked`, retaining `work/assigned` and native `blockedBy: [#1097]`).
- **Stale closed `blockedBy` edge (1):**
  `#1086 ← #1084` (`#1084` closed `2026-11-10T21:11:14Z` via PR `#7763`,
  queued for P1.2 pruning).
- **Open native `blockedBy` missing `status/blocked` (4):**
  `#1105` (blocked by `#1104`), `#1811` (blocked by `#1095`, `#1096`),
  `#6068` (blocked by `#6067`), and `#14017` (blocked by `#1086`).
- **Cycle-safe prose-only edges not yet wired natively (8 same-repo + 1 Lab→ID):**
  - `#1080 → #1810` (or deduplicate `#1810` into `#1080`/`#1095–#1098`)
  - `#5030 → #5203` (egress design ratification gates measured egress budgets)
  - `#6073 → #6071`, `#6073 → #6074`, `#6073 → #6075`, `#6074 → #6075` (switch-racking ordering notes)
  - `#6077 → #1086`, `#6077 → #1087` (physical cluster interconnect precedes Talos bootstrap and Cozystack)
  - `#1086 → #10697` (Lab→ID cross-program seam for hosted-worlds basement deployment)
- **Cycle-inversion trap (DO NOT wire naively):**
  `#6073 ↔ #6067/#6068` (gated on Drew's owner ruling per P1.1 above).

### Closed reference summary

Key closed Lab and cross-referenced issues cited across this book so
chapters do not report them as active:

| Issue                                                           | Closed UTC   | Closing outcome                                                                                                                                                                                         |
| --------------------------------------------------------------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [#1084](https://github.com/developing-today/code/issues/1084)   | `2026-11-10` | Closed via PR `#7763` (`doc/network-topology.md`, online addressing/egress plan); physical NIC/switch work stays on `#1080`/`#1097`; stale closed edge still sits on `#1086`.                           |
| [#1094](https://github.com/developing-today/code/issues/1094)   | Closed       | Hardware inventory template / intake task completed.                                                                                                                                                    |
| [#1103](https://github.com/developing-today/code/issues/1103)   | Closed       | Circuit spec and electrician brief (`planning/roadmaps/basement-cluster-electrician-brief.md`).                                                                                                         |
| [#1108](https://github.com/developing-today/code/issues/1108)   | Closed       | Dashboard visualisation completed.                                                                                                                                                                      |
| [#1812](https://github.com/developing-today/code/issues/1812)   | Closed       | TALM per-node disk flow proven locally (containers).                                                                                                                                                    |
| [#1815](https://github.com/developing-today/code/issues/1815)   | `2026-11-24` | `Research: boats.dev` closed `COMPLETED`.                                                                                                                                                               |
| [#6072](https://github.com/developing-today/code/issues/6072)   | Closed       | GPU-capacity research closed (see Gap 10 framing note).                                                                                                                                                 |
| [#6076](https://github.com/developing-today/code/issues/6076)   | Closed       | Nix-built generic containers (`status:done`).                                                                                                                                                           |
| [#6078](https://github.com/developing-today/code/issues/6078)   | `2026-11-08` | SBC / Raspberry Pi perf-per-watt verdict (`already_solved` via comments `6691571266`, `6691880405`, `6719063761`; extracted into [Gaps and open questions](../plans/gaps-and-open-questions.md) Gap 8). |
| [#6455](https://github.com/developing-today/code/issues/6455)   | Closed       | First Cloudflare Tunnel (`lab.security.cab` on laptop `amd`, live since `2026-11-06`).                                                                                                                  |
| [#6554](https://github.com/developing-today/code/issues/6554)   | Closed       | Talos `save-secrets` atomic encrypt fix (PR `#8000`).                                                                                                                                                   |
| [#12236](https://github.com/developing-today/code/issues/12236) | `2026-11-29` | Fleet agent enrolment family issue closed `COMPLETED`.                                                                                                                                                  |
| [#13905](https://github.com/developing-today/code/issues/13905) | `2026-11-26` | Code Book + Lab Book programme tracker closed `COMPLETED`.                                                                                                                                              |

## Keeping this map current

Re-run the census before relying on this chapter: query each of
the seven membership labels above against open issues, take the
distinct set, and re-derive the tables. Issue numbers persist
across editions. When a Lab issue is filed, give it the
membership label that fits (`epic/lab-cluster` for programme
work, `app/lab-ops-hub` for the ops hub surface) so the next
census picks it up; an unlabelled Lab issue is invisible to
this map.

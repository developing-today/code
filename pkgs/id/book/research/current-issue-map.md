# Current ID issue map

This chapter is the single canonical live issue census and dependency map for the ID programme in `developing-today/code`, captured via read-only GitHub GraphQL at **2026-11-30T10:26:14Z**. It consolidates and replaces the retired November 23 duplicate ID issue map and delta chapters (removed in this pass). Historical November 23 routing assignments remain preserved in [Route each open issue to its next proof](roadmap-routing.md) alongside its SHA-256-pinned archival JSON (`evidence/issue-map.json`). [Download the complete record](evidence/current-issues.json).

## Membership census (`2026-11-30T10:26:14Z`)

The live strict 3-label ID union (`app/id` ∪ `epic/id-program` ∪ `epic/id-platform`) contains **122 open issues** (0 critical, 12 high, 74 normal, 36 low). Including the sole additional open `roadmap/id-program` tracker outside that 3-label union — [#12238](https://github.com/developing-today/code/issues/12238) (`plan: results first — priorities and order of work`) — gives **123 open issues** in total. Programme tracker [#13240](https://github.com/developing-today/code/issues/13240) now carries `epic/id-program` and is inside the 122 strict set.

| Metric | Nov 23 (`18:06Z` retired census) | `2026-11-30T03:16Z` review | **Live `2026-11-30T10:26:14Z`** | Verified delta (`03:16Z` → `10:26:14Z`) |
|---|---:|---:|---:|---|
| `app/id` open issues | 201 | 119 | **116** | `-3` |
| `epic/id-program` open issues | 182 | 96 | **93** | `-3` |
| `epic/id-platform` open issues | 35 | 22 | **22** | `0` |
| **Strict 3-label union** (`app/id` ∪ `epic/id-program` ∪ `epic/id-platform`) | **216** | **126** | **122** | `-5` closed (`#5534`, `#10253`, `#12818`, `#14774`, `#15146`), `+1` opened (`#17070`) |
| `roadmap/id-program` open issues | — | — | **6** (`+1` outside strict: `#12238`) | **123** combined open issues across 4-label union |
| Retired Nov 23 216-row set still OPEN / CLOSED | 216 / 0 | 71 / 145 (67.1%) | **70 / 146 (67.6%)** | `#5534` closed `COMPLETED` at `2026-11-30T05:17:34Z` |
| Live strict open issues absent from Nov 23 216-row set | 0 | 55 | **52** | `122 - 70 = 52` newly added open issues |
| Open→Open native `blockedBy` edges (strict 122) | 18 | 26 | **23** (0 cycles) | `-3` cleared (`#9084→#10194`, `#9084→#10253`, `#12818→#12821`) |
| Stale CLOSED `blockedBy` edges (strict 122) | — | 54 across 17 issues | **17 across 10 issues** | `-37` pruned live on GitHub (notably `#10267` `26 → 0`) |
| Silently unblocked (closed-only `blockedBy` + blocked label) | — | 2 (`#6276`, `#10279`) | **0** | Both `#6276` and `#10279` cleared live |
| Open native `blockedBy` without `status/blocked` label | — | 4 (`#2262`, `#6286`, `#6298`, `#6304`) | **0** | All 4 now carry `status/blocked` |
| `status/in-progress` issues with open native blockers | — | 0 | **0** | Clean |
| Blocked/waiting label without open native `blockedBy` | — | 16 | **14** | `#6276` and `#10279` cleared; remaining 14 audited below |
| Open strict issues on a CLOSED native `parent` | — | 19 | **18 across 9 closed parents** | `-1` (`#10253` closed; closed parent `#9130` cleared) |
| Queue/status label contradictions | — | 7 | **11** | Includes multi-queue `#15480` and `queue/queued` + `status/blocked` overlaps |
| Active open PRs touching ID | — | — | **7** (all draft) | PRs `#15798`, `#17053`, `#17056`, `#17086`, `#17095` merged; `#15794` closed unmerged |

**High-priority open strict issues (12):** [#176](https://github.com/developing-today/code/issues/176), [#557](https://github.com/developing-today/code/issues/557), [#3898](https://github.com/developing-today/code/issues/3898), [#6304](https://github.com/developing-today/code/issues/6304), [#6305](https://github.com/developing-today/code/issues/6305), [#10192](https://github.com/developing-today/code/issues/10192), [#10712](https://github.com/developing-today/code/issues/10712), [#12229](https://github.com/developing-today/code/issues/12229), [#12231](https://github.com/developing-today/code/issues/12231), [#13658](https://github.com/developing-today/code/issues/13658), [#13710](https://github.com/developing-today/code/issues/13710), [#13880](https://github.com/developing-today/code/issues/13880).

## Reconciliation against retired Nov 23 maps and live graph cleanups

Between the retired November 23 (`18:06Z`) 216-issue census and `2026-11-30T10:26:14Z`, **146 of 216 (67.6%)** previously open issues closed, **70 of 216** remain open, and **52** newly opened or newly labeled strict ID issues entered open scope (`70 + 52 = 122`), alongside [#12238](https://github.com/developing-today/code/issues/12238) (`roadmap/id-program`, total **123**).

Key state transitions and live GitHub graph cleanups verified at `2026-11-30T10:26:14Z`:

- **Cross-program `#9084` closed and properly attributed:** [#9084](https://github.com/developing-today/code/issues/9084) carries `app/pm-stack` and `epic/pm-stack` (NOT an ID label) and closed `COMPLETED` at `2026-11-30T05:13:03Z` after [PR #12811](https://github.com/developing-today/code/pull/12811) ratification and completion of `#12803–#12808`. Its closure cleared the cross-program open blocker on [#10194](https://github.com/developing-today/code/issues/10194); [#10253](https://github.com/developing-today/code/issues/10253) also closed `COMPLETED` at `2026-11-30T10:06:03Z`.
- **37 stale closed blockers pruned live on GitHub:** [#10267](https://github.com/developing-today/code/issues/10267) dropped from `26` stale closed `blockedBy` edges to **`0`** (leaving only its open blocker [#10192](https://github.com/developing-today/code/issues/10192)); [#10279](https://github.com/developing-today/code/issues/10279) (`3 → 0`), [#6276](https://github.com/developing-today/code/issues/6276) (`1 → 0`), [#12821](https://github.com/developing-today/code/issues/12821) (`2 → 0`), and [#10214](https://github.com/developing-today/code/issues/10214) (`1 → 0`) were also pruned live.
- **Silently unblocked and unlabeled-blocked queues cleared:** Both [#6276](https://github.com/developing-today/code/issues/6276) and [#10279](https://github.com/developing-today/code/issues/10279) had their stale blocked/waiting labels and closed blockers removed live (0 silently unblocked issues remain). All four previously unlabeled natively-blocked issues ([#2262](https://github.com/developing-today/code/issues/2262), [#6286](https://github.com/developing-today/code/issues/6286), [#6298](https://github.com/developing-today/code/issues/6298), [#6304](https://github.com/developing-today/code/issues/6304)) now carry `status/blocked`.
- **Recent 2026-11-30 closures & follow-on:** [#12818](https://github.com/developing-today/code/issues/12818) (shells v2 slice 2) closed via merged [PR #15798](https://github.com/developing-today/code/pull/15798), unblocking [#12821](https://github.com/developing-today/code/issues/12821); [#14774](https://github.com/developing-today/code/issues/14774) closed via merged [PR #17053](https://github.com/developing-today/code/pull/17053) (with E2E follow-on [#17070](https://github.com/developing-today/code/issues/17070) opened `05:24:06Z`); [#15146](https://github.com/developing-today/code/issues/15146) closed via merged [PR #17056](https://github.com/developing-today/code/pull/17056); [#5534](https://github.com/developing-today/code/issues/5534) closed `05:17:34Z`; [#10253](https://github.com/developing-today/code/issues/10253) closed `10:06:03Z`.
- **Major programme chains settled since Nov 23:** Scale measurement slices `#13083–#13087` are all closed (leaving [#13088](https://github.com/developing-today/code/issues/13088) and hub-ceiling trackers [#15056](https://github.com/developing-today/code/issues/15056) and [#16266](https://github.com/developing-today/code/issues/16266) open); hosted worlds v1 `#10693–#10696` and `#10698` are closed (leaving [#10697](https://github.com/developing-today/code/issues/10697) open); discovery `#10705–#10709` are closed (leaving [#10712](https://github.com/developing-today/code/issues/10712) open); jurisdiction `#3399–#3404` and `#2285` are closed (leaving [#5523](https://github.com/developing-today/code/issues/5523), [#5528](https://github.com/developing-today/code/issues/5528), [#3898](https://github.com/developing-today/code/issues/3898), [#3899](https://github.com/developing-today/code/issues/3899), and [#9935](https://github.com/developing-today/code/issues/9935) open); [#6377](https://github.com/developing-today/code/issues/6377), [#9082](https://github.com/developing-today/code/issues/9082), [#13918](https://github.com/developing-today/code/issues/13918), [#13332](https://github.com/developing-today/code/issues/13332), and [#17071](https://github.com/developing-today/code/issues/17071) are closed.

## Live dependency DAG (`2026-11-30T10:26:14Z`)

All **23** live open→open native GitHub `blockedBy` edges across the 122 strict open ID issues are verified acyclic (**0 cycles** by Kahn topological sort) and rendered as **solid arrows** (`-->`). Key prose-only prerequisites that are stated in issue text/comments but lack a native GitHub `blockedBy` edge are rendered as **dashed arrows** (`-.->`). External non-ID blockers (Lab cluster or sibling epics) are shaded separately.

```mermaid
flowchart LR
  classDef external fill:#eef2ff,stroke:#4f46e5,stroke-dasharray: 4 2
  classDef proseTarget fill:#fffbeb,stroke:#d97706,stroke-dasharray: 4 2

  subgraph scale["Scale Spine (depth 5, under #6312)"]
    N6281["#6281 Scale core topic"]
    N6304["#6304 Scale v1 design (high)"]
    N6305["#6305 Scale v2 growth policy (high)"]
    N6306["#6306 Scale v3 multi-node chaos"]
    N6307["#6307 Scale v4 public-server targets"]
    N13088["#13088 100x feasibility run"]:::proseTarget
    N6281 --> N6304 --> N6305 --> N6306 --> N6307
    N6304 -.-> N13088
  end

  subgraph saml["SAML IdP (depth 3, fan-out 2)"]
    N13793["#13793 SAML S1 core (PR #16943 draft)"]
    N13794["#13794 SAML S2 conformance"]
    N13795["#13795 SAML S3 first SP onboarding"]
    N13796["#13796 SAML S4 doors + rollover"]
    N13411["#13411 Doors ref (external)"]:::external
    N13414["#13414 Rollover ref (external)"]:::external
    N13793 --> N13794 --> N13795
    N13793 --> N13796
    N13411 -.-> N13796
    N13414 -.-> N13796
  end

  subgraph hosted["Hosted Worlds v2-v4 & v1 P5"]
    N6284["#6284 Hosted worlds v2 custody"]
    N6285["#6285 Hosted worlds v3 many nodes"]
    N6286["#6286 Hosted worlds v4 public ops"]
    N13744["#13744 Hosted worlds v2 Q2 restore drills"]
    N13748["#13748 Hosted worlds v2 Q4 lifecycle automation"]
    N1086["#1086 Lab cluster gate (external)"]:::external
    N10697["#10697 Hosted worlds v1 P5 basement pack"]:::proseTarget
    N6284 --> N6285 --> N6286
    N13744 --> N13748
    N1086 -.-> N10697
  end

  subgraph shells["More Shells v2-v4 & Android"]
    N6297["#6297 Shells v2 native + TUI"]
    N6298["#6298 Shells v3 hardware shell"]
    N6299["#6299 Shells v4 third-party shells"]
    N1831["#1831 Android PoC + input relay"]
    N795["#795 P3.7 real-network holepunch"]
    N794["#794 P7.5 real-network deployments"]
    N1826["#1826 P3.7 Android + VM NAT access"]
    N7938["#7938 Native Android client v1"]:::proseTarget
    N6297 --> N6298 --> N6299
    N1831 --> N795 --> N794
    N1831 --> N1826
    N1831 -.-> N7938
  end

  subgraph store["Store Hooks, Cluster & Partitioning"]
    N10192["#10192 Ordered lifecycle hooks (high)"]
    N10214["#10214 Durable outbox recovery"]
    N10267["#10267 Versioned exports + conformance"]
    N1087["#1087 Lab blocker (external)"]:::external
    N1088["#1088 Lab blocker (external)"]:::external
    N1092["#1092 Cluster first workload: ID app"]
    N3898["#3898 Partition-scoped world routing (high)"]
    N3899["#3899 World lifecycle + migration"]
    N9935["#9935 Partition-local world blobs"]:::proseTarget
    N10192 --> N10214
    N10192 --> N10267
    N1087 --> N1092
    N1088 --> N1092
    N3898 --> N3899
    N3898 -.-> N9935
  end

  subgraph pairs["Swarm, Grants, Spill v2 & Graph Apps"]
    N2261["#2261 Swarm chunk-range PoC (PRs #15735/#16409)"]
    N2262["#2262 Partial-holder re-serving"]
    N2294["#2294 Grant service"]
    N2295["#2295 Grant vesting reconciler"]
    N7572["#7572 Spill v2 phase 1 pool roster"]
    N7573["#7573 Spill v2 phase 2 read replicas"]
    N7574["#7574 Spill v2 phase 3 admission control"]:::proseTarget
    N14037["#14037 Core graph app"]
    N13880["#13880 ID apps on one graph epic (high)"]:::proseTarget
    N10054["#10054 Shared-worlds v3 step 6"]
    N10665["#10665 Host trust boundary v4 step 4"]:::proseTarget
    N2261 --> N2262
    N2294 --> N2295
    N7572 --> N7573
    N7572 -.-> N7574
    N7573 -.-> N7574
    N14037 -.-> N13880
    N10054 -.-> N10665
  end
```

### Native open→open edge summary (23 edges, 0 cycles)

| Chain | Native `blockedBy` edges (blocker → blocked) | Edge count |
|---|---|---:|
| Scale spine (under [#6312](https://github.com/developing-today/code/issues/6312)) | [#6281](https://github.com/developing-today/code/issues/6281) → [#6304](https://github.com/developing-today/code/issues/6304) → [#6305](https://github.com/developing-today/code/issues/6305) → [#6306](https://github.com/developing-today/code/issues/6306) → [#6307](https://github.com/developing-today/code/issues/6307) | 4 |
| SAML IdP (draft [PR #16943](https://github.com/developing-today/code/pull/16943) on `#13793`) | [#13793](https://github.com/developing-today/code/issues/13793) → [#13794](https://github.com/developing-today/code/issues/13794) → [#13795](https://github.com/developing-today/code/issues/13795); [#13793](https://github.com/developing-today/code/issues/13793) → [#13796](https://github.com/developing-today/code/issues/13796) | 3 |
| Android / real-network holepunch | [#1831](https://github.com/developing-today/code/issues/1831) → [#795](https://github.com/developing-today/code/issues/795) → [#794](https://github.com/developing-today/code/issues/794); [#1831](https://github.com/developing-today/code/issues/1831) → [#1826](https://github.com/developing-today/code/issues/1826) | 3 |
| Hosted worlds v2–v4 (under [#6312](https://github.com/developing-today/code/issues/6312)) | [#6284](https://github.com/developing-today/code/issues/6284) → [#6285](https://github.com/developing-today/code/issues/6285) → [#6286](https://github.com/developing-today/code/issues/6286) | 2 |
| More shells v2–v4 (under [#6312](https://github.com/developing-today/code/issues/6312)) | [#6297](https://github.com/developing-today/code/issues/6297) → [#6298](https://github.com/developing-today/code/issues/6298) → [#6299](https://github.com/developing-today/code/issues/6299) | 2 |
| Store lifecycle hooks (under closed [#9110](https://github.com/developing-today/code/issues/9110)) | [#10192](https://github.com/developing-today/code/issues/10192) → [#10214](https://github.com/developing-today/code/issues/10214); [#10192](https://github.com/developing-today/code/issues/10192) → [#10267](https://github.com/developing-today/code/issues/10267) | 2 |
| Cluster workload (external Lab blockers) | [#1087](https://github.com/developing-today/code/issues/1087) → [#1092](https://github.com/developing-today/code/issues/1092); [#1088](https://github.com/developing-today/code/issues/1088) → [#1092](https://github.com/developing-today/code/issues/1092) | 2 |
| Five pair chains | [#2261](https://github.com/developing-today/code/issues/2261) → [#2262](https://github.com/developing-today/code/issues/2262); [#2294](https://github.com/developing-today/code/issues/2294) → [#2295](https://github.com/developing-today/code/issues/2295); [#3898](https://github.com/developing-today/code/issues/3898) → [#3899](https://github.com/developing-today/code/issues/3899); [#7572](https://github.com/developing-today/code/issues/7572) → [#7573](https://github.com/developing-today/code/issues/7573); [#13744](https://github.com/developing-today/code/issues/13744) → [#13748](https://github.com/developing-today/code/issues/13748) | 5 |

## Remaining live graph hygiene defects (remediation queued in `PR-09`)

This map documents live GitHub tracker state faithfully without mutating GitHub. The following hygiene defects remain live at `2026-11-30T10:26:14Z` and are targeted by the repo-wide graph-hygiene toolkit (`PR-09`):

1. **Stale CLOSED `blockedBy` edges (17 edges across 10 open issues):** [#10054](https://github.com/developing-today/code/issues/10054) (`#10050–#10053`, 4), [#10194](https://github.com/developing-today/code/issues/10194) (`#9116`, `#9141`, `#10178`, 3), [#5964](https://github.com/developing-today/code/issues/5964) (`#5995`, `#5996`, 2), [#12819](https://github.com/developing-today/code/issues/12819) (`#10928`, `#12817`, 2), [#6284](https://github.com/developing-today/code/issues/6284) (`#10695`, 1), [#10175](https://github.com/developing-today/code/issues/10175) (`#10160`, 1), [#10185](https://github.com/developing-today/code/issues/10185) (`#10160`, 1), [#10192](https://github.com/developing-today/code/issues/10192) (`#16964`, 1), [#10235](https://github.com/developing-today/code/issues/10235) (`#10221`, 1), [#15538](https://github.com/developing-today/code/issues/15538) (`#15483`, 1).
2. **Open issues on CLOSED native parents (18 open issues across 9 closed parents):** [#9110](https://github.com/developing-today/code/issues/9110) (5: `#10175`, `#10192`, `#10214`, `#10215`, `#10267`), [#2056](https://github.com/developing-today/code/issues/2056) (4: `#5536`, `#6312`, `#9106`, `#12462`), [#9080](https://github.com/developing-today/code/issues/9080) (2: `#15480`, `#15538`), [#9126](https://github.com/developing-today/code/issues/9126) (2: `#10235`, `#10236`), [#6302](https://github.com/developing-today/code/issues/6302) (`#10054`), [#6303](https://github.com/developing-today/code/issues/6303) (`#10665`), [#9112](https://github.com/developing-today/code/issues/9112) (`#10284`), [#9147](https://github.com/developing-today/code/issues/9147) (`#10185`), [#9148](https://github.com/developing-today/code/issues/9148) (`#10279`).
3. **Blocked or waiting label WITHOUT an open native `blockedBy` edge (14 issues):** 4 missing prose→native edges ([#7574](https://github.com/developing-today/code/issues/7574) ← `#7572/#7573`, [#9109](https://github.com/developing-today/code/issues/9109) ← `#9135/#10187/#10212`, [#9935](https://github.com/developing-today/code/issues/9935) ← `#3898`, [#13880](https://github.com/developing-today/code/issues/13880) ← `#14037`); 2 stale blocked labels ([#2292](https://github.com/developing-today/code/issues/2292) deferred with `#2064/#2043` closed, [#7612](https://github.com/developing-today/code/issues/7612) `decision:v1` settled); 8 external, hardware, or venue gates ([#194](https://github.com/developing-today/code/issues/194), [#5893](https://github.com/developing-today/code/issues/5893), [#7572](https://github.com/developing-today/code/issues/7572), [#13632](https://github.com/developing-today/code/issues/13632), [#13643](https://github.com/developing-today/code/issues/13643), [#13646](https://github.com/developing-today/code/issues/13646), [#13647](https://github.com/developing-today/code/issues/13647), [#15112](https://github.com/developing-today/code/issues/15112)).
4. **Queue/status contradictions (11 issues):** [#1092](https://github.com/developing-today/code/issues/1092) (`queue/blocked` + `status/triaged`), [#2262](https://github.com/developing-today/code/issues/2262) (`queue/queued` + `status/blocked`), [#6286](https://github.com/developing-today/code/issues/6286) (`queue/queued` + `status/blocked`), [#6298](https://github.com/developing-today/code/issues/6298) (`queue/parked` + `status/blocked`), [#6304](https://github.com/developing-today/code/issues/6304) (`queue/queued` + `status/blocked, status:in-review`), [#6305](https://github.com/developing-today/code/issues/6305) & [#6307](https://github.com/developing-today/code/issues/6307) (`queue/blocked` + `status/triaged`), [#13795](https://github.com/developing-today/code/issues/13795) (`queue/queued` + `status/blocked`), [#14918](https://github.com/developing-today/code/issues/14918) (`queue/parked` + `status/in-progress`), [#15112](https://github.com/developing-today/code/issues/15112) (`queue/blocked` + `status/in-review`), and [#15480](https://github.com/developing-today/code/issues/15480) (multi-queue `queue/parked` + `queue/queued`).
5. **Additional prose-only missing native edges (non-blocked-labeled):** [#1831](https://github.com/developing-today/code/issues/1831) → [#7938](https://github.com/developing-today/code/issues/7938), [#10054](https://github.com/developing-today/code/issues/10054) → [#10665](https://github.com/developing-today/code/issues/10665), [#6304](https://github.com/developing-today/code/issues/6304) → [#13088](https://github.com/developing-today/code/issues/13088), `#13411/#13414` → [#13796](https://github.com/developing-today/code/issues/13796), [#1086](https://github.com/developing-today/code/issues/1086) (Lab) → [#10697](https://github.com/developing-today/code/issues/10697).

## Active open PRs touching ID (`2026-11-30T10:26:14Z`)

All **7** currently open pull requests touching ID (out of 16 open repo-wide) are draft PRs:

| PR | State | Target issue(s) | Unblocks | Title |
|---|---|---|---|---|
| [PR #12348](https://github.com/developing-today/code/pull/12348) | OPEN (draft) | [#2723](https://github.com/developing-today/code/issues/2723) | - | fix(id): void adverse pending-hold grants (#2723) |
| [PR #12496](https://github.com/developing-today/code/pull/12496) | OPEN (draft) | [#557](https://github.com/developing-today/code/issues/557) | - | id(world): shared sync epochs for journal appends (#557) — DRAFT, negative result, do not merge |
| [PR #14826](https://github.com/developing-today/code/pull/14826) | OPEN (draft) | stale ([#14665](https://github.com/developing-today/code/issues/14665) closed) | - | fix(id): repair main full-tier Nix check roots |
| [PR #15004](https://github.com/developing-today/code/pull/15004) | OPEN (draft) | [#14050](https://github.com/developing-today/code/issues/14050) | - | feat(id-web): render remembered capability grants |
| [PR #15735](https://github.com/developing-today/code/pull/15735) | OPEN (draft) | [#2261](https://github.com/developing-today/code/issues/2261) | [#2262](https://github.com/developing-today/code/issues/2262) | Clarify #2261 swarm PoC transport boundary |
| [PR #16409](https://github.com/developing-today/code/pull/16409) | OPEN (draft) | [#2261](https://github.com/developing-today/code/issues/2261) | [#2262](https://github.com/developing-today/code/issues/2262) | PoC #2261 (oc-code-06 slice): scheduler fetch driver + live two-holder loopback |
| [PR #16943](https://github.com/developing-today/code/pull/16943) | OPEN (draft) | [#13793](https://github.com/developing-today/code/issues/13793) | [#13794](https://github.com/developing-today/code/issues/13794), [#13795](https://github.com/developing-today/code/issues/13795), [#13796](https://github.com/developing-today/code/issues/13796) | feat(idp): add SAML SP-initiated SSO flow |

## Complete live open issue inventory (122 strict + `#12238` = 123 open issues)

Membership tokens: `app/id`, `prog` = `epic/id-program`, `plat` = `epic/id-platform`, `rm` = `roadmap/id-program`. Parent state: `(O)` = open native parent, `(C)` = closed native parent (reparenting queued in `PR-09`). `Nov 23?` indicates whether the issue was present in the retired 216-row November 23 census.

| Issue | Title | Priority | Status / Queue | Membership | Open Blockers | Closed Blockers | Open Blocking | Parent | Nov 23? | Open PRs |
|---|---|---|---|---|---|---:|---|---|---:|---|
| [#176](https://github.com/developing-today/code/issues/176) | Nix Playwright E2E suite fails after vendoring dependencies | high | status/parked, status/triaged, queue/parked | app/id | - | 0 | - | - | N | - |
| [#194](https://github.com/developing-today/code/issues/194) | Seitan V2 (P6.1): check the Keybase server side, old-style invites, and a real accept before P6.3 | normal | status/blocked, queue/blocked | app/id,prog | - | 0 | - | - | Y | - |
| [#557](https://github.com/developing-today/code/issues/557) | id(world): F12.12 many worlds per node: 1,000 idle / 100 active with a per-world memory budget | high | status:in-review, queue/queued | app/id,prog | - | 0 | - | - | Y | [PR #12496](https://github.com/developing-today/code/pull/12496) (draft) |
| [#794](https://github.com/developing-today/code/issues/794) | id phase-7: P7.5 deployments and real-network tests are owner-blocked with no tracking issue | low | status/blocked, queue/blocked | app/id,prog | [#795](https://github.com/developing-today/code/issues/795) | 0 | - | - | Y | - |
| [#795](https://github.com/developing-today/code/issues/795) | id phase-3: P3.7 real-network holepunch and n0 QAD results — phone leg via #1831 + labelled VM emulation | low | status/blocked, queue/blocked | app/id,prog | [#1831](https://github.com/developing-today/code/issues/1831) | 0 | [#794](https://github.com/developing-today/code/issues/794) | - | Y | - |
| [#1071](https://github.com/developing-today/code/issues/1071) | id: idea — native TUI client (ratatui) on the shell contract | low | status/idea-tracked, status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#1072](https://github.com/developing-today/code/issues/1072) | id: idea — native GUI client | low | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#1092](https://github.com/developing-today/code/issues/1092) | epic(cluster): first workload - the ID app | normal | status/blocked, status/triaged, queue/blocked | app/id | [#1087](https://github.com/developing-today/code/issues/1087), [#1088](https://github.com/developing-today/code/issues/1088) | 0 | - | - | Y | - |
| [#1826](https://github.com/developing-today/code/issues/1826) | P3.7 test access: #1831 Android phone peer + laptop VM NAT emulation | normal | status/blocked, queue/blocked | app/id,prog | [#1831](https://github.com/developing-today/code/issues/1831) | 0 | - | - | Y | - |
| [#1831](https://github.com/developing-today/code/issues/1831) | Proof-of-concept Android app + input interface extension (touch, mouse, hover) for relaying into live apps | normal | queue/queued | app/id,prog | - | 0 | [#795](https://github.com/developing-today/code/issues/795), [#1826](https://github.com/developing-today/code/issues/1826) | - | Y | - |
| [#2091](https://github.com/developing-today/code/issues/2091) | id: delete requests, server delete policies, federated delete replication (code#185 decision) | normal | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#2261](https://github.com/developing-today/code/issues/2261) | id: PoC — multi-provider chunk-range retrieval in the get path (swarm scheduler over iroh-blobs) | normal | status/in-progress | app/id,prog | - | 0 | [#2262](https://github.com/developing-today/code/issues/2262) | - | Y | [PR #15735](https://github.com/developing-today/code/pull/15735) (draft), [PR #16409](https://github.com/developing-today/code/pull/16409) (draft) |
| [#2262](https://github.com/developing-today/code/issues/2262) | id: partial-holder re-serving while downloading, under LIST 8 serving budgets | normal | status/blocked, status/needs-triage, queue/queued | app/id,prog | [#2261](https://github.com/developing-today/code/issues/2261) | 0 | - | - | Y | - |
| [#2263](https://github.com/developing-today/code/issues/2263) | id: investigate global (Mainline DHT) content discovery for public worlds | low | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#2292](https://github.com/developing-today/code/issues/2292) | id: build: TigerBeetle cluster provisioning — RTT mesh gate, 6-replica format, dead-replica runbook + rehearsal | normal | status/deferred, queue/blocked | app/id,prog | - | 0 | - | - | Y | - |
| [#2294](https://github.com/developing-today/code/issues/2294) | id: build: grant service — pending-transfer grants (register/vest/void) with control-plane grant records | normal | - | app/id,prog | - | 0 | [#2295](https://github.com/developing-today/code/issues/2295) | - | Y | - |
| [#2295](https://github.com/developing-today/code/issues/2295) | id: build: grant vesting reconciler and control-plane↔ledger drift alarm | normal | status/blocked, queue/blocked | app/id,prog | [#2294](https://github.com/developing-today/code/issues/2294) | 0 | - | - | Y | - |
| [#2723](https://github.com/developing-today/code/issues/2723) | id: implement grant lifecycle per #2254 spec — registry, pending holds, attestations, clawback/debt, revocation policy | normal | status/parked, queue/parked | app/id,prog | - | 0 | - | - | Y | [PR #12348](https://github.com/developing-today/code/pull/12348) (draft) |
| [#2803](https://github.com/developing-today/code/issues/2803) | id: implement: pkgs/id currency client API — the §7 app-facing function surface from #2041 (gated on #2251 spec) | normal | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#3898](https://github.com/developing-today/code/issues/3898) | id: partition-scoped world routing, names, and admission (from #3397 Phase 2) | high | status/in-progress | app/id,prog | - | 0 | [#3899](https://github.com/developing-today/code/issues/3899) | - | Y | - |
| [#3899](https://github.com/developing-today/code/issues/3899) | id: world lifecycle and migration — tombstone, verified export/import as new world (from #3397 Phase 4) | normal | status/blocked, queue/blocked | app/id,prog | [#3898](https://github.com/developing-today/code/issues/3898) | 0 | - | - | Y | - |
| [#5523](https://github.com/developing-today/code/issues/5523) | id: implement Jurisdiction-aware per-user hosted stores (design #2283) | normal | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#5528](https://github.com/developing-today/code/issues/5528) | id: implement Jurisdiction-partitioned hosted worlds and world blobs (design #3397) | normal | status/in-progress | app/id,prog | - | 0 | - | - | Y | - |
| [#5536](https://github.com/developing-today/code/issues/5536) | id: implement ID conversion engine - linked transfer pairs and rate authorisation (design #2063) | normal | status/in-progress | app/id,prog,plat | - | 0 | - | [#2056](https://github.com/developing-today/code/issues/2056) (C) | Y | - |
| [#5674](https://github.com/developing-today/code/issues/5674) | id: design: Wire format & transport adapters — postcard schema, non-UDP carriers, relays/proxies | normal | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#5678](https://github.com/developing-today/code/issues/5678) | id: design: Knowledge layer feature program — competitor feature matrix, import/export, read-authority | normal | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#5685](https://github.com/developing-today/code/issues/5685) | design(id): DoS suite & performance benchmark programme — adversarial CI coverage and per-interface regression gates | normal | status/triaged | app/id,prog | - | 0 | - | - | Y | - |
| [#5753](https://github.com/developing-today/code/issues/5753) | id: research/design: fork a Rust KDL stack for ID — universal + multiple annotations, upstream archaeology, fork-base selection (extends #5688) | normal | status/in-progress, queue/queued | app/id,prog | - | 0 | - | - | Y | - |
| [#5783](https://github.com/developing-today/code/issues/5783) | id: design: ESP32 hardware platform line — boards, provisioning, firmware lifecycle, OTA, power | low | status/triaged, queue/parked | app/id,prog | - | 0 | - | - | Y | - |
| [#5893](https://github.com/developing-today/code/issues/5893) | id: design: CI tiering for adversarial & benchmark suites (from #5685) | normal | status/blocked, queue/blocked | app/id,prog | - | 0 | - | - | Y | - |
| [#5955](https://github.com/developing-today/code/issues/5955) | id: design program: worlds — advanced Roc libraries, capabilities, permissions, dynamic user functions, licensing (2026-11-04 brief) | normal | status/triaged, queue/queued | app/id,prog | - | 0 | - | - | Y | - |
| [#5964](https://github.com/developing-today/code/issues/5964) | id: design: dynamic user functions — server-compiled DLLs, hot-swap into running worlds without world recompile | normal | status/triaged | app/id,prog | - | 2 | - | - | Y | - |
| [#6276](https://github.com/developing-today/code/issues/6276) | id(phase-14): Hosted worlds & always-on hosting — core topic (research + design) | normal | queue/queued | app/id,prog,plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6277](https://github.com/developing-today/code/issues/6277) | id(phase-14): Discovery, registry & federation — core topic (research + design) | normal | status/triaged | app/id,prog,plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6279](https://github.com/developing-today/code/issues/6279) | id(phase-14): More shells (mobile, native, hardware) — core topic (research + design) | low | status/needs-triage | app/id,prog,plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6280](https://github.com/developing-today/code/issues/6280) | id(phase-14): Agents in worlds (MCP bridge) — core topic (research + design) | normal | status/parked, status/triaged, queue/parked | app/id,prog,plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6281](https://github.com/developing-today/code/issues/6281) | id(phase-14): Scale & performance hardening — core topic (research + design) | low | status/needs-triage | app/id,prog,plat | - | 0 | [#6304](https://github.com/developing-today/code/issues/6304) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6282](https://github.com/developing-today/code/issues/6282) | id(phase-14): Creator tooling & insight — core topic (research + design) | low | status/needs-triage | app/id,prog,plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6284](https://github.com/developing-today/code/issues/6284) | id(phase-14): Hosted worlds & always-on hosting — v2 — outline: custody & lifecycle | low | status/needs-triage | app/id,prog,plat | - | 1 | [#6285](https://github.com/developing-today/code/issues/6285) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6285](https://github.com/developing-today/code/issues/6285) | id(phase-14): Hosted worlds & always-on hosting — v3 — outline: many nodes | low | status/blocked, status/waiting-dependency, queue/blocked | app/id,prog,plat | [#6284](https://github.com/developing-today/code/issues/6284) | 0 | [#6286](https://github.com/developing-today/code/issues/6286) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6286](https://github.com/developing-today/code/issues/6286) | id(phase-14): Hosted worlds & always-on hosting — v4 — outline: public-server operation | low | status/blocked, queue/queued | app/id,prog,plat | [#6285](https://github.com/developing-today/code/issues/6285) | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6297](https://github.com/developing-today/code/issues/6297) | id(phase-14): More shells (mobile, native, hardware) — v2 — outline: native & TUI completion | low | status:in-review | app/id,prog,plat | - | 0 | [#6298](https://github.com/developing-today/code/issues/6298) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6298](https://github.com/developing-today/code/issues/6298) | id(phase-14): More shells (mobile, native, hardware) — v3 — outline: hardware shell | low | status/blocked, status/parked, queue/parked | app/id,prog,plat | [#6297](https://github.com/developing-today/code/issues/6297) | 0 | [#6299](https://github.com/developing-today/code/issues/6299) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6299](https://github.com/developing-today/code/issues/6299) | id(phase-14): More shells (mobile, native, hardware) — v4 — outline: third-party shells | low | status/blocked, status/waiting-dependency, queue/blocked | app/id,prog,plat | [#6298](https://github.com/developing-today/code/issues/6298) | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6304](https://github.com/developing-today/code/issues/6304) | id(phase-14): Scale & performance hardening — v1 — first-iteration design | high | status/blocked, status:in-review, queue/queued | app/id,prog,plat | [#6281](https://github.com/developing-today/code/issues/6281) | 0 | [#6305](https://github.com/developing-today/code/issues/6305) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6305](https://github.com/developing-today/code/issues/6305) | id(phase-14): Scale & performance hardening — v2 — outline: growth policy | high | status/blocked, status/triaged, status/waiting-dependency, queue/blocked | app/id,prog,plat | [#6304](https://github.com/developing-today/code/issues/6304) | 0 | [#6306](https://github.com/developing-today/code/issues/6306) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6306](https://github.com/developing-today/code/issues/6306) | id(phase-14): Scale & performance hardening — v3 — outline: multi-node chaos | low | status/blocked, status/waiting-dependency, queue/blocked | app/id,prog,plat | [#6305](https://github.com/developing-today/code/issues/6305) | 0 | [#6307](https://github.com/developing-today/code/issues/6307) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6307](https://github.com/developing-today/code/issues/6307) | id(phase-14): Scale & performance hardening — v4 — outline: public-server targets | low | status/blocked, status/triaged, status/waiting-dependency, queue/blocked | app/id,prog,plat | [#6306](https://github.com/developing-today/code/issues/6306) | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - |
| [#6312](https://github.com/developing-today/code/issues/6312) | id: Phase 14 — hosted, federated, local-first (plan of record) | normal | status:to-do | app/id,plat | - | 0 | - | [#2056](https://github.com/developing-today/code/issues/2056) (C) | Y | - |
| [#6381](https://github.com/developing-today/code/issues/6381) | [Innovation] AI-Powered File Management Integration | low | status/parked, queue/parked | prog | - | 0 | - | - | Y | - |
| [#6513](https://github.com/developing-today/code/issues/6513) | id: implement Notion importer per #6436 design | normal | status/needs-triage | app/id,prog | - | 0 | - | - | Y | - |
| [#7572](https://github.com/developing-today/code/issues/7572) | id: spill v2 phase 1 — pool roster, reader-then-holder eligibility, automatic lease failover (#5787) | low | status/blocked | app/id,prog | - | 0 | [#7573](https://github.com/developing-today/code/issues/7573) | - | Y | - |
| [#7573](https://github.com/developing-today/code/issues/7573) | id: spill v2 phase 2 — read replicas with position-watermark staleness contract (#5787) | low | status/blocked, status/waiting-dependency, queue/blocked | app/id,prog | [#7572](https://github.com/developing-today/code/issues/7572) | 0 | - | - | Y | - |
| [#7574](https://github.com/developing-today/code/issues/7574) | id: spill v2 phase 3 — multi-world spill admission control and fairness budgets (#5787) | low | status/parked, status/waiting-dependency | app/id,prog | - | 0 | - | - | Y | - |
| [#7612](https://github.com/developing-today/code/issues/7612) | id: implement native graph navigation API v1 (per #5831 decision record) | normal | status/blocked, queue/blocked | app/id,prog | - | 0 | - | - | Y | - |
| [#7849](https://github.com/developing-today/code/issues/7849) | id: implement thread resolution & change proposals (per #5874 decision record) | low | status/needs-triage | app/id,prog | - | 0 | - | - | Y | - |
| [#7938](https://github.com/developing-today/code/issues/7938) | id: implement: native Android client v1 — slices from the #5780 design | normal | status/in-progress | app/id,prog | - | 0 | - | - | Y | - |
| [#7944](https://github.com/developing-today/code/issues/7944) | id: implement the #5905 provider security model — admission verification and ceiling-composition audit | normal | status/parked, queue/parked | app/id,prog | - | 0 | - | - | Y | - |
| [#8282](https://github.com/developing-today/code/issues/8282) | id: implement template-world snapshot export/import (from #6278) | normal | status:in-review, queue/parked | app/id,prog | - | 0 | - | - | Y | - |
| [#8546](https://github.com/developing-today/code/issues/8546) | id: implement program update channels + update flow into worlds (from #6293) | normal | status/in-progress | app/id,prog | - | 0 | - | - | Y | - |
| [#9106](https://github.com/developing-today/code/issues/9106) | epic: ID/Atlas extensible primitives, federation, namespaces — major design iteration (2026-11-12 directive) | normal | status:to-do | app/id,prog | - | 0 | - | [#2056](https://github.com/developing-today/code/issues/2056) (C) | Y | - |
| [#9109](https://github.com/developing-today/code/issues/9109) | epic(atlas): Part C — Atlas-facing: storage economics, benchmarks, ID search, recommendations | normal | status/blocked | app/id | - | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - |
| [#9111](https://github.com/developing-today/code/issues/9111) | design(id): modes & configuration surface — modes, link kinds, storages, tiering as config | normal | status:in-review | app/id,prog | - | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | Y | - |
| [#9935](https://github.com/developing-today/code/issues/9935) | id: partition-local world blobs — per-jurisdiction R2 binding, world-reference indexing, local dedup + safe GC (design #3397 Phase 3, #5528 split) | normal | queue/blocked | app/id,prog | - | 0 | - | - | Y | - |
| [#10054](https://github.com/developing-today/code/issues/10054) | id(phase-14) v3 step 6: shared-worlds conformance + spike run (#6302) | normal | queue/queued | app/id,prog | - | 4 | - | [#6302](https://github.com/developing-today/code/issues/6302) (C) | Y | - |
| [#10070](https://github.com/developing-today/code/issues/10070) | id(currency): production currencies v1 — remainder after the graph-native fold (#5522 successor) | normal | status:in-review | app/id | - | 0 | - | - | N | - |
| [#10175](https://github.com/developing-today/code/issues/10175) | Add Postgres capability profile without core changes | low | status/parked, queue/parked | app/id,prog | - | 1 | - | [#9110](https://github.com/developing-today/code/issues/9110) (C) | N | - |
| [#10185](https://github.com/developing-today/code/issues/10185) | Evidence-based ratings and explicit way reputation affects prioritization/class changes | low | status/triaged | app/id,prog | - | 1 | - | [#9147](https://github.com/developing-today/code/issues/9147) (C) | N | - |
| [#10192](https://github.com/developing-today/code/issues/10192) | Implement ordered lifecycle hooks and fixed acceptance gate | high | queue/queued | app/id,prog | - | 1 | [#10214](https://github.com/developing-today/code/issues/10214), [#10267](https://github.com/developing-today/code/issues/10267) | [#9110](https://github.com/developing-today/code/issues/9110) (C) | N | - |
| [#10194](https://github.com/developing-today/code/issues/10194) | Model peer, link, storage, tier, and namespace planes independently | normal | - | app/id,prog | - | 3 | - | [#9111](https://github.com/developing-today/code/issues/9111) (O) | N | - |
| [#10214](https://github.com/developing-today/code/issues/10214) | Add durable outbox recovery and at-least-once hook delivery | normal | status/blocked, queue/blocked | app/id,prog | [#10192](https://github.com/developing-today/code/issues/10192) | 0 | - | [#9110](https://github.com/developing-today/code/issues/9110) (C) | N | - |
| [#10215](https://github.com/developing-today/code/issues/10215) | Prototype additive NATS stream adapter | low | queue/queued | app/id,prog | - | 0 | - | [#9110](https://github.com/developing-today/code/issues/9110) (C) | N | - |
| [#10235](https://github.com/developing-today/code/issues/10235) | Bounded graph viewer over query pages | low | status/in-progress | app/id,prog | - | 1 | - | [#9126](https://github.com/developing-today/code/issues/9126) (C) | N | - |
| [#10236](https://github.com/developing-today/code/issues/10236) | Evaluate query-language options without selecting one by default | low | status/in-progress, queue/queued | app/id,prog | - | 0 | - | [#9126](https://github.com/developing-today/code/issues/9126) (C) | N | - |
| [#10267](https://github.com/developing-today/code/issues/10267) | Wire versioned public module exports and verify Rust/TypeScript conformance | normal | status/blocked, status:to-do, queue/blocked | app/id,prog | [#10192](https://github.com/developing-today/code/issues/10192) | 0 | - | [#9110](https://github.com/developing-today/code/issues/9110) (C) | N | - |
| [#10279](https://github.com/developing-today/code/issues/10279) | Federated-search tampering threat model: omission/injection/reordering/staleness and completeness claims | normal | - | app/id,prog | - | 0 | - | [#9148](https://github.com/developing-today/code/issues/9148) (C) | N | - |
| [#10284](https://github.com/developing-today/code/issues/10284) | Refine ID/Atlas sequencing as component designs land | normal | queue/queued | app/id,prog | - | 0 | - | [#9112](https://github.com/developing-today/code/issues/9112) (C) | N | - |
| [#10665](https://github.com/developing-today/code/issues/10665) | id(phase-14 v4 step 4): host trust boundary + operator surface spike (listed, hired, drained mid-work) | normal | status/needs-triage | app/id,prog | - | 0 | - | [#6303](https://github.com/developing-today/code/issues/6303) (C) | N | - |
| [#10697](https://github.com/developing-today/code/issues/10697) | id(phase-14): hosted worlds v1 P5 — basement-cluster deployment pack | normal | - | app/id,plat | - | 0 | - | - | Y | - |
| [#10712](https://github.com/developing-today/code/issues/10712) | id(phase-14): Discovery, registry & federation — v2 — design: the public registry endpoint | high | status/triaged | app/id,prog,plat | - | 0 | - | - | Y | - |
| [#12229](https://github.com/developing-today/code/issues/12229) | id: test pkgs/id changes before they merge (batched gate) | high | status/needs-review | app/id,prog | - | 0 | - | - | Y | - |
| [#12231](https://github.com/developing-today/code/issues/12231) | id: Phase 12 exit audit and the id/v0.12.0 tag | high | status/needs-review | app/id,prog | - | 0 | - | - | Y | - |
| [#12238](https://github.com/developing-today/code/issues/12238) | plan: results first — priorities and order of work (2026-11-21) | normal | - | rm | - | 0 | - | - | N | - |
| [#12462](https://github.com/developing-today/code/issues/12462) | epic(id): maintenance | low | status/in-progress | app/id | - | 0 | - | [#2056](https://github.com/developing-today/code/issues/2056) (C) | Y | - |
| [#12640](https://github.com/developing-today/code/issues/12640) | id: implement runtime feature-object library attachment (v-next, per #6003 design note) | normal | status/needs-triage | prog | - | 0 | - | [#5955](https://github.com/developing-today/code/issues/5955) (O) | N | - |
| [#12819](https://github.com/developing-today/code/issues/12819) | id(phase-14): shells v2 slice 3 — native GA packaging, distribution, and release gate (#6297) | normal | status/needs-triage | prog | - | 2 | - | [#6297](https://github.com/developing-today/code/issues/6297) (O) | N | - |
| [#12821](https://github.com/developing-today/code/issues/12821) | id(phase-14): shells v2 slice 5 — conformance suite extension to the v2 shells (#6297) | normal | status/needs-triage | prog | - | 0 | - | [#6297](https://github.com/developing-today/code/issues/6297) (O) | N | - |
| [#12921](https://github.com/developing-today/code/issues/12921) | id: implement capability-change notices — client baseline store, connect-stage comparison, notice surface (#5959 design) | normal | status:in-review | app/id,prog | - | 0 | - | - | Y | - |
| [#13088](https://github.com/developing-today/code/issues/13088) | id(phase-14): 100x feasibility run — find and record the wall | normal | status/needs-triage | app/id,prog | - | 0 | - | - | Y | - |
| [#13096](https://github.com/developing-today/code/issues/13096) | impl(id): board view builder — topic/comment tree projection (per #9128 design) | normal | status:in-review, queue/parked | prog | - | 0 | - | - | N | - |
| [#13240](https://github.com/developing-today/code/issues/13240) | ID program — full investigation, design completion & build-out (program tracking) | low | status:in-review | prog | - | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - |
| [#13583](https://github.com/developing-today/code/issues/13583) | id/atlas: define and verify visibility of derived graph and search results per reader profile | low | status:in-review | app/id | - | 0 | - | - | N | - |
| [#13632](https://github.com/developing-today/code/issues/13632) | id: embedded presenter slice 1 — round-panel hello-world presenter (GC9A01 + CST816S, bridge-fed glance card, touch back-channel) | low | status/blocked | app/id,prog,rm | - | 0 | - | - | N | - |
| [#13643](https://github.com/developing-today/code/issues/13643) | id: embedded presenter slice (Tanmatsu class A) — world presenter as an AppFS app on ESP32-P4 | normal | status/blocked | app/id,prog,rm | - | 0 | - | - | N | - |
| [#13646](https://github.com/developing-today/code/issues/13646) | id: embedded presenter slice — e-paper presenter (M5Paper class): refresh discipline and ambient-first cards on monochrome e-paper | low | status/blocked | app/id,prog,rm | - | 0 | - | - | N | - |
| [#13647](https://github.com/developing-today/code/issues/13647) | id: embedded presenter slice — rotary-knob input: the knob as a carrier for the touch verb vocabulary (S3-Knob-Touch-LCD-1.8 / P4-Knob-Touch-AMOLED-1.75) | low | status/blocked | app/id,prog,rm | - | 0 | - | - | N | - |
| [#13658](https://github.com/developing-today/code/issues/13658) | story: our own OIDC/SAML/SSO identity provider | high | status/in-progress | app/id,prog,rm | - | 0 | - | - | N | - |
| [#13710](https://github.com/developing-today/code/issues/13710) | impl(id): keyless-custody login — OIDC account-pointer binding and OPAQUE password login over a client-held ID key | high | status/in-progress, status:in-review | app/id | - | 0 | - | - | N | - |
| [#13744](https://github.com/developing-today/code/issues/13744) | id(phase-14): hosted worlds v2 Q2 — restore drills + drill record | low | status/in-progress | app/id,plat | - | 0 | [#13748](https://github.com/developing-today/code/issues/13748) | - | N | - |
| [#13748](https://github.com/developing-today/code/issues/13748) | id(phase-14): hosted worlds v2 Q4 — lifecycle automation + per-world limits | low | status/blocked, queue/blocked | app/id,plat | [#13744](https://github.com/developing-today/code/issues/13744) | 0 | - | - | N | - |
| [#13787](https://github.com/developing-today/code/issues/13787) | id: AT Protocol read compatibility — DID resolution + repo/record ingestion (consider) | normal | status/in-progress | app/id | - | 0 | - | - | N | - |
| [#13793](https://github.com/developing-today/code/issues/13793) | SAML S1 — core: samael module, signed metadata + Web Browser SSO on the minimal IdP | normal | status/parked | app/id | - | 0 | [#13794](https://github.com/developing-today/code/issues/13794), [#13796](https://github.com/developing-today/code/issues/13796) | - | N | [PR #16943](https://github.com/developing-today/code/pull/16943) (draft) |
| [#13794](https://github.com/developing-today/code/issues/13794) | SAML S2 — conformance: SAMLtest.id validation for the minimal IdP | normal | status/blocked | app/id | [#13793](https://github.com/developing-today/code/issues/13793) | 0 | [#13795](https://github.com/developing-today/code/issues/13795) | - | N | - |
| [#13795](https://github.com/developing-today/code/issues/13795) | SAML S3 — first real SP onboarding (blocked: consumer to be named) | normal | status/blocked, queue/queued | app/id | [#13794](https://github.com/developing-today/code/issues/13794) | 0 | - | - | N | - |
| [#13796](https://github.com/developing-today/code/issues/13796) | SAML S4 — doors for SAML + SAML key rollover parity | normal | status/blocked | app/id | [#13793](https://github.com/developing-today/code/issues/13793) | 0 | - | - | N | - |
| [#13816](https://github.com/developing-today/code/issues/13816) | Board theme rendering follow-ups (post-#6163) | normal | status:in-review | app/id | - | 0 | - | - | N | - |
| [#13880](https://github.com/developing-today/code/issues/13880) | epic(id-apps): ID apps on one graph — URIs, transclusion, typed links, sneakernet bundles, graph display | high | status/blocked, queue/blocked | app/id | - | 0 | - | - | N | - |
| [#14037](https://github.com/developing-today/code/issues/14037) | app(id-apps): the core graph app — Rummager-style organising + Cobweb-style live transclusion over the ID graph | normal | status:in-review | app/id | - | 0 | - | - | N | - |
| [#14050](https://github.com/developing-today/code/issues/14050) | [12921-followup] Grant-page rendering + live connect wiring (remainder after PR #14049) | normal | status/parked, queue/parked | app/id,prog | - | 0 | - | - | N | [PR #15004](https://github.com/developing-today/code/pull/15004) (draft) |
| [#14056](https://github.com/developing-today/code/issues/14056) | id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer as a feature (succeeds #5788) | normal | status/parked | app/id | - | 0 | - | - | N | - |
| [#14862](https://github.com/developing-today/code/issues/14862) | id-world: Rock checkers and chess with weak AI and id-network multiplayer | normal | status/in-progress, status/triaged | app/id | - | 0 | - | - | N | - |
| [#14918](https://github.com/developing-today/code/issues/14918) | id: complete serve-proxy protocol after codec and mux-credit slices | normal | status/in-progress, queue/parked | app/id | - | 0 | - | - | N | - |
| [#15022](https://github.com/developing-today/code/issues/15022) | id: native GUI client — first Bevy application slice | low | status/triaged, queue/queued | app/id | - | 0 | - | - | N | - |
| [#15056](https://github.com/developing-today/code/issues/15056) | id(phase-14): hub open-worlds ceiling (256) makes the 10x stress tier unreachable in the harness — tier-sized hub limits for world_bench, then re-run | normal | status/in-progress, status/triaged | app/id,prog | - | 0 | - | - | N | - |
| [#15079](https://github.com/developing-today/code/issues/15079) | [Performance] Measure remaining pkgs/id test runtime targets after nextest | normal | status/in-progress | app/id | - | 0 | - | - | N | - |
| [#15112](https://github.com/developing-today/code/issues/15112) | id-world slice 4 of #14862: three-machine demonstration — Actions serves, Blacksmith and laptop play, one shared artifact | normal | status/in-review, queue/blocked | app/id | - | 0 | - | - | N | - |
| [#15142](https://github.com/developing-today/code/issues/15142) | [Performance] pkgs/id unit tests take 358s against the 120s target — profile and cut | normal | status/needs-triage | app/id | - | 0 | - | - | N | - |
| [#15480](https://github.com/developing-today/code/issues/15480) | id(hosted): one authoritative account and binding registry for the hosted ID worker (from #9080) | normal | status/parked, queue/parked, queue/queued | app/id,prog | - | 0 | - | [#9080](https://github.com/developing-today/code/issues/9080) (C) | N | - |
| [#15538](https://github.com/developing-today/code/issues/15538) | impl(id): rehome hosted tenant event log and blob references onto per-tenant D1 — D1 retarget of the #15482 tenant-data split (supersedes #15494's Turso target) | normal | status/in-progress, queue/queued | app/id,prog | - | 1 | - | [#9080](https://github.com/developing-today/code/issues/9080) (C) | N | - |
| [#15577](https://github.com/developing-today/code/issues/15577) | perf(id): add a hub-level fair guest scheduler | normal | status/parked, queue/parked | app/id | - | 0 | - | - | N | - |
| [#15950](https://github.com/developing-today/code/issues/15950) | id(phase-14) v3 step 6 follow-up: shared-worlds spike hosted-edge parity run | normal | status/needs-triage | app/id | - | 0 | - | - | N | - |
| [#16266](https://github.com/developing-today/code/issues/16266) | id(phase-14): hub session ceiling (1,024) makes the 100x stress tier unreachable in the harness — tier-sized session limit for world_bench, then re-run | normal | status/needs-triage | app/id,prog | - | 0 | - | - | N | - |
| [#17070](https://github.com/developing-today/code/issues/17070) | id e2e: offline-drafts spec fails deterministically — save button never enables on draft reopen | normal | status/needs-triage | app/id | - | 0 | - | - | N | - |

## Related chapters

- [Roadmap, issue map and the design-record index](../design/roadmap-and-issue-map.md) — design archive index and programme epic map.
- [High-level roadmap](../design/high-level-roadmap.md) — cross-project ranking (Code Book items 15–23).
- [Integrated implementation plan](implementation-plan.md) — staged build sequence and end-to-end proof.
- [Route each open issue to its next proof](roadmap-routing.md) — archival November 23 per-issue proof routing (`evidence/issue-map.json` SHA-256 pinned).
- [Scale measurements and the remaining dependency chains](scale.md) — benchmark evidence and remaining scale/discovery/jurisdiction chains.
- [Download the complete record](evidence/current-issues.json) — machine-readable `2026-11-30T10:26:14Z` GraphQL census JSON.

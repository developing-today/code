# Current ID issue map

This chapter is the single canonical live issue census and dependency map for the ID programme in `developing-today/code`, captured via read-only GitHub REST + GraphQL through `fleet gh` at **2026-12-07T05:05Z** (lane 2226-J census, December 6, 2026 Central). It supersedes the 2026-11-30T10:26:14Z census recorded in the previous edition of this chapter. The retired November 23 duplicate ID issue map and delta chapters remain retired; historical November 23 routing assignments remain preserved in [Route each open issue to its next proof](roadmap-routing.md) alongside its SHA-256-pinned archival JSON (`evidence/issue-map.json`). [Download the complete record](evidence/current-issues.json).

## Membership census (`2026-12-07T05:05Z`)

The live strict 3-label ID union (`app/id` ∪ `epic/id-program` ∪ `epic/id-platform`) contains **102 open issues** (0 critical, 10 high, 63 normal, 29 low). Including the sole additional open `roadmap/id-program` tracker outside that 3-label union — [#12238](https://github.com/developing-today/code/issues/12238) (`plan: results first — priorities and order of work`) — gives **103 open issues** in total. Every open issue in scope carries exactly one priority band; no issue in scope has a GitHub assignee or a hold label (`held`, `user/owned`, `do-not-auto-edit`) — ownership on this programme is by queue claim, not assignment.

| Metric | Nov 23 (`18:06Z` retired census) | `2026-11-30T10:26:14Z` | **Live `2026-12-07T05:05Z`** | Verified delta (`2026-11-30` → live) |
| --- | ---: | ---: | ---: | --- |
| `app/id` open issues | 201 | 116 | **99** | `-17` |
| `epic/id-program` open issues | 182 | 93 | **71** | `-22` |
| `epic/id-platform` open issues | 35 | 22 | **15** | `-7` |
| **Strict 3-label union** | **216** | **122** | **102** | `-37` closed from the Nov 30 set, `+17` opened (net `-20`) |
| `roadmap/id-program` open issues | — | 6 (`+1` outside strict: `#12238`) | **6** (`+1` outside strict: `#12238`) | **103** combined open issues across 4-label union |
| Retired Nov 23 216-row set still OPEN / CLOSED | 216 / 0 | 70 / 146 (67.6%) | **48 / 168 (77.8%)** | 22 more of the Nov 23 set closed |
| Live strict open issues absent from Nov 23 216-row set | 0 | 52 | **54** | `102 - 48 = 54` |
| Open→Open native `blockedBy` edges (in-scope blocked) | 18 | 23 | **20** (0 cycles) | Scale spine and SAML head edges retired by closure; 5 prose-only edges nativized (see below) |
| Stale CLOSED `blockedBy` edges (in-scope open issues) | — | 17 across 10 issues | **8 across 8 issues** | All 7 Nov 30 stale-edge issues pruned to 0; 8 new stale edges, 4 of them on post-Nov 30 issues |
| Silently unblocked (closed-only `blockedBy` + blocked label) | — | 0 | **2** (`#795`, `#1826`) | Their sole blocker `#1831` closed without the blocked label being cleared; `#2262`'s blocked labels were cleared to parked, and `#7938` moved to in-progress |
| Open native `blockedBy` without `status/blocked` label | — | 0 | **2** (`#13796`, `#20320`) | `#13796` gained native blocker `#13411`; `#20320` is a new issue blocked by `#20318` |
| `status/in-progress` issues with open native blockers | — | 0 | **0** | Clean |
| Blocked/waiting label without open native `blockedBy` | — | 14 | **17** | Audited in the hygiene ledger below |
| Open strict issues on a CLOSED native `parent` | — | 18 across 9 closed parents | **6 across 4 closed parents** | All 9 Nov 30 closed parents cleared by reparenting; the 4 live cases are children of parents closed since Nov 30 |
| Queue/status label contradictions | — | 11 | **3** | `#9109` and `#13795` (`queue/queued` + `status/blocked`); `#15480` (multi-queue) |
| Active open PRs touching ID | — | 7 (all draft) | **2** (all draft) | PRs `#16409` and `#16943` merged; `#12496`, `#14826`, `#15004`, `#15735` closed unmerged; new draft `#20422` |

**High-priority open strict issues (10):** [#3898](https://github.com/developing-today/code/issues/3898), [#10192](https://github.com/developing-today/code/issues/10192), [#12229](https://github.com/developing-today/code/issues/12229), [#13658](https://github.com/developing-today/code/issues/13658), [#13710](https://github.com/developing-today/code/issues/13710), [#13880](https://github.com/developing-today/code/issues/13880), [#18437](https://github.com/developing-today/code/issues/18437), [#19651](https://github.com/developing-today/code/issues/19651), [#19800](https://github.com/developing-today/code/issues/19800), [#20442](https://github.com/developing-today/code/issues/20442).

## Changes since the 2026-11-30 census

Against the November 30 set of 123, **37 issues closed** (all `completed`) and **17 issues entered** open scope. Issue numbers persist across editions. Native dependencies, parents, labels and comment counts were re-read live for every row in this census; comment counts and latest-comment dates are recorded per row in the inventory table and in `evidence/current-issues.json`.

| Change | Issue and disposition |
| --- | --- |
| Added | [#18039](https://github.com/developing-today/code/issues/18039) deps(pkgs/id): iroh stack bump (blobs 0.105 / gossip 0.103) blocked until iroh-docs moves — PR #17714 verified non-compiling |
| Added | [#18437](https://github.com/developing-today/code/issues/18437) ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out |
| Added | [#19350](https://github.com/developing-today/code/issues/19350) id: many_worlds throughput falls between 400 and 1,000 active worlds after the burn wake fix |
| Added | [#19603](https://github.com/developing-today/code/issues/19603) id: project durable signed boards into native navigation (#7612) |
| Added | [#19651](https://github.com/developing-today/code/issues/19651) Add peer-authenticated batch admission for relayed Bridge events |
| Added | [#19744](https://github.com/developing-today/code/issues/19744) id: restore routine signed world-surface Chromium and NixOS VM coverage |
| Added | [#19800](https://github.com/developing-today/code/issues/19800) Slice 2 of #19697: hosted Bridge lifecycle admission |
| Added | [#19836](https://github.com/developing-today/code/issues/19836) [C-6305-S2] id: trigger world checkpoints from journal byte growth |
| Added | [#19977](https://github.com/developing-today/code/issues/19977) Scale & performance v4: measure public world-month cost |
| Added | [#19978](https://github.com/developing-today/code/issues/19978) Scale & performance v4: add host-class public-target CI gates |
| Added | [#20152](https://github.com/developing-today/code/issues/20152) Implement local-only ID tag suggestions through Ollama |
| Added | [#20312](https://github.com/developing-today/code/issues/20312) Android client slice 5 follow-up: relay pan/fling as scroll |
| Added | [#20318](https://github.com/developing-today/code/issues/20318) id(shells v4): package a strict public conformance kit for external shell authors |
| Added | [#20320](https://github.com/developing-today/code/issues/20320) id(shells v4): add a portable shell registry listing profile bound to conformance evidence |
| Added | [#20353](https://github.com/developing-today/code/issues/20353) id-hosted-worker: provision tenant D1 Workers with verified state transfer |
| Added | [#20442](https://github.com/developing-today/code/issues/20442) id nightly full checks lose the runner (shutdown signal) and give no verdict |
| Added | [#20529](https://github.com/developing-today/code/issues/20529) id(replication): module-byte transfer + per-module hash verification deferred by PR #4634 is untracked (#806 closed) |
| Left open scope | [#176](https://github.com/developing-today/code/issues/176) Nix Playwright E2E suite fails after vendoring dependencies — closed (completed) at 2026-12-01T05:27:29Z. |
| Left open scope | [#557](https://github.com/developing-today/code/issues/557) id(world): F12.12 many worlds per node: 1,000 idle / 100 active with a per-world memory budget — closed (completed) at 2026-12-03T05:00:50Z. |
| Left open scope | [#794](https://github.com/developing-today/code/issues/794) id phase-7: P7.5 deployments and real-network tests are owner-blocked with no tracking issue — closed (completed) at 2026-12-04T00:16:32Z. |
| Left open scope | [#1072](https://github.com/developing-today/code/issues/1072) id: idea — native GUI client — closed (completed) at 2026-12-05T22:40:05Z. |
| Left open scope | [#1831](https://github.com/developing-today/code/issues/1831) Proof-of-concept Android app + input interface extension (touch, mouse, hover) for relaying into live apps — closed (completed) at 2026-12-05T00:31:01Z. |
| Left open scope | [#2091](https://github.com/developing-today/code/issues/2091) id: delete requests, server delete policies, federated delete replication (code#185 decision) — closed (completed) at 2026-12-02T20:55:44Z. |
| Left open scope | [#2261](https://github.com/developing-today/code/issues/2261) id: PoC — multi-provider chunk-range retrieval in the get path (swarm scheduler over iroh-blobs) — closed (completed) at 2026-12-06T00:02:55Z. |
| Left open scope | [#2263](https://github.com/developing-today/code/issues/2263) id: investigate global (Mainline DHT) content discovery for public worlds — closed (completed) at 2026-12-02T20:43:57Z. |
| Left open scope | [#5678](https://github.com/developing-today/code/issues/5678) id: design: Knowledge layer feature program — competitor feature matrix, import/export, read-authority — closed (completed) at 2026-12-02T20:24:27Z. |
| Left open scope | [#5783](https://github.com/developing-today/code/issues/5783) id: design: ESP32 hardware platform line — boards, provisioning, firmware lifecycle, OTA, power — closed (completed) at 2026-12-06T05:36:19Z. |
| Left open scope | [#6280](https://github.com/developing-today/code/issues/6280) id(phase-14): Agents in worlds (MCP bridge) — core topic (research + design) — closed (completed) at 2026-12-03T23:09:06Z. |
| Left open scope | [#6299](https://github.com/developing-today/code/issues/6299) id(phase-14): More shells (mobile, native, hardware) — v4 — outline: third-party shells — closed (completed) at 2026-12-05T23:54:50Z. |
| Left open scope | [#6304](https://github.com/developing-today/code/issues/6304) id(phase-14): Scale & performance hardening — v1 — first-iteration design — closed (completed) at 2026-12-05T16:05:34Z. |
| Left open scope | [#6305](https://github.com/developing-today/code/issues/6305) id(phase-14): Scale & performance hardening — v2 — outline: growth policy — closed (completed) at 2026-12-04T21:17:00Z. |
| Left open scope | [#6306](https://github.com/developing-today/code/issues/6306) id(phase-14): Scale & performance hardening — v3 — outline: multi-node chaos — closed (completed) at 2026-12-04T22:33:37Z. |
| Left open scope | [#6307](https://github.com/developing-today/code/issues/6307) id(phase-14): Scale & performance hardening — v4 — outline: public-server targets — closed (completed) at 2026-12-05T02:17:26Z. |
| Left open scope | [#7849](https://github.com/developing-today/code/issues/7849) id: implement thread resolution & change proposals (per #5874 decision record) — closed (completed) at 2026-12-03T20:02:13Z. |
| Left open scope | [#7944](https://github.com/developing-today/code/issues/7944) id: implement the #5905 provider security model — admission verification and ceiling-composition audit — closed (completed) at 2026-12-02T05:08:30Z. |
| Left open scope | [#8282](https://github.com/developing-today/code/issues/8282) id: implement template-world snapshot export/import (from #6278) — closed (completed) at 2026-12-02T05:54:58Z. |
| Left open scope | [#9111](https://github.com/developing-today/code/issues/9111) design(id): modes & configuration surface — modes, link kinds, storages, tiering as config — closed (completed) at 2026-12-03T00:22:32Z. |
| Left open scope | [#10194](https://github.com/developing-today/code/issues/10194) Model peer, link, storage, tier, and namespace planes independently — closed (completed) at 2026-12-02T23:19:19Z. |
| Left open scope | [#10279](https://github.com/developing-today/code/issues/10279) Federated-search tampering threat model: omission/injection/reordering/staleness and completeness claims — closed (completed) at 2026-11-30T12:02:25Z. |
| Left open scope | [#10712](https://github.com/developing-today/code/issues/10712) id(phase-14): Discovery, registry & federation — v2 — design: the public registry endpoint — closed (completed) at 2026-12-02T19:59:42Z. |
| Left open scope | [#12231](https://github.com/developing-today/code/issues/12231) id: Phase 12 exit audit and the id/v0.12.0 tag — closed (completed) at 2026-12-02T10:18:09Z. |
| Left open scope | [#12640](https://github.com/developing-today/code/issues/12640) id: implement runtime feature-object library attachment (v-next, per #6003 design note) — closed (completed) at 2026-12-02T19:29:59Z. |
| Left open scope | [#12821](https://github.com/developing-today/code/issues/12821) id(phase-14): shells v2 slice 5 — conformance suite extension to the v2 shells (#6297) — closed (completed) at 2026-12-02T20:33:55Z. |
| Left open scope | [#13088](https://github.com/developing-today/code/issues/13088) id(phase-14): 100x feasibility run — find and record the wall — closed (completed) at 2026-12-05T10:50:33Z. |
| Left open scope | [#13096](https://github.com/developing-today/code/issues/13096) impl(id): board view builder — topic/comment tree projection (per #9128 design) — closed (completed) at 2026-11-30T18:34:03Z. |
| Left open scope | [#13583](https://github.com/developing-today/code/issues/13583) id/atlas: define and verify visibility of derived graph and search results per reader profile — closed (completed) at 2026-12-05T04:36:58Z. |
| Left open scope | [#13748](https://github.com/developing-today/code/issues/13748) id(phase-14): hosted worlds v2 Q4 — lifecycle automation + per-world limits — closed (completed) at 2026-12-02T20:14:42Z. |
| Left open scope | [#13787](https://github.com/developing-today/code/issues/13787) id: AT Protocol read compatibility — DID resolution + repo/record ingestion (consider) — closed (completed) at 2026-11-30T16:11:11Z. |
| Left open scope | [#13793](https://github.com/developing-today/code/issues/13793) SAML S1 — core: samael module, signed metadata + Web Browser SSO on the minimal IdP — closed (completed) at 2026-11-30T16:26:35Z. |
| Left open scope | [#14050](https://github.com/developing-today/code/issues/14050) [12921-followup] Grant-page rendering + live connect wiring (remainder after PR #14049) — closed (completed) at 2026-12-03T21:21:19Z. |
| Left open scope | [#15079](https://github.com/developing-today/code/issues/15079) [Performance] Measure remaining pkgs/id test runtime targets after nextest — closed (completed) at 2026-11-30T19:41:20Z. |
| Left open scope | [#15142](https://github.com/developing-today/code/issues/15142) [Performance] pkgs/id unit tests take 358s against the 120s target — profile and cut — closed (completed) at 2026-12-05T20:52:29Z. |
| Left open scope | [#16266](https://github.com/developing-today/code/issues/16266) id(phase-14): hub session ceiling (1,024) makes the 100x stress tier unreachable in the harness — tier-sized session limit for world_bench, then re-run — closed (completed) at 2026-11-30T16:01:16Z. |
| Left open scope | [#17070](https://github.com/developing-today/code/issues/17070) id e2e: offline-drafts spec fails deterministically — save button never enables on draft reopen — closed (completed) at 2026-11-30T16:57:07Z. |

## Reconciliation against retired Nov 23 maps and live graph cleanups

Between the retired November 23 (`18:06Z`) 216-issue census and `2026-12-07T05:05Z`, **168 of 216 (77.8%)** previously open issues closed and **48 of 216** remain open. Against the November 30 census: 37 of 123 closed, 86 remain open, and 17 newly opened or newly labeled issues entered scope (`86 + 17 = 103`).

Key state transitions and live GitHub graph changes verified at `2026-12-07T05:05Z`:

- **The scale spine closed end to end:** the [#6281](https://github.com/developing-today/code/issues/6281) → [#6304](https://github.com/developing-today/code/issues/6304) → [#6305](https://github.com/developing-today/code/issues/6305) → [#6306](https://github.com/developing-today/code/issues/6306) → [#6307](https://github.com/developing-today/code/issues/6307) chain and the [#13088](https://github.com/developing-today/code/issues/13088) 100× run all closed, retiring 5 native edges. Scale work continues in new issues [#19977](https://github.com/developing-today/code/issues/19977) and [#19978](https://github.com/developing-today/code/issues/19978) (v4 public targets, parented on closed #6307).
- **The SAML chain head landed:** [#13793](https://github.com/developing-today/code/issues/13793) closed after draft [PR #16943](https://github.com/developing-today/code/pull/16943) merged at 2026-11-30T12:29:41Z. [#13794](https://github.com/developing-today/code/issues/13794) is unblocked; [#13796](https://github.com/developing-today/code/issues/13796) is now natively blocked by the external doors reference [#13411](https://github.com/developing-today/code/issues/13411) (the #13414 rollover edge remains prose-only).
- **The Android / holepunch head closed:** [#1831](https://github.com/developing-today/code/issues/1831) and [#2261](https://github.com/developing-today/code/issues/2261) closed ([PR #16409](https://github.com/developing-today/code/pull/16409) merged 2026-12-05T23:34:36Z for #2261). Their dependents [#795](https://github.com/developing-today/code/issues/795) and [#1826](https://github.com/developing-today/code/issues/1826) now carry closed-only blockers while retaining blocked labels — the 2 silently-unblocked rows in the ledger below; [#2262](https://github.com/developing-today/code/issues/2262)'s blocked labels were cleared (now parked) and [#7938](https://github.com/developing-today/code/issues/7938) is in progress despite its closed-only blocker edge.
- **Five prose-only prerequisites were nativized on GitHub since Nov 30:** [#7574](https://github.com/developing-today/code/issues/7574) ← #7572/#7573, [#9935](https://github.com/developing-today/code/issues/9935) ← #3898, [#13880](https://github.com/developing-today/code/issues/13880) ← #14037, [#10665](https://github.com/developing-today/code/issues/10665) ← #10054, and [#13796](https://github.com/developing-today/code/issues/13796) ← #13411. Remaining prose-only edges: #1086 → #10697, #9135/#10187 → #9109 (#10212 closed, retiring that leg), #13414 → #13796.
- **Closed-parent hygiene from Nov 30 was cleared by reparenting:** the store cluster ([#10175](https://github.com/developing-today/code/issues/10175), [#10192](https://github.com/developing-today/code/issues/10192), [#10214](https://github.com/developing-today/code/issues/10214), [#10215](https://github.com/developing-today/code/issues/10215), [#10267](https://github.com/developing-today/code/issues/10267)) moved from closed #9110 to open [#9106](https://github.com/developing-today/code/issues/9106); [#10054](https://github.com/developing-today/code/issues/10054) and [#10665](https://github.com/developing-today/code/issues/10665) moved under open [#6312](https://github.com/developing-today/code/issues/6312) (with new [#15950](https://github.com/developing-today/code/issues/15950) parented on #10054 and natively blocking it); the #2056, #9080, #9126, #9112, #9147 and #9148 children were unparented or closed.
- **Programme trackers:** [#2056](https://github.com/developing-today/code/issues/2056), [#2036](https://github.com/developing-today/code/issues/2036) and [#2039](https://github.com/developing-today/code/issues/2039) remain closed; its four formerly parented open children (#5536, #6312, #9106, #12462) remain open but no longer carry #2056 as native parent. [#5678](https://github.com/developing-today/code/issues/5678) (knowledge-layer parent) and [#6280](https://github.com/developing-today/code/issues/6280) (core-topic parent) closed. The jurisdiction remainder ([#5523](https://github.com/developing-today/code/issues/5523), [#5528](https://github.com/developing-today/code/issues/5528), [#3898](https://github.com/developing-today/code/issues/3898), [#3899](https://github.com/developing-today/code/issues/3899), [#9935](https://github.com/developing-today/code/issues/9935)) is unchanged and still open.

## Live dependency DAG (`2026-12-07T05:05Z`)

All **20** live open→open native GitHub `blockedBy` edges whose blocked issue is in this census are verified acyclic (**0 cycles** by Kahn topological sort) and rendered as **solid arrows** (`-->`). Key prose-only prerequisites that are stated in issue text/comments but lack a native GitHub `blockedBy` edge are rendered as **dashed arrows** (`-.->`). External non-ID blockers (Lab cluster or sibling epics) are shaded separately.

```mermaid
flowchart LR
  classDef external fill:#eef2ff,stroke:#4f46e5,stroke-dasharray: 4 2
  classDef proseTarget fill:#fffbeb,stroke:#d97706,stroke-dasharray: 4 2
  subgraph c0["component 1"]
    N1087["#1087 external blocker"]:::external
    N1088["#1088 external blocker"]:::external
    N1092["#1092 epic(cluster): first workload - the ID app"]
    N1087 --> N1092
    N1088 --> N1092
  end
  subgraph c1["component 2"]
    N3898["#3898 id: partition-scoped world routing, names, a…"]
    N3899["#3899 id: world lifecycle and migration — tombston…"]
    N9935["#9935 id: partition-local world blobs — per-jurisd…"]
    N3898 --> N3899
    N3898 --> N9935
  end
  subgraph c2["component 3"]
    N6284["#6284 id(phase-14): Hosted worlds & always-on host…"]
    N6285["#6285 id(phase-14): Hosted worlds & always-on host…"]
    N6286["#6286 id(phase-14): Hosted worlds & always-on host…"]
    N6284 --> N6285
    N6285 --> N6286
  end
  subgraph c3["component 4"]
    N7572["#7572 id: spill v2 phase 1 — pool roster, reader-t…"]
    N7573["#7573 id: spill v2 phase 2 — read replicas with po…"]
    N7574["#7574 id: spill v2 phase 3 — multi-world spill adm…"]
    N7572 --> N7573
    N7572 --> N7574
    N7573 --> N7574
  end
  subgraph c4["component 5"]
    N10054["#10054 id(phase-14) v3 step 6: shared-worlds confor…"]
    N10665["#10665 id(phase-14 v4 step 4): host trust boundary …"]
    N15950["#15950 id(phase-14) v3 step 6 follow-up: shared-wor…"]
    N10054 --> N10665
    N15950 --> N10054
  end
  subgraph c5["component 6"]
    N10192["#10192 Implement ordered lifecycle hooks and fixed …"]
    N10214["#10214 Add durable outbox recovery and at-least-onc…"]
    N10267["#10267 Wire versioned public module exports and ver…"]
    N10192 --> N10214
    N10192 --> N10267
  end
  subgraph c6["component 7"]
    N2294["#2294 id: build: grant service — pending-transfer …"]
    N2295["#2295 id: build: grant vesting reconciler and cont…"]
    N2294 --> N2295
  end
  subgraph c7["component 8"]
    N6297["#6297 id(phase-14): More shells (mobile, native, h…"]
    N6298["#6298 id(phase-14): More shells (mobile, native, h…"]
    N6297 --> N6298
  end
  subgraph c8["component 9"]
    N13411["#13411 external blocker"]:::external
    N13796["#13796 SAML S4 — doors for SAML + SAML key rollover…"]
    N13411 --> N13796
  end
  subgraph c9["component 10"]
    N13794["#13794 SAML S2 — conformance: SAMLtest.id validatio…"]
    N13795["#13795 SAML S3 — first real SP onboarding (blocked:…"]
    N13794 --> N13795
  end
  subgraph c10["component 11"]
    N13880["#13880 epic(id-apps): ID apps on one graph — URIs, …"]
    N14037["#14037 app(id-apps): the core graph app — Rummager-…"]
    N14037 --> N13880
  end
  subgraph c11["component 12"]
    N19977["#19977 Scale & performance v4: measure public world…"]
    N19978["#19978 Scale & performance v4: add host-class publi…"]
    N19977 --> N19978
  end
  subgraph c12["component 13"]
    N20318["#20318 id(shells v4): package a strict public confo…"]
    N20320["#20320 id(shells v4): add a portable shell registry…"]
    N20318 --> N20320
  end
  N1086["#1086 Lab cluster gate (external)"]:::external
  N1086 -.-> N10697
  N9135 -.-> N9109
  N10187 -.-> N9109
  N13414 -.-> N13796
```

### Native open→open edge summary (20 edges, 0 cycles)

| Chain | Native `blockedBy` edges (blocker → blocked) | Edge count |
| --- | --- | ---: |
| Store lifecycle hooks (under open #9106) | [#10192](https://github.com/developing-today/code/issues/10192) → [#10214](https://github.com/developing-today/code/issues/10214); [#10192](https://github.com/developing-today/code/issues/10192) → [#10267](https://github.com/developing-today/code/issues/10267) | 2 |
| Hosted worlds v2–v4 (under #6312) | [#6284](https://github.com/developing-today/code/issues/6284) → [#6285](https://github.com/developing-today/code/issues/6285) → [#6286](https://github.com/developing-today/code/issues/6286) | 2 |
| More shells v2–v3 | [#6297](https://github.com/developing-today/code/issues/6297) → [#6298](https://github.com/developing-today/code/issues/6298) | 1 |
| SAML IdP (post-#13793) | [#13794](https://github.com/developing-today/code/issues/13794) → [#13795](https://github.com/developing-today/code/issues/13795); [#13411](https://github.com/developing-today/code/issues/13411) (external) → [#13796](https://github.com/developing-today/code/issues/13796) | 2 |
| Spill v2 | [#7572](https://github.com/developing-today/code/issues/7572) → [#7573](https://github.com/developing-today/code/issues/7573); [#7572](https://github.com/developing-today/code/issues/7572) → [#7574](https://github.com/developing-today/code/issues/7574); [#7573](https://github.com/developing-today/code/issues/7573) → [#7574](https://github.com/developing-today/code/issues/7574) | 3 |
| Jurisdiction / partitioning | [#3898](https://github.com/developing-today/code/issues/3898) → [#3899](https://github.com/developing-today/code/issues/3899); [#3898](https://github.com/developing-today/code/issues/3898) → [#9935](https://github.com/developing-today/code/issues/9935) | 2 |
| Cluster workload (external Lab blockers) | [#1087](https://github.com/developing-today/code/issues/1087) → [#1092](https://github.com/developing-today/code/issues/1092); [#1088](https://github.com/developing-today/code/issues/1088) → [#1092](https://github.com/developing-today/code/issues/1092) | 2 |
| Graph apps | [#14037](https://github.com/developing-today/code/issues/14037) → [#13880](https://github.com/developing-today/code/issues/13880); [#10054](https://github.com/developing-today/code/issues/10054) → [#10665](https://github.com/developing-today/code/issues/10665); [#15950](https://github.com/developing-today/code/issues/15950) → [#10054](https://github.com/developing-today/code/issues/10054) | 3 |
| Grant service | [#2294](https://github.com/developing-today/code/issues/2294) → [#2295](https://github.com/developing-today/code/issues/2295) | 1 |
| Scale v4 (new) | [#19977](https://github.com/developing-today/code/issues/19977) → [#19978](https://github.com/developing-today/code/issues/19978) | 1 |
| Shells v4 conformance (new) | [#20318](https://github.com/developing-today/code/issues/20318) → [#20320](https://github.com/developing-today/code/issues/20320) | 1 |

## Remaining live graph hygiene defects

This map documents live GitHub tracker state faithfully without mutating GitHub. The following hygiene defects remain live at `2026-12-07T05:05Z`:

1. **Stale CLOSED `blockedBy` edges (8 edges across 8 open issues):** [#795](https://github.com/developing-today/code/issues/795) (`#1831`), [#1826](https://github.com/developing-today/code/issues/1826) (`#1831`), [#2262](https://github.com/developing-today/code/issues/2262) (`#2261`), [#7938](https://github.com/developing-today/code/issues/7938) (`#1831`), [#10235](https://github.com/developing-today/code/issues/10235) (`#10221`), [#15538](https://github.com/developing-today/code/issues/15538) (`#15483`), [#19978](https://github.com/developing-today/code/issues/19978) (`#19976`), [#20152](https://github.com/developing-today/code/issues/20152) (`#19585`). The first two also retain blocked labels and are the silently-unblocked set.
2. **Open issues on CLOSED native parents (6 open issues across 4 closed parents):** [#6299](https://github.com/developing-today/code/issues/6299) (2: `#20318`, `#20320`), [#6307](https://github.com/developing-today/code/issues/6307) (2: `#19977`, `#19978`), [#6305](https://github.com/developing-today/code/issues/6305) (`#19836`), [#19697](https://github.com/developing-today/code/issues/19697) (`#19800`). All four parents closed after their children were filed; the Nov 30 closed-parent set (18 across 9) is fully cleared.
3. **Blocked or waiting label WITHOUT an open native `blockedBy` edge (17 issues):** 1 missing prose→native edge ([#9109](https://github.com/developing-today/code/issues/9109) ← `#9135/#10187`, still prose-only); 2 silently unblocked by closure ([#795](https://github.com/developing-today/code/issues/795), [#1826](https://github.com/developing-today/code/issues/1826)); 1 stale blocked label ([#2292](https://github.com/developing-today/code/issues/2292), deferred); 13 external, hardware, venue, or not-yet-recorded gates ([#194](https://github.com/developing-today/code/issues/194), [#5893](https://github.com/developing-today/code/issues/5893), [#6297](https://github.com/developing-today/code/issues/6297), [#7572](https://github.com/developing-today/code/issues/7572), [#13632](https://github.com/developing-today/code/issues/13632), [#13643](https://github.com/developing-today/code/issues/13643), [#13646](https://github.com/developing-today/code/issues/13646), [#13647](https://github.com/developing-today/code/issues/13647), [#15112](https://github.com/developing-today/code/issues/15112), [#15577](https://github.com/developing-today/code/issues/15577), [#15950](https://github.com/developing-today/code/issues/15950), [#19800](https://github.com/developing-today/code/issues/19800), [#19977](https://github.com/developing-today/code/issues/19977) — the last four are new since Nov 30 and their gate is not yet recorded in this map's prose. [#10697](https://github.com/developing-today/code/issues/10697) and [#13796](https://github.com/developing-today/code/issues/13796) carry prose-only prerequisites (#1086 and #13414) but no blocked label, so they are not counted here.
4. **Queue/status contradictions (3 issues):** [#9109](https://github.com/developing-today/code/issues/9109) (`queue/queued` + `status/blocked`), [#13795](https://github.com/developing-today/code/issues/13795) (`queue/queued` + `status/blocked`), [#15480](https://github.com/developing-today/code/issues/15480) (multi-queue `queue/parked` + `queue/queued`).
5. **Open native blocker without a `status/blocked` label (2 issues):** [#13796](https://github.com/developing-today/code/issues/13796) (blocked by #13411) and [#20320](https://github.com/developing-today/code/issues/20320) (blocked by #20318).

## Active open PRs touching ID (`2026-12-07T05:05Z`)

**2** currently open pull requests reference open in-scope ID issues by number in their titles (of 54 open repo-wide); both are draft PRs. The other five PRs listed in the November 30 edition have left the open set: `#16409` and `#16943` merged; `#12496`, `#14826`, `#15004` and `#15735` closed unmerged.

| PR | State | Target issue(s) | Unblocks | Title |
| --- | --- | --- | --- | --- |
| [PR #12348](https://github.com/developing-today/code/pull/12348) | OPEN (draft) | [#2723](https://github.com/developing-today/code/issues/2723) | - | fix(id): void adverse pending-hold grants (#2723) |
| [PR #20422](https://github.com/developing-today/code/pull/20422) | OPEN (draft) | [#15538](https://github.com/developing-today/code/issues/15538) | - | impl(id): authenticate two-source export watermarks (#15538) |

## Complete live open issue inventory (102 strict + `#12238` = 103 open issues)

Membership tokens: `app/id`, `prog` = `epic/id-program`, `plat` = `epic/id-platform`, `rm` = `roadmap/id-program`. Parent state: `(O)` = open native parent, `(C)` = closed native parent. `Nov 23?` indicates whether the issue was present in the retired 216-row November 23 census. Comments gives the live comment count and the latest comment's date and author at census time.

| Issue | Title | Priority | Status / Queue | Membership | Open Blockers | Closed Blockers | Open Blocking | Parent | Nov 23? | Open PRs | Comments |
| --- | --- | --- | --- | --- | --- | ---: | --- | --- | ---: | --- | --- |
| [#194](https://github.com/developing-today/code/issues/194) | Seitan V2 (P6.1): check the Keybase server side, old-style invites, and a real accept before P6.3 | normal | queue/blocked, status/blocked | app/id, prog | - | 0 | - | - | Y | - | 19 (latest 2026-12-03 by developing-today-fleet) |
| [#795](https://github.com/developing-today/code/issues/795) | id phase-3: P3.7 real-network holepunch and n0 QAD results — phone leg via #1831 + labelled VM emulation | low | queue/blocked, status/blocked | app/id, prog | - | 1 | - | - | Y | - | 23 (latest 2026-12-06 by developing-today-fleet) |
| [#1071](https://github.com/developing-today/code/issues/1071) | id: idea — native TUI client (ratatui) on the shell contract | low | status/idea-tracked | app/id, prog | - | 0 | - | - | Y | - | 26 (latest 2026-12-04 by developing-today-fleet) |
| [#1092](https://github.com/developing-today/code/issues/1092) | epic(cluster): first workload - the ID app | normal | queue/blocked, status/blocked | app/id | [#1087](https://github.com/developing-today/code/issues/1087), [#1088](https://github.com/developing-today/code/issues/1088) | 0 | - | - | Y | - | 100 (latest 2026-12-05 by developing-today-fleet) |
| [#1826](https://github.com/developing-today/code/issues/1826) | P3.7 test access: #1831 Android phone peer + laptop VM NAT emulation | normal | queue/blocked, status/blocked | app/id, prog | - | 1 | - | - | Y | - | 44 (latest 2026-12-05 by dezren39) |
| [#2262](https://github.com/developing-today/code/issues/2262) | id: partial-holder re-serving while downloading, under LIST 8 serving budgets | normal | queue/parked, status/parked | app/id, prog | - | 1 | - | - | Y | - | 52 (latest 2026-12-06 by developing-today-fleet) |
| [#2292](https://github.com/developing-today/code/issues/2292) | id: build: TigerBeetle cluster provisioning — RTT mesh gate, 6-replica format, dead-replica runbook + rehearsal | normal | queue/blocked, status/deferred | app/id, prog | - | 0 | - | - | Y | - | 24 (latest 2026-12-05 by developing-today-fleet) |
| [#2294](https://github.com/developing-today/code/issues/2294) | id: build: grant service — pending-transfer grants (register/vest/void) with control-plane grant records | normal | - | app/id, prog | - | 0 | [#2295](https://github.com/developing-today/code/issues/2295) | - | Y | - | 46 (latest 2026-12-02 by dezren39) |
| [#2295](https://github.com/developing-today/code/issues/2295) | id: build: grant vesting reconciler and control-plane↔ledger drift alarm | normal | queue/blocked, status/blocked | app/id, prog | [#2294](https://github.com/developing-today/code/issues/2294) | 0 | - | - | Y | - | 18 (latest 2026-11-29 by developing-today-fleet) |
| [#2723](https://github.com/developing-today/code/issues/2723) | id: implement grant lifecycle per #2254 spec — registry, pending holds, attestations, clawback/debt, revocation policy | normal | queue/parked, status/parked | app/id, prog | - | 0 | - | - | Y | [PR #12348](https://github.com/developing-today/code/pull/12348) (draft) | 102 (latest 2026-12-06 by developing-today-fleet) |
| [#2803](https://github.com/developing-today/code/issues/2803) | id: implement: pkgs/id currency client API — the §7 app-facing function surface from #2041 (gated on #2251 spec) | normal | status/triaged | app/id, prog | - | 0 | - | - | Y | - | 108 (latest 2026-12-06 by dezren39) |
| [#3898](https://github.com/developing-today/code/issues/3898) | id: partition-scoped world routing, names, and admission (from #3397 Phase 2) | high | queue/queued, status/needs-triage | app/id, prog | - | 0 | [#3899](https://github.com/developing-today/code/issues/3899), [#9935](https://github.com/developing-today/code/issues/9935) | - | Y | - | 86 (latest 2026-12-06 by dezren39) |
| [#3899](https://github.com/developing-today/code/issues/3899) | id: world lifecycle and migration — tombstone, verified export/import as new world (from #3397 Phase 4) | normal | queue/blocked, status/blocked | app/id, prog | [#3898](https://github.com/developing-today/code/issues/3898) | 0 | - | - | Y | - | 14 (latest 2026-12-05 by developing-today-fleet) |
| [#5523](https://github.com/developing-today/code/issues/5523) | id: implement Jurisdiction-aware per-user hosted stores (design #2283) | normal | status/triaged | app/id, prog | - | 0 | - | - | Y | - | 20 (latest 2026-12-02 by dezren39) |
| [#5528](https://github.com/developing-today/code/issues/5528) | id: implement Jurisdiction-partitioned hosted worlds and world blobs (design #3397) | normal | status/in-progress | app/id, prog | - | 0 | - | - | Y | - | 39 (latest 2026-12-04 by developing-today-fleet) |
| [#5536](https://github.com/developing-today/code/issues/5536) | id: implement ID conversion engine - linked transfer pairs and rate authorisation (design #2063) | normal | status/in-progress | app/id, prog, plat | - | 0 | - | - | Y | - | 59 (latest 2026-12-02 by dezren39) |
| [#5674](https://github.com/developing-today/code/issues/5674) | id: design: Wire format & transport adapters — postcard schema, non-UDP carriers, relays/proxies | normal | queue/parked, status/triaged | app/id, prog | - | 0 | - | - | Y | - | 51 (latest 2026-12-04 by developing-today-fleet) |
| [#5685](https://github.com/developing-today/code/issues/5685) | design(id): DoS suite & performance benchmark programme — adversarial CI coverage and per-interface regression gates | normal | status/triaged | app/id, prog | - | 0 | - | - | Y | - | 23 (latest 2026-12-06 by dezren39) |
| [#5753](https://github.com/developing-today/code/issues/5753) | id: research/design: fork a Rust KDL stack for ID — universal + multiple annotations, upstream archaeology, fork-base selection (extends #5688) | normal | queue/queued, status/in-progress | app/id, prog | - | 0 | - | - | Y | - | 80 (latest 2026-12-05 by developing-today-fleet) |
| [#5893](https://github.com/developing-today/code/issues/5893) | id: design: CI tiering for adversarial & benchmark suites (from #5685) | normal | queue/blocked, status/blocked | app/id, prog | - | 0 | - | - | Y | - | 27 (latest 2026-11-29 by developing-today-fleet) |
| [#5955](https://github.com/developing-today/code/issues/5955) | id: design program: worlds — advanced Roc libraries, capabilities, permissions, dynamic user functions, licensing (2026-11-04 brief) | normal | queue/parked, status/parked | app/id, prog | - | 0 | - | - | Y | - | 40 (latest 2026-12-06 by developing-today-fleet) |
| [#5964](https://github.com/developing-today/code/issues/5964) | id: design: dynamic user functions — server-compiled DLLs, hot-swap into running worlds without world recompile | normal | queue/queued, status/needs-triage | app/id, prog | - | 0 | - | - | Y | - | 97 (latest 2026-12-06 by dezren39) |
| [#6276](https://github.com/developing-today/code/issues/6276) | id(phase-14): Hosted worlds & always-on hosting — core topic (research + design) | normal | queue/queued | app/id, prog, plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 73 (latest 2026-11-30 by developing-today-fleet) |
| [#6277](https://github.com/developing-today/code/issues/6277) | id(phase-14): Discovery, registry & federation — core topic (research + design) | normal | status/triaged | app/id, prog, plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 58 (latest 2026-12-07 by developing-today-fleet) |
| [#6279](https://github.com/developing-today/code/issues/6279) | id(phase-14): More shells (mobile, native, hardware) — core topic (research + design) | low | status/needs-triage | app/id, prog, plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 34 (latest 2026-12-02 by dezren39) |
| [#6281](https://github.com/developing-today/code/issues/6281) | id(phase-14): Scale & performance hardening — core topic (research + design) | low | - | app/id, prog, plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 79 (latest 2026-12-05 by developing-today-fleet) |
| [#6282](https://github.com/developing-today/code/issues/6282) | id(phase-14): Creator tooling & insight — core topic (research + design) | low | status/triaged | app/id, prog, plat | - | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 48 (latest 2026-12-02 by dezren39) |
| [#6284](https://github.com/developing-today/code/issues/6284) | id(phase-14): Hosted worlds & always-on hosting — v2 — outline: custody & lifecycle | low | status/needs-triage | app/id, prog, plat | - | 0 | [#6285](https://github.com/developing-today/code/issues/6285) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 43 (latest 2026-12-02 by dezren39) |
| [#6285](https://github.com/developing-today/code/issues/6285) | id(phase-14): Hosted worlds & always-on hosting — v3 — outline: many nodes | low | queue/blocked, status/blocked | app/id, prog, plat | [#6284](https://github.com/developing-today/code/issues/6284) | 0 | [#6286](https://github.com/developing-today/code/issues/6286) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 71 (latest 2026-12-03 by developing-today-fleet) |
| [#6286](https://github.com/developing-today/code/issues/6286) | id(phase-14): Hosted worlds & always-on hosting — v4 — outline: public-server operation | low | queue/parked, status/blocked | app/id, prog, plat | [#6285](https://github.com/developing-today/code/issues/6285) | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 22 (latest 2026-12-04 by developing-today-fleet) |
| [#6297](https://github.com/developing-today/code/issues/6297) | id(phase-14): More shells (mobile, native, hardware) — v2 — outline: native & TUI completion | low | queue/blocked, status/blocked, status/in-review | app/id, prog, plat | - | 0 | [#6298](https://github.com/developing-today/code/issues/6298) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 40 (latest 2026-12-05 by developing-today-fleet) |
| [#6298](https://github.com/developing-today/code/issues/6298) | id(phase-14): More shells (mobile, native, hardware) — v3 — outline: hardware shell | low | queue/parked, status/blocked | app/id, prog, plat | [#6297](https://github.com/developing-today/code/issues/6297) | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 34 (latest 2026-12-05 by developing-today-fleet) |
| [#6312](https://github.com/developing-today/code/issues/6312) | id: Phase 14 — hosted, federated, local-first (plan of record) | normal | status/triaged | app/id, plat | - | 0 | - | - | Y | - | 63 (latest 2026-12-05 by developing-today-fleet) |
| [#6381](https://github.com/developing-today/code/issues/6381) | [Innovation] AI-Powered File Management Integration | low | queue/parked, status/parked | prog | - | 0 | - | - | Y | - | 23 (latest 2026-12-05 by developing-today-fleet) |
| [#6513](https://github.com/developing-today/code/issues/6513) | id: implement Notion importer per #6436 design | normal | status/needs-triage | app/id, prog | - | 0 | - | - | Y | - | 47 (latest 2026-12-07 by developing-today-fleet) |
| [#7572](https://github.com/developing-today/code/issues/7572) | id: spill v2 phase 1 — pool roster, reader-then-holder eligibility, automatic lease failover (#5787) | low | queue/blocked, status/blocked | app/id, prog | - | 0 | [#7573](https://github.com/developing-today/code/issues/7573), [#7574](https://github.com/developing-today/code/issues/7574) | - | Y | - | 94 (latest 2026-12-04 by developing-today-fleet) |
| [#7573](https://github.com/developing-today/code/issues/7573) | id: spill v2 phase 2 — read replicas with position-watermark staleness contract (#5787) | low | queue/blocked, status/blocked | app/id, prog | [#7572](https://github.com/developing-today/code/issues/7572) | 0 | [#7574](https://github.com/developing-today/code/issues/7574) | - | Y | - | 73 (latest 2026-12-05 by developing-today-fleet) |
| [#7574](https://github.com/developing-today/code/issues/7574) | id: spill v2 phase 3 — multi-world spill admission control and fairness budgets (#5787) | low | queue/parked, status/blocked | app/id, prog | [#7572](https://github.com/developing-today/code/issues/7572), [#7573](https://github.com/developing-today/code/issues/7573) | 0 | - | - | Y | - | 68 (latest 2026-12-04 by developing-today-fleet) |
| [#7612](https://github.com/developing-today/code/issues/7612) | id: implement native graph navigation API v1 (per #5831 decision record) | normal | queue/parked, status/parked | app/id, prog | - | 0 | - | - | Y | - | 57 (latest 2026-12-04 by developing-today-fleet) |
| [#7938](https://github.com/developing-today/code/issues/7938) | id: implement: native Android client v1 — slices from the #5780 design | normal | status/in-progress | app/id, prog | - | 1 | - | - | Y | - | 18 (latest 2026-12-05 by developing-today-fleet) |
| [#8546](https://github.com/developing-today/code/issues/8546) | id: implement program update channels + update flow into worlds (from #6293) | normal | status/in-progress | app/id, prog | - | 0 | - | - | Y | - | 37 (latest 2026-12-05 by developing-today-fleet) |
| [#9106](https://github.com/developing-today/code/issues/9106) | epic: ID/Atlas extensible primitives, federation, namespaces — major design iteration (2026-11-12 directive) | normal | status/triaged | app/id, prog | - | 0 | - | - | Y | - | 60 (latest 2026-12-05 by developing-today-fleet) |
| [#9109](https://github.com/developing-today/code/issues/9109) | epic(atlas): Part C — Atlas-facing: storage economics, benchmarks, ID search, recommendations | normal | queue/queued, status/blocked | app/id | - | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - | 13 (latest 2026-12-04 by developing-today-fleet) |
| [#9935](https://github.com/developing-today/code/issues/9935) | id: partition-local world blobs — per-jurisdiction R2 binding, world-reference indexing, local dedup + safe GC (design #3397 Phase 3, #5528 split) | normal | queue/blocked, status/blocked | app/id, prog | [#3898](https://github.com/developing-today/code/issues/3898) | 0 | - | - | Y | - | 16 (latest 2026-12-07 by developing-today-fleet) |
| [#10054](https://github.com/developing-today/code/issues/10054) | id(phase-14) v3 step 6: shared-worlds conformance + spike run (#6302) | normal | queue/blocked, status/blocked | app/id, prog | [#15950](https://github.com/developing-today/code/issues/15950) | 0 | [#10665](https://github.com/developing-today/code/issues/10665) | [#6312](https://github.com/developing-today/code/issues/6312) (O) | Y | - | 19 (latest 2026-12-05 by developing-today-fleet) |
| [#10070](https://github.com/developing-today/code/issues/10070) | id(currency): production currencies v1 — remainder after the graph-native fold (#5522 successor) | normal | status/in-review | app/id | - | 0 | - | - | N | - | 29 (latest 2026-12-04 by developing-today-fleet) |
| [#10175](https://github.com/developing-today/code/issues/10175) | Add Postgres capability profile without core changes | low | queue/queued, status/needs-triage | app/id, prog | - | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - | 18 (latest 2026-12-05 by developing-today-fleet) |
| [#10185](https://github.com/developing-today/code/issues/10185) | Evidence-based ratings and explicit way reputation affects prioritization/class changes | low | status/triaged | app/id, prog | - | 0 | - | - | N | - | 17 (latest 2026-12-02 by dezren39) |
| [#10192](https://github.com/developing-today/code/issues/10192) | Implement ordered lifecycle hooks and fixed acceptance gate | high | queue/parked, status/parked | app/id, prog | - | 0 | [#10214](https://github.com/developing-today/code/issues/10214), [#10267](https://github.com/developing-today/code/issues/10267) | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - | 125 (latest 2026-12-07 by developing-today-fleet) |
| [#10214](https://github.com/developing-today/code/issues/10214) | Add durable outbox recovery and at-least-once hook delivery | normal | queue/blocked, status/blocked | app/id, prog | [#10192](https://github.com/developing-today/code/issues/10192) | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - | 17 (latest 2026-12-03 by developing-today-fleet) |
| [#10215](https://github.com/developing-today/code/issues/10215) | Prototype additive NATS stream adapter | low | queue/queued | app/id, prog | - | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - | 19 (latest 2026-12-07 by developing-today-fleet) |
| [#10235](https://github.com/developing-today/code/issues/10235) | Bounded graph viewer over query pages | low | status/in-progress | app/id, prog | - | 1 | - | - | N | - | 22 (latest 2026-12-07 by developing-today-fleet) |
| [#10236](https://github.com/developing-today/code/issues/10236) | Evaluate query-language options without selecting one by default | low | queue/queued, status/in-progress | app/id, prog | - | 0 | - | - | N | - | 17 (latest 2026-12-05 by developing-today-fleet) |
| [#10267](https://github.com/developing-today/code/issues/10267) | Wire versioned public module exports and verify Rust/TypeScript conformance | normal | queue/blocked, status/blocked | app/id, prog | [#10192](https://github.com/developing-today/code/issues/10192) | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - | 16 (latest 2026-12-03 by developing-today-fleet) |
| [#10284](https://github.com/developing-today/code/issues/10284) | Refine ID/Atlas sequencing as component designs land | normal | status/parked | app/id, prog | - | 0 | - | - | N | - | 20 (latest 2026-12-05 by developing-today-fleet) |
| [#10665](https://github.com/developing-today/code/issues/10665) | id(phase-14 v4 step 4): host trust boundary + operator surface spike (listed, hired, drained mid-work) | normal | status/blocked | app/id, prog | [#10054](https://github.com/developing-today/code/issues/10054) | 0 | - | [#6312](https://github.com/developing-today/code/issues/6312) (O) | N | - | 12 (latest 2026-12-03 by developing-today-fleet) |
| [#10697](https://github.com/developing-today/code/issues/10697) | id(phase-14): hosted worlds v1 P5 — basement-cluster deployment pack | normal | - | app/id, plat | - | 0 | - | - | Y | - | 44 (latest 2026-12-04 by developing-today-fleet) |
| [#12229](https://github.com/developing-today/code/issues/12229) | id: test pkgs/id changes before they merge (batched gate) | high | queue/parked, status/parked | app/id, prog | - | 0 | - | - | Y | - | 75 (latest 2026-12-06 by developing-today-fleet) |
| [#12238](https://github.com/developing-today/code/issues/12238) | plan: results first — priorities and order of work (2026-11-21) | normal | - | rm | - | 0 | - | - | N | - | 10 (latest 2026-12-02 by dezren39) |
| [#12462](https://github.com/developing-today/code/issues/12462) | epic(id): maintenance | low | status/in-progress | app/id | - | 0 | - | - | Y | - | 13 (latest 2026-12-04 by dezren39) |
| [#12819](https://github.com/developing-today/code/issues/12819) | id(phase-14): shells v2 slice 3 — native GA packaging, distribution, and release gate (#6297) | normal | queue/parked, status/parked | prog | - | 0 | - | [#6297](https://github.com/developing-today/code/issues/6297) (O) | N | - | 28 (latest 2026-12-05 by developing-today-fleet) |
| [#12921](https://github.com/developing-today/code/issues/12921) | id: implement capability-change notices — client baseline store, connect-stage comparison, notice surface (#5959 design) | normal | status/in-review | app/id, prog | - | 0 | - | - | Y | - | 24 (latest 2026-12-07 by developing-today-fleet) |
| [#13240](https://github.com/developing-today/code/issues/13240) | ID program — full investigation, design completion & build-out (program tracking) | low | status/in-review | prog | - | 0 | - | [#9106](https://github.com/developing-today/code/issues/9106) (O) | N | - | 14 (latest 2026-12-02 by dezren39) |
| [#13632](https://github.com/developing-today/code/issues/13632) | id: embedded presenter slice 1 — round-panel hello-world presenter (GC9A01 + CST816S, bridge-fed glance card, touch back-channel) | low | status/blocked | app/id, prog, rm | - | 0 | - | - | N | - | 9 (latest 2026-12-05 by developing-today-fleet) |
| [#13643](https://github.com/developing-today/code/issues/13643) | id: embedded presenter slice (Tanmatsu class A) — world presenter as an AppFS app on ESP32-P4 | normal | status/blocked | app/id, prog, rm | - | 0 | - | - | N | - | 7 (latest 2026-12-03 by developing-today-fleet) |
| [#13646](https://github.com/developing-today/code/issues/13646) | id: embedded presenter slice — e-paper presenter (M5Paper class): refresh discipline and ambient-first cards on monochrome e-paper | low | status/blocked | app/id, prog, rm | - | 0 | - | - | N | - | 6 (latest 2026-11-29 by dezren39) |
| [#13647](https://github.com/developing-today/code/issues/13647) | id: embedded presenter slice — rotary-knob input: the knob as a carrier for the touch verb vocabulary (S3-Knob-Touch-LCD-1.8 / P4-Knob-Touch-AMOLED-1.75) | low | status/blocked | app/id, prog, rm | - | 0 | - | - | N | - | 5 (latest 2026-11-29 by dezren39) |
| [#13658](https://github.com/developing-today/code/issues/13658) | story: our own OIDC/SAML/SSO identity provider | high | status/in-progress | app/id, prog, rm | - | 0 | - | - | N | - | 23 (latest 2026-11-29 by dezren39) |
| [#13710](https://github.com/developing-today/code/issues/13710) | impl(id): keyless-custody login — OIDC account-pointer binding and OPAQUE password login over a client-held ID key | high | status/in-progress | app/id | - | 0 | - | - | N | - | 42 (latest 2026-12-06 by dezren39) |
| [#13744](https://github.com/developing-today/code/issues/13744) | id(phase-14): hosted worlds v2 Q2 — restore drills + drill record | low | queue/parked, status/parked | app/id, plat | - | 0 | - | - | N | - | 22 (latest 2026-12-06 by developing-today-fleet) |
| [#13794](https://github.com/developing-today/code/issues/13794) | SAML S2 — conformance: SAMLtest.id validation for the minimal IdP | normal | - | app/id | - | 0 | [#13795](https://github.com/developing-today/code/issues/13795) | - | N | - | 21 (latest 2026-12-03 by developing-today-fleet) |
| [#13795](https://github.com/developing-today/code/issues/13795) | SAML S3 — first real SP onboarding (blocked: consumer to be named) | normal | queue/queued, status/blocked | app/id | [#13794](https://github.com/developing-today/code/issues/13794) | 0 | - | - | N | - | 11 (latest 2026-12-03 by developing-today-fleet) |
| [#13796](https://github.com/developing-today/code/issues/13796) | SAML S4 — doors for SAML + SAML key rollover parity | normal | - | app/id | [#13411](https://github.com/developing-today/code/issues/13411) | 0 | - | - | N | - | 17 (latest 2026-12-06 by developing-today-fleet) |
| [#13816](https://github.com/developing-today/code/issues/13816) | Board theme rendering follow-ups (post-#6163) | normal | status/in-review | app/id | - | 0 | - | - | N | - | 14 (latest 2026-12-02 by developing-today-fleet) |
| [#13880](https://github.com/developing-today/code/issues/13880) | epic(id-apps): ID apps on one graph — URIs, transclusion, typed links, sneakernet bundles, graph display | high | queue/blocked, status/blocked | app/id | [#14037](https://github.com/developing-today/code/issues/14037) | 0 | - | - | N | - | 16 (latest 2026-12-04 by developing-today-fleet) |
| [#14037](https://github.com/developing-today/code/issues/14037) | app(id-apps): the core graph app — Rummager-style organising + Cobweb-style live transclusion over the ID graph | normal | status/in-review | app/id | - | 0 | [#13880](https://github.com/developing-today/code/issues/13880) | - | N | - | 39 (latest 2026-12-06 by dezren39) |
| [#14056](https://github.com/developing-today/code/issues/14056) | id: implement the feature-composition plan — cargo-feature catalogue, named build profiles, Roc composer as a feature (succeeds #5788) | normal | status/parked | app/id | - | 0 | - | - | N | - | 32 (latest 2026-12-04 by developing-today-fleet) |
| [#14862](https://github.com/developing-today/code/issues/14862) | id-world: Rock checkers and chess with weak AI and id-network multiplayer | normal | queue/queued, status/needs-triage | app/id | - | 0 | - | - | N | - | 20 (latest 2026-12-03 by developing-today-fleet) |
| [#14918](https://github.com/developing-today/code/issues/14918) | id: complete serve-proxy protocol after codec and mux-credit slices | normal | queue/parked, status/parked | app/id | - | 0 | - | - | N | - | 37 (latest 2026-12-05 by developing-today-fleet) |
| [#15022](https://github.com/developing-today/code/issues/15022) | id: native GUI client — first Bevy application slice | low | queue/parked, status/parked | app/id | - | 0 | - | - | N | - | 29 (latest 2026-12-05 by developing-today-fleet) |
| [#15056](https://github.com/developing-today/code/issues/15056) | id(phase-14): hub open-worlds ceiling (256) makes the 10x stress tier unreachable in the harness — tier-sized hub limits for world_bench, then re-run | normal | status/in-progress | app/id, prog | - | 0 | - | - | N | - | 38 (latest 2026-12-06 by dezren39) |
| [#15112](https://github.com/developing-today/code/issues/15112) | id-world slice 4 of #14862: three-machine demonstration — Actions serves, Blacksmith and laptop play, one shared artifact | normal | queue/parked, status/blocked | app/id | - | 0 | - | - | N | - | 28 (latest 2026-12-05 by developing-today-fleet) |
| [#15480](https://github.com/developing-today/code/issues/15480) | id(hosted): one authoritative account and binding registry for the hosted ID worker (from #9080) | normal | queue/parked, queue/queued, status/parked | app/id, prog | - | 0 | - | - | N | - | 21 (latest 2026-12-02 by developing-today-fleet) |
| [#15538](https://github.com/developing-today/code/issues/15538) | impl(id): rehome hosted tenant event log and blob references onto per-tenant D1 — D1 retarget of the #15482 tenant-data split (supersedes #15494's Turso target) | normal | queue/queued, status/in-progress | app/id, prog | - | 1 | - | - | N | [PR #20422](https://github.com/developing-today/code/pull/20422) (draft) | 61 (latest 2026-12-06 by developing-today-fleet) |
| [#15577](https://github.com/developing-today/code/issues/15577) | perf(id): add a hub-level fair guest scheduler | normal | queue/parked, status/blocked | app/id | - | 0 | - | - | N | - | 47 (latest 2026-12-05 by developing-today-fleet) |
| [#15950](https://github.com/developing-today/code/issues/15950) | id(phase-14) v3 step 6 follow-up: shared-worlds spike hosted-edge parity run | normal | queue/parked, status/blocked | app/id | - | 0 | [#10054](https://github.com/developing-today/code/issues/10054) | [#10054](https://github.com/developing-today/code/issues/10054) (O) | N | - | 10 (latest 2026-12-06 by developing-today-fleet) |
| [#18039](https://github.com/developing-today/code/issues/18039) | deps(pkgs/id): iroh stack bump (blobs 0.105 / gossip 0.103) blocked until iroh-docs moves — PR #17714 verified non-compiling | normal | status/in-progress | app/id | - | 0 | - | - | N | - | 9 (latest 2026-12-07 by developing-today-fleet) |
| [#18437](https://github.com/developing-today/code/issues/18437) | ID research fan-out: corpus mining, research tracks, aggregation, book expansion, build-out | high | status/needs-triage | app/id | - | 0 | - | - | N | - | 49 (latest 2026-12-07 by developing-today-fleet) |
| [#19350](https://github.com/developing-today/code/issues/19350) | id: many_worlds throughput falls between 400 and 1,000 active worlds after the burn wake fix | normal | status/needs-triage | app/id | - | 0 | - | - | N | - | 9 (latest 2026-12-06 by dezren39) |
| [#19603](https://github.com/developing-today/code/issues/19603) | id: project durable signed boards into native navigation (#7612) | normal | queue/parked, status/triaged | app/id, prog | - | 0 | - | - | N | - | 4 (latest 2026-12-05 by developing-today-fleet) |
| [#19651](https://github.com/developing-today/code/issues/19651) | Add peer-authenticated batch admission for relayed Bridge events | high | queue/queued, status/needs-triage | app/id, prog | - | 0 | - | [#10192](https://github.com/developing-today/code/issues/10192) (O) | N | - | 12 (latest 2026-12-06 by developing-today-fleet) |
| [#19744](https://github.com/developing-today/code/issues/19744) | id: restore routine signed world-surface Chromium and NixOS VM coverage | normal | status/needs-triage | app/id | - | 0 | - | - | N | - | 16 (latest 2026-12-06 by dezren39) |
| [#19800](https://github.com/developing-today/code/issues/19800) | Slice 2 of #19697: hosted Bridge lifecycle admission | high | queue/blocked, status/blocked | app/id, prog | - | 0 | - | [#19697](https://github.com/developing-today/code/issues/19697) (C) | N | - | 26 (latest 2026-12-06 by dezren39) |
| [#19836](https://github.com/developing-today/code/issues/19836) | [C-6305-S2] id: trigger world checkpoints from journal byte growth | normal | queue/parked, status/parked | app/id, prog, plat | - | 0 | - | [#6305](https://github.com/developing-today/code/issues/6305) (C) | N | - | 4 (latest 2026-12-06 by developing-today-fleet) |
| [#19977](https://github.com/developing-today/code/issues/19977) | Scale & performance v4: measure public world-month cost | normal | queue/parked, status/blocked | app/id, prog | - | 0 | [#19978](https://github.com/developing-today/code/issues/19978) | [#6307](https://github.com/developing-today/code/issues/6307) (C) | N | - | 4 (latest 2026-12-06 by developing-today-fleet) |
| [#19978](https://github.com/developing-today/code/issues/19978) | Scale & performance v4: add host-class public-target CI gates | normal | queue/blocked, status/blocked | app/id, prog | [#19977](https://github.com/developing-today/code/issues/19977) | 1 | - | [#6307](https://github.com/developing-today/code/issues/6307) (C) | N | - | 2 (latest 2026-12-05 by developing-today-fleet) |
| [#20152](https://github.com/developing-today/code/issues/20152) | Implement local-only ID tag suggestions through Ollama | low | status/needs-triage | app/id | - | 1 | - | [#6381](https://github.com/developing-today/code/issues/6381) (O) | N | - | 12 (latest 2026-12-06 by developing-today-fleet) |
| [#20312](https://github.com/developing-today/code/issues/20312) | Android client slice 5 follow-up: relay pan/fling as scroll | normal | status/triaged | app/id, prog | - | 0 | - | [#7938](https://github.com/developing-today/code/issues/7938) (O) | N | - | 5 (latest 2026-12-06 by developing-today-fleet) |
| [#20318](https://github.com/developing-today/code/issues/20318) | id(shells v4): package a strict public conformance kit for external shell authors | low | queue/queued | app/id | - | 0 | [#20320](https://github.com/developing-today/code/issues/20320) | [#6299](https://github.com/developing-today/code/issues/6299) (C) | N | - | 11 (latest 2026-12-06 by developing-today-fleet) |
| [#20320](https://github.com/developing-today/code/issues/20320) | id(shells v4): add a portable shell registry listing profile bound to conformance evidence | low | queue/queued | app/id | [#20318](https://github.com/developing-today/code/issues/20318) | 0 | - | [#6299](https://github.com/developing-today/code/issues/6299) (C) | N | - | 3 (latest 2026-12-06 by developing-today-fleet) |
| [#20353](https://github.com/developing-today/code/issues/20353) | id-hosted-worker: provision tenant D1 Workers with verified state transfer | normal | queue/queued | app/id | - | 0 | - | - | N | - | 22 (latest 2026-12-06 by developing-today-fleet) |
| [#20442](https://github.com/developing-today/code/issues/20442) | id nightly full checks lose the runner (shutdown signal) and give no verdict | high | - | app/id | - | 0 | - | - | N | - | 4 (latest 2026-12-06 by dezren39) |
| [#20529](https://github.com/developing-today/code/issues/20529) | id(replication): module-byte transfer + per-module hash verification deferred by PR #4634 is untracked (#806 closed) | normal | queue/queued, status/needs-triage | app/id | - | 0 | - | - | N | - | 1 (latest 2026-12-07 by developing-today-fleet) |

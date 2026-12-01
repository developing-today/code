# High-level roadmap

> **The whole-project view, PM slice — a dated snapshot.** This chapter
> carries the PM book's share of the merged priority list built by the
> Code Book programme (tracker
> [#13905](https://github.com/developing-today/code/issues/13905)): the
> items the PM book owns, in full, and one-line pointers to the items it
> only touches. The census behind it (Census B) was taken on
> **2026-11-23/24**; statuses are as of that census unless a later read
> is named. The merged list itself lives in the
> [Code Book](https://developing-today.github.io/code/code/). Where this
> chapter and a living tracker disagree, the tracker is right and this
> chapter is stale.

This chapter does not replace the [PM stack research and implementation
roadmap](program-roadmap.md), which carries the PM stack's design record
and engineering order, or the [Project Management issue
map](issue-map.md), which carries issue-by-issue membership. This
chapter is the cross-project ranking — where the PM programme's items
sit in the whole project's order, why they sit there, and what their
timing record says. The chapters cross-reference; none duplicates
another.

The merged list is ordered across the whole project: execution
substrate first (fleet), then the physical substrate (lab), then the
data substrate (backups, ingest, storage placement), then search
intelligence (Atlas and ID together), then the ID platform build-out,
then the gateway, PM and fork surfaces, then the record itself. Within
a tier, dependency order wins; ties break on leverage. The merged list
names the PM book as primary book for items **26, 27, 29 and 30** (PM
programme tracker
[#13900](https://github.com/developing-today/code/issues/13900)) — until
this chapter was added (2026-11-30, under
[#17071](https://github.com/developing-today/code/issues/17071)) it was
the one programme book with no high-level roadmap section of its own;
item 30's census text carries the PM section as existing only "via its
tracker". Item numbers below are the merged list's numbers, kept so a
reader can move between books and the Code Book without renumbering.

Types used below: a _capability set_ is a capability set to reach; a
_problem_ is a problem to solve; a _milestone_ is a milestone; a _shift
goal_ is a goal that marks a shift. Status words are the census's: done,
in flight, designed, not started — each with its evidence. Where the
record has no timing, this chapter says so; no date in it is invented.

## Priority override: `priority/critical` `#14866` (Workers + D1 Cloudflare-first emergency)

In the original `2026-11-23` merged-list ordering, PM stack completion sat in **Tier 5** behind execution, physical, data, search, and ID substrates because PM coordinated those tiers rather than blocking them. On `2026-11-25`, **`priority/critical` [#14866](https://github.com/developing-today/code/issues/14866)** (*program: move PM Stack, queues, and all unblocked services to Workers + D1 (Cloudflare-first)*) overrode that pacing assumption:

- **Workers aggregator no-go retired:** `#14866` (alongside [#14107](https://github.com/developing-today/code/issues/14107)) directly overturns the earlier `2026-11-11` design-register decision (P1.12 in [PM stack research and implementation roadmap](program-roadmap.md)) that ruled no-go on moving the aggregator to Cloudflare Workers.
- **Turso `fleet-queue` retention superseded:** CF-2 ([#14942](https://github.com/developing-today/code/issues/14942)) and CF-2b ([#14987](https://github.com/developing-today/code/issues/14987)) cut the live `fleet-queue` plane over to D1, and CF-5e ([#15561](https://github.com/developing-today/code/issues/15561)) moves the push registry tables from `fleet-platform` Turso to D1 — superseding `#13844`'s earlier `"fleet-queue stays on Turso"` boundary.
- **Current execution footprint (`2026-11-30T10:27Z`):** Two of twelve direct sub-issues have closed — CF-1 ([#14941](https://github.com/developing-today/code/issues/14941), closed `2026-11-25`) and CF-8 ([#14948](https://github.com/developing-today/code/issues/14948), closed `2026-11-25`) — leaving **10 open direct slices** (`#14942`–`#14947`, `#14949`–`#14952`) and **6 open follow-on slices** (`#14967`–`#14970`, `#14987`, `#15561`).

## Item 26 — PM stack completion: backlog as derived state, hosted PM, push end-to-end

- **Type:** capability set.
- **Description:** The PM stack finishes its own roadmap: backlog state
  derived from database plus GitHub with markdown as a view, the
  hosted-editions PM service, decision sets v2, and the push path
  (aggregator, Web Push, phone, answer) deployed end-to-end.
- **Status (census 2026-11-23/24):** in flight. Aggregator and console
  are live (29 routes, 21 console views at census); the notify relay is
  built but not deployed, its answer routes unrouted. Decision sets v2
  ([#9335](https://github.com/developing-today/code/issues/9335)) landed
  acceptance and was live-verified 2026-11-13, awaiting close at census.
  Backlog derivation
  ([#5007](https://github.com/developing-today/code/issues/5007))
  carries a verdict of record: correctly blocked on phase ordering — do
  not start yet.
- **Most related:**
  [#13900 — PM programme tracker](https://github.com/developing-today/code/issues/13900)
  · [#9335 — decision sets v2](https://github.com/developing-today/code/issues/9335)
  · [#5007 — backlog derivation](https://github.com/developing-today/code/issues/5007)
  · census trackers
  [#13504](https://github.com/developing-today/code/issues/13504),
  [#9060](https://github.com/developing-today/code/issues/9060),
  [#9078](https://github.com/developing-today/code/issues/9078) · the
  engineering order in the [PM stack research and implementation
  roadmap](program-roadmap.md).
- **Timing:** the decision-sets-v2 live verification (2026-11-13) is the
  one dated milestone the census record carries for this item. No
  completion date is projected in the record, and none is invented here.
- **Ordering rationale:** PM coordinates Tiers 0–4 rather than blocking
  them, and its blocked-on-ordering verdict is respected in this
  ranking.

## Item 27 — OpenCode and OpenChamber forks programme: one shared routing implementation

- **Type:** problem.
- **Description:** Converge the forks' duplicated machinery — AUDIT-7
  Lane 7's top convergence candidate, with quota and routing fixes
  recurring in both forks (249 and 201 titles) — and finish the OpenCode
  2 configuration and plugin migration.
- **Status (census 2026-11-23/24):** in flight. Across the census
  window the forks' work was 66 percent fix-titled — a reactive stream,
  which is itself the finding this item answers. OpenCode 2 work
  ([#730](https://github.com/developing-today/code/issues/730)) was
  active 2026-11-23.
- **Most related:** census trackers
  [#730](https://github.com/developing-today/code/issues/730),
  [#3286](https://github.com/developing-today/code/issues/3286),
  [#1858](https://github.com/developing-today/code/issues/1858),
  [#2841](https://github.com/developing-today/code/issues/2841),
  [#13874](https://github.com/developing-today/code/issues/13874),
  [#1334](https://github.com/developing-today/code/issues/1334).
- **Timing:** OpenCode 2 work was active during the census window
  itself (2026-11-23). No projected dates in the census record.
- **Ordering rationale:** real leverage (one implementation instead of
  two fix streams), but no other census item is blocked on it.

## Item 29 — Design-register burn-down: AUDIT-7 lanes 5 and 6

- **Type:** problem.
- **Description:** Close the design gap the audit measured: 312 issues
  demanding design, of which 111 have a design missing or very simple
  and 121 more deficient or partial — designed as families where the
  audit flags convergence (the Supabase-to-Turso family, the Atlas/ID
  hosted cluster, and
  [#9085](https://github.com/developing-today/code/issues/9085) before
  [#9081](https://github.com/developing-today/code/issues/9081)).
- **Status (census 2026-11-23/24):** in flight. The audit completed
  2026-11-24; the first 28 prioritised design packets plus 2
  continuation packets are live in the queue. The audit's only
  "sufficient" design set in the repo is the pm-orchestration family
  ([#9478](https://github.com/developing-today/code/issues/9478),
  [#9479](https://github.com/developing-today/code/issues/9479),
  [#9443](https://github.com/developing-today/code/issues/9443),
  [#9444](https://github.com/developing-today/code/issues/9444),
  [#9481](https://github.com/developing-today/code/issues/9481)–[#9484](https://github.com/developing-today/code/issues/9484)).
- **Most related:** census trackers
  [#13871](https://github.com/developing-today/code/issues/13871),
  [#13873](https://github.com/developing-today/code/issues/13873),
  [#8986](https://github.com/developing-today/code/issues/8986).
- **Timing:** the audit's completion (2026-11-24) is the dated fact in
  the record; the packets it sequenced carry no projected dates there.
- **Ordering rationale:** designs gate implementation everywhere, but
  the audit already sequenced this work into packets; the merged list
  keeps it visible as one item rather than re-ranking its interior.

## Item 30 — The books and Spaces themselves: Code Book programme completion

- **Type:** milestone.
- **Description:** This programme's own deliverables: the Code Book, the
  Lab Book, per-book high-level roadmap sections in the fleet, Atlas, ID
  and mcpx books (plus PM via its tracker), the Code Space and the Lab
  Space, and the AliExpress hardware-inventory issue.
- **Status (census 2026-11-23/24):** in flight. The fleet, Atlas, ID
  and mcpx books all exist and deploy; the Code Book and Lab Book are
  this programme's remaining book builds; the AliExpress inventory is
  pending Drew's access step (no login attempted by the programme, per
  the tracker). Post-census note: the PM book's own section, carried at
  census only "via its tracker", is this chapter — added 2026-11-30
  under [#17071](https://github.com/developing-today/code/issues/17071)
  (P2-D1).
- **Most related:**
  [#13905 — Code Book programme tracker](https://github.com/developing-today/code/issues/13905)
  · [#13900 — PM programme tracker](https://github.com/developing-today/code/issues/13900).
- **Timing:** no dates in the census record beyond the census itself.
- **Ordering rationale:** last by construction — the record describes
  the work; it does not precede it. Its per-book sections are
  nevertheless the delivery vehicle for this whole list.

## Census B2 updates (2026-11-30)

The merged list was re-censused live on 2026-11-30 (Census B2, Code Book).
This chapter's items changed as follows; the canonical record is the
merged list itself.

- **Item 26:** decision sets v2 (#9335) closed 2026-11-24. The
  Cloudflare-first programme (#14866: move PM Stack, queues, and all
  unblocked services to Workers + D1) is this item's deployment
  substrate and is in flight.
- **Item 27:** the OpenCode 2 plugin-array verdict pass (#3286) closed
  2026-11-25; #730, #1858, #2841, #13874 and #1334 remain open.
- **Item 29:** the design-gaps lane (#13873) closed 2026-11-24, and the
  pm-orchestration family is now closed except #9444 — #9443 closed
  2026-11-30 under the priority-graph remediation.
- **Item 30:** both programme trackers have closed (#13900 on
  2026-11-24, #13905 on 2026-11-26) with the books standing; this
  chapter and the Lab book's issue-map chapter — both missing at census
  — landed 2026-11-30.

## Live GraphQL census detail (`2026-11-30T10:27Z`)

### 26. PM stack completion — backlog as derived state, hosted PM, push end-to-end

- **Type:** capability set · **Code Book Tier:** Tier 5 (currently elevated to immediate execution via `priority/critical` [#14866](https://github.com/developing-today/code/issues/14866)).
- **Description:** Complete the hosted Cloudflare Workers + D1 PM platform, derive backlog state from database plus GitHub with Markdown as a view, run the laptop PM edition cleanly behind `main`, unify push delivery (aggregator, `pm-notify` relay, Web Push, Android app, answer write-back), and resolve the `#1184` coherence tail and multi-board hierarchy (`#9060`).
- **Status (`2026-11-30T10:27Z`):** actively executing under `#14866`.
  - **Settled since the `2026-11-23` census:** Notifications Phase 2 ([#8569](https://github.com/developing-today/code/issues/8569), closed `2026-11-23`), Decision Sets v2 ([#9335](https://github.com/developing-today/code/issues/9335), closed `2026-11-24`), Workers versions deploy standard CF-1 ([#14941](https://github.com/developing-today/code/issues/14941), closed `2026-11-25`), beside-products tunnel tier CF-8 ([#14948](https://github.com/developing-today/code/issues/14948), closed `2026-11-25`), content-addressed media/data plane ([#9084](https://github.com/developing-today/code/issues/9084), closed `2026-11-30`), kept screen copy sealing ([#13501](https://github.com/developing-today/code/issues/13501), closed `2026-11-30`), and edge-recorded decision answer application on return ([#17084](https://github.com/developing-today/code/issues/17084), closed `2026-11-30`).
  - **Active in-flight core:** CF-2 (`#14942`, D1 `fleet-queue` cutover), CF-4 (`#14944`, PM front door + tunnel tier), CF-5c (`#14969`, `pm-service` async tenant store + Worker entry), CF-5e (`#15561`, push registry Turso→D1), CF-10 (`#14950`, `pm-notify` relay + dead-man's switch), Cloudflare hosting migration ([#14107](https://github.com/developing-today/code/issues/14107)), unified push ([#14084](https://github.com/developing-today/code/issues/14084)), and aggregator `main`-freshness ([#14059](https://github.com/developing-today/code/issues/14059)).
  - **Blocked / gated tails:** Multi-board hierarchy and task genealogy ([#9060](https://github.com/developing-today/code/issues/9060)) is blocked by the **hard 100-sub-issue GitHub API cap on [#1184](https://github.com/developing-today/code/issues/1184)** (`5` open + `95` closed sub-issues attached; detaching closed sub-issues is required to unblock parenting). Backlog derivation ([#5007](https://github.com/developing-today/code/issues/5007)) remains natively blocked on `#1744` shared-schema ordering; canonical app store migration (`#3989`, `#6816`) is blocked on provisioning the replacement canonical store ([#15008](https://github.com/developing-today/code/issues/15008)).
- **Most related:** [#14866 Workers + D1 emergency](https://github.com/developing-today/code/issues/14866) (CF-2..CF-12 `#14942`–`#14952`, CF-5a..e `#14967`–`#14970`, `#14987`, `#15561`) · [#14107 Cloudflare hosting migration](https://github.com/developing-today/code/issues/14107) · [#13504 PM platform on Cloudflare](https://github.com/developing-today/code/issues/13504) · [#14084 PM push unification](https://github.com/developing-today/code/issues/14084) · [#14059 aggregator behind main](https://github.com/developing-today/code/issues/14059) · [#1184 coherence epic (100/100 cap)](https://github.com/developing-today/code/issues/1184) · [#9060 multi-board hierarchy](https://github.com/developing-today/code/issues/9060) · [#9078 hosted editions epic](https://github.com/developing-today/code/issues/9078) · [#9079 PM service Workers edition](https://github.com/developing-today/code/issues/9079) · [#5007 backlog derivation](https://github.com/developing-today/code/issues/5007).
- **Timing:** `#14866` opened `2026-11-25` and is the active P0/critical programme; no hard calendar completion dates are projected in the record.
- **Ordering rationale:** Originally ranked in Tier 5 because PM coordinates Tiers 0–4 rather than blocking them, Item 26's Cloudflare Workers + D1 cutover (`#14866`) now runs ahead of general Tier-5 work because it removes laptop single-host fragility and shares the D1 `fleet-queue` cutover with Fleet.

### 27. OpenCode and OpenChamber forks programme — one shared routing implementation

- **Type:** problem · **Code Book Tier:** Tier 5.
- **Description:** Converge duplicated routing, model-pool, credential, and server-control machinery across `developing-today-forks/opencode` and `developing-today-forks/openchamber` (Drew's `#5060` consolidation ruling), restore green CI on both forks, and finish the OpenCode 2 configuration, plugin, and upstream merge-forward migration.
- **Status (`2026-11-30T10:27Z`):** in flight with substantial issue burn-down across both forks since `2026-11-23`.
  - **`developing-today-forks/opencode`:** **18 open issues** (down from `30` on `2026-11-23`; `16` old rows closed including `#2770` closed `2026-11-30`, `4` live issues added: `#1651`, `#2795`, `#2811`, `#2875`). Three issues (`#374`, `#2290`, `#2295`) now carry the `OpenCode 2 fleet migration` milestone, and `#2290` carries a live native `blockedBy` edge on `#2875` (upstream `dev` merge-forward).
  - **`developing-today-forks/openchamber`:** **10 open issues** (down from `30` on `2026-11-23`; `21` old rows closed including `#384`, `#2081`, `#2274`, `#2564`, `#2586`; `1` urgent new CI break added: `#2802`, `opencode-update` blocked by `RouteRulesAdvanced` settings PUT 404).
  - **`developing-today/code` OpenCode platform set:** **21 open** `epic/opencode-platform` issues (`#1234`, `#730`, `#1187`, `#5060`, `#1862`, `#2174`, `#15339`–`#15345`, etc.; `#3286` closed `2026-11-25`), plus cross-repo CI/sync mirrors `#6992` (`pm-dispatch` HTTP 502 daily upstream sync) and `#11711` (mirror of `opencode#2638`), and `#1858` / `#2841` (natively blocked by `#730`).
- **Most related:** [#730 OpenCode 2 config and plugins](https://github.com/developing-today/code/issues/730) · [#1234 opencode-platform epic](https://github.com/developing-today/code/issues/1234) · [#1187 dispatch v1.1](https://github.com/developing-today/code/issues/1187) · [#5060 consolidation ruling](https://github.com/developing-today/code/issues/5060) · [#1334](https://github.com/developing-today/code/issues/1334) · [#1858](https://github.com/developing-today/code/issues/1858) · [#2841](https://github.com/developing-today/code/issues/2841) · [#6992 daily upstream sync 502](https://github.com/developing-today/code/issues/6992) · [#11711 opencode CI mirror](https://github.com/developing-today/code/issues/11711) · [OpenCode and OpenChamber: our forks programme](../opencode-openchamber/index.md) · [The forks programme dependency map](../opencode-openchamber/dependency-map.md).
- **Timing:** active rolling programme; no completion date projected in the record.
- **Ordering rationale:** High maintenance leverage (eliminating two parallel reactive fix streams and restoring fork CI), while no Tier 0–4 substrate item is directly blocked by fork convergence.

### 29. Design-register burn-down — AUDIT-7 lanes 5 and 6

- **Type:** problem · **Code Book Tier:** Tier 6.
- **Description:** Close the design-coverage gap measured by AUDIT-7 across the monorepo's design register, sequence pending design rulings (P2.3 in [PM stack research and implementation roadmap](program-roadmap.md)), and land the `pm-orchestration` design-to-implementation critical path cleanly without orphaned sub-epics.
- **Status (`2026-11-30T10:27Z`):** in flight with major critical-path closures landing on `2026-11-30`.
  - **Umbrella trackers:** AUDIT-7 umbrella ([#13871](https://github.com/developing-today/code/issues/13871)) and design-register epic ([#8986](https://github.com/developing-today/code/issues/8986)) remain OPEN; the initial packet-generation tracker ([#13873](https://github.com/developing-today/code/issues/13873)) closed `2026-11-24`.
  - **`pm-orchestration` component (`70` open title-matched issues):** Two former top critical-path roots closed on `2026-11-30` — `#9443` (closed `2026-11-30T09:12:55Z`, previously blocking 48 transitive issues) and `#9491` (closed `2026-11-30T09:12:45Z`, previously blocking 32 transitive issues). The live top unblocked roots are now **`#9434`** (`51` transitive / `14` direct, max chain depth `16`, design landed via PR `#13341`, open for parent integration), **`#9440`** (`30` transitive / `2` direct, depth `13`, newly promoted after `#9491` closed), and **`#8581`** (`21` transitive / `5` direct, depth `10`, Fleet verb contract v2, `status/parked`).
  - **Hierarchy hygiene gap:** `21` open `pm-orchestration` children remain parented under three already-closed sub-epics (`#9207` [9], `#9203` [7], `#9200` [5]) and require reparenting to open parents under `#9196`.
- **Most related:** [#13871 AUDIT-7 umbrella](https://github.com/developing-today/code/issues/13871) · [#8986 design-register epic](https://github.com/developing-today/code/issues/8986) · [#9196 pm-orchestration epic](https://github.com/developing-today/code/issues/9196) · [#9434](https://github.com/developing-today/code/issues/9434) · [#9440](https://github.com/developing-today/code/issues/9440) · [#8581](https://github.com/developing-today/code/issues/8581) · closed historical trackers [#13873](https://github.com/developing-today/code/issues/13873), [#9443](https://github.com/developing-today/code/issues/9443), [#9491](https://github.com/developing-today/code/issues/9491).
- **Timing:** AUDIT-7 completed `2026-11-24`; ongoing burn-down with no fixed end date.
- **Ordering rationale:** Designs gate downstream implementation everywhere, but AUDIT-7 already sequenced the work into queued packets; keeping Item 29 visible here prevents silent design drift without re-ranking packet interiors.

### 30. The books and Spaces themselves — Code Book programme completion

- **Type:** milestone · **Code Book Tier:** Tier 6.
- **Description:** Maintain the seven mdBooks and their per-book high-level roadmaps, issue maps, and dependency DAGs under one coherent GitHub Pages deployment, keeping every book honest against live code and live GitHub GraphQL state.
- **Status (`2026-11-30T10:27Z`):** initial book builds complete; standing maintenance active.
  - Both initial build trackers are **CLOSED**: [#13900](https://github.com/developing-today/code/issues/13900) (PM Book programme, closed `2026-11-24`) and [#13905](https://github.com/developing-today/code/issues/13905) (Code Book and Lab Book programme, closed `2026-11-26`), as is the unified P0–P3 priority-playbook tracker ([#17071](https://github.com/developing-today/code/issues/17071), closed `2026-11-30` via PR `#17073`).
  - All seven published books deploy to verified subpaths on `developing-today.github.io/code/`:
    - [mcpx high-level roadmap](https://developing-today.github.io/code/program/high-level-roadmap.html) (`/code/` root)
    - [Fleet high-level roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html) (`/code/fleet/`)
    - [Atlas high-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html) (`/code/atlas/`)
    - [ID high-level roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html) (`/code/id/`)
    - [Code Book](https://developing-today.github.io/code/code/) (`/code/code/`)
    - [Lab Book high-level roadmap](https://developing-today.github.io/code/lab/roadmap/high-level-roadmap.html) (`/code/lab/`)
    - Project Management (`/code/pm/` — this book, this chapter at `/code/pm/development/high-level-roadmap.html`)
  - Standing documentation freshness, coverage-ledger updates, and build gates are governed by [Keeping this book current](keeping-this-book-current.md).
- **Most related:** [#13900 PM Book tracker (closed)](https://github.com/developing-today/code/issues/13900) · [#13905 Code Book & Lab Book tracker (closed)](https://github.com/developing-today/code/issues/13905) · [#17071 unified P0–P3 playbook (closed)](https://github.com/developing-today/code/issues/17071) · [Keeping this book current](keeping-this-book-current.md).
- **Timing:** initial programme completed `2026-11-24`–`2026-11-26`; ongoing per-PR maintenance thereafter.
- **Ordering rationale:** Last in the merged list by construction — the documentation record describes and verifies the work rather than blocking substrate delivery, while serving as the navigation surface for the entire repository.

## Cross-linked items — primary in another book

Each entry is one line: the item as this book consumes it, linking to
the primary book's high-level roadmap chapter, where the item is given
in full.

- **1. ID as the universal identity, search, index and access layer**
  — the PM issue-object model was ID-adopted at census; ID's index is
  the substrate the PM census and register read from. [ID high-level
  roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- **2. The estate on Turso** — Turso is the PM programme's own
  substrate (the fleet_queue and agent_state databases). [ID high-level
  roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- **7. Backups and storage automated, one coherent complete backup
  set** — the estate the backup mesh must cover includes the PM
  census's Turso databases. [Atlas high-level
  roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- **9. All repos and all ID objects into Atlas ingestion** — Turso
  queue and PM data are named sources, and the queue/PM corpora had no
  dedicated extractor at census. [Atlas high-level
  roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- **11. Hosted editions in production** — the PM stack is the
  Cloudflare-hosted edition's home system. [Fleet high-level
  roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- **15. Multi-agent parallel development capability** — the PM queue
  is the board the parallel seats work from. [Fleet high-level
  roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- **17. ID product surface — chat, sessions, hosted runtime** — the
  PM register is a sibling surface on the same object model. [ID
  high-level roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- **22. Production fleet platform** — the PM stack runs on the fleet's
  queue and dispatch. [Fleet high-level
  roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- **23. End-state architecture** — the end-state names the PM
  databases' migration onto ID storage. [ID high-level
  roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- **28. Fleet secrets, CA and quota plane** — the PM stack operates the
  quota gatherer and usage hub (register entry P1.8 in this book's
  [program roadmap](program-roadmap.md)); the plane's staged acceptance
  is given in full in Fleet's chapter. [Fleet high-level
  roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)

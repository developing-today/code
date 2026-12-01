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

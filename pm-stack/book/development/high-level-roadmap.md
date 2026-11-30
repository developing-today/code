# High-level roadmap

This chapter is the Project Management Book's section of the
project's merged priority list (census B, gathered 2026-11-23/24
under [#13905](https://github.com/developing-today/code/issues/13905)).
The ordering logic of the whole list, stated once there:
execution substrate first, then the physical substrate, then the
data substrate, then search intelligence, then the ID platform
build-out, then the gateway/PM/fork surfaces, then the record
itself. Within a tier, dependency order wins; ties break on
leverage.

The census assignment for this book (§2 of the census, posted on
the programme tracker
[#13900](https://github.com/developing-today/code/issues/13900)):
**four primary items — 26, 27, 29 and 30 — in full below, and
ten cross-links — ◦1, ◦2, ◦7, ◦9, ◦11, ◦15, ◦17, ◦22, ◦23 and
◦28 — as one-liners carrying the PM angle.** This chapter
cross-references the
[PM stack research and implementation roadmap](program-roadmap.md),
which carries the engineering order, and the
[prioritised issue map and dependency map](issue-map.md), which
carries issue-by-issue membership; it does not duplicate either.
Statuses are as of census B (2026-11-23/24) unless a later read
is named. Timing is from the census record; where the record has
no timing, this chapter says so; no dates are invented anywhere
in it.

## Primary items

### 26. PM stack completion — backlog as derived state, hosted PM, push end-to-end

- **Type:** capability set.
- **Description:** The PM stack finishes its own roadmap:
  backlog state derived from database plus GitHub with markdown
  as a view, the hosted-editions PM service, decision sets v2,
  and the push path (aggregator, Web Push, phone, answer)
  deployed end-to-end.
- **Status:** in flight. Aggregator and console are live (29
  routes, 21 console views at census); the notify relay is built
  but not deployed, its answer routes unrouted. Decision sets v2
  ([#9335](https://github.com/developing-today/code/issues/9335))
  landed acceptance and was live-verified 2026-11-13, awaiting
  close at census. Backlog derivation
  ([#5007](https://github.com/developing-today/code/issues/5007))
  carries a verdict of record: correctly blocked on phase
  ordering — do not start yet.
- **Most related:** trackers
  [#13504](https://github.com/developing-today/code/issues/13504),
  [#9060](https://github.com/developing-today/code/issues/9060),
  [#9078](https://github.com/developing-today/code/issues/9078)
  (the hosted-editions PM service; see also cross-link ◦17);
  [#9335](https://github.com/developing-today/code/issues/9335)
  decision sets v2;
  [#5007](https://github.com/developing-today/code/issues/5007)
  backlog derivation.
- **Timing:** #9335's acceptance landed and was live-verified
  2026-11-13; at census it awaited close only. #5007 has no
  start date — its verdict of record is "correctly blocked on
  phase ordering". No projected completion date in the record.
- **Ordering rationale:** PM coordinates Tiers 0–4 rather than
  blocking them, and its blocked-on-ordering verdict is
  respected in this ranking.

### 27. OpenCode and OpenChamber forks programme — one shared routing implementation

- **Type:** problem.
- **Description:** Converge the forks' duplicated machinery —
  AUDIT-7 Lane 7's top convergence candidate, with quota and
  routing fixes recurring in both forks (249 and 201 titles) —
  and finish the OpenCode 2 configuration and plugin migration.
  This book carries the programme's own treatment in
  [OpenCode and OpenChamber: our forks programme](../opencode-openchamber/index.md).
- **Status:** in flight. Across the census window the forks'
  work was 66 percent fix-titled — a reactive stream, which is
  itself the finding this item answers. OpenCode 2 work
  ([#730](https://github.com/developing-today/code/issues/730))
  was active 2026-11-23.
- **Most related:**
  [#730](https://github.com/developing-today/code/issues/730),
  [#3286](https://github.com/developing-today/code/issues/3286),
  [#1858](https://github.com/developing-today/code/issues/1858),
  [#2841](https://github.com/developing-today/code/issues/2841),
  [#13874](https://github.com/developing-today/code/issues/13874),
  [#1334](https://github.com/developing-today/code/issues/1334).
- **Timing:** OpenCode 2 work was active 2026-11-23. No
  projected dates in the record.
- **Ordering rationale:** real leverage (one implementation
  instead of two fix streams), but no other census item is
  blocked on it.

### 29. Design-register burn-down — AUDIT-7 lanes 5 and 6

- **Type:** problem.
- **Description:** Close the design gap the audit measured: 312
  issues demanding design, of which 111 have a design missing
  or very simple and 121 more deficient or partial — designed
  as families where the audit flags convergence (the
  Supabase-to-Turso family, the Atlas/ID hosted cluster, and
  [#9085](https://github.com/developing-today/code/issues/9085)
  before [#9081](https://github.com/developing-today/code/issues/9081)).
- **Status:** in flight. The audit completed 2026-11-24; the
  first 28 prioritised design packets plus 2 continuation
  packets are live in the queue. The audit's only "sufficient"
  design set in the repo is the pm-orchestration family
  ([#9478](https://github.com/developing-today/code/issues/9478),
  [#9479](https://github.com/developing-today/code/issues/9479),
  [#9443](https://github.com/developing-today/code/issues/9443),
  [#9444](https://github.com/developing-today/code/issues/9444),
  [#9481](https://github.com/developing-today/code/issues/9481)–[#9484](https://github.com/developing-today/code/issues/9484)).
- **Most related:**
  [#13871](https://github.com/developing-today/code/issues/13871),
  [#13873](https://github.com/developing-today/code/issues/13873),
  [#8986](https://github.com/developing-today/code/issues/8986).
- **Timing:** AUDIT-7 was filed 2026-11-23 ~17:56 CST
  ([#13871](https://github.com/developing-today/code/issues/13871));
  Lane 6 completed 2026-11-24T00:38Z with 30 packets live. No
  completion date in the record.
- **Ordering rationale:** designs gate implementation
  everywhere, but the audit already sequenced this work into
  packets; the merged list keeps it visible as one item rather
  than re-ranking its interior.

### 30. The books and Spaces themselves — Code Book programme completion

- **Type:** milestone.
- **Description:** This programme's own deliverables: the Code
  Book, the Lab Book, per-book high-level roadmap sections in
  the fleet, Atlas, ID and mcpx books (plus PM via its
  tracker), the Code Space and the Lab Space, and the
  AliExpress hardware-inventory issue.
- **Status:** in flight. The fleet, Atlas, ID and mcpx books
  all exist and deploy; the Code Book and Lab Book are this
  programme's remaining book builds; the AliExpress inventory
  is pending Drew's access step (no login attempted by the
  programme, per the tracker). Later read, named: the merged
  list recorded this book's high-level section as carried via
  its tracker
  ([#13900](https://github.com/developing-today/code/issues/13900))
  rather than written — this chapter is that section, and
  closes the PM remainder of this item's per-book sections.
- **Most related:** programme tracker
  [#13905](https://github.com/developing-today/code/issues/13905);
  this book's tracker
  [#13900](https://github.com/developing-today/code/issues/13900).
- **Timing:** the programme's directive is dated 2026-11-23
  ~18:43 CST. No completion date in the record.
- **Ordering rationale:** last by construction — the record
  describes the work; it does not precede it. Its per-book
  sections are nevertheless the delivery vehicle for this whole
  list.

## Cross-linked items — primary in another book

Each entry carries the PM angle from the census assignment; the
primary treatment lives in the named book's own high-level
roadmap section. The full merged list lives in the
[Code Book](https://developing-today.github.io/code/code/priorities/the-merged-list.html).

- **◦1. Fleet queue, claim and placement correctness** (fleet;
  [Fleet chapter](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html))
  — the queue is the substrate this stack coordinates through:
  backlog state, claim honesty and dispatch all read from it.
- **◦2. Containerised build and compile systems — in the
  cluster and in Actions** (fleet;
  [Fleet chapter](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html))
  — the central compile coordinator's dedicated topic section
  in the fleet book is this programme's to write, per the
  boundary recorded on
  [#13900](https://github.com/developing-today/code/issues/13900).
- **◦7. Backups and storage automated, minimal duplication,
  one coherent complete backup set** (atlas) — the estate this
  item must cover is the PM census: 50 Turso databases and 22
  workers, censused by this programme.
- **◦9. All repos and all ID objects into Atlas ingestion —
  full source coverage** (atlas) — Turso queue and PM data are
  named sources; the queue/PM corpora have no dedicated
  extractor yet.
- **◦11. Storage placement settled — Turso-to-D1 programme and
  Atlas D1 hot cache** (atlas) — the migration audit and
  programme is
  [#13844](https://github.com/developing-today/code/issues/13844),
  item 2 of this book's [issue map](issue-map.md); its decisions
  name three stores owned end to end by the PM stack's Workers.
- **◦15. ID apps on one graph — URIs, transclusion, typed
  links, graph display** (id) — the boards lineage runs through
  this stack's surfaces.
- **◦17. Tunnels to spin up ID servers dynamically — hosted
  worlds and hosted editions** (id) — the hosted-editions PM
  service
  ([#9078](https://github.com/developing-today/code/issues/9078))
  is one of the editions this item stands up.
- **◦22. Dynamic Android platform — many apps, push, touch,
  GPS, driver scope** (id) — this stack's Web Push path
  (aggregator, Web Push, phone, answer; item 26 above) is the
  working reference for push.
- **◦23. Service-worker offline and local-first web apps**
  (id) — the PM console is the second web surface this item's
  pattern must hold for.
- **◦28. Fleet secrets, CA and quota plane — the trust and
  capacity layer** (fleet;
  [Fleet chapter](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html))
  — admission policy on the quota plane is pm-stack-owned; this
  book's LLM-plans chapters carry the quota doctrine.

# Project Management

The Project Management stack (the PM stack) is the project's own coordination
surface: the services that turn fleet state — queue, quota, issues, decisions
— into pages a human can act on and notifications a phone can answer. Its
parts, per the PM census of 2026-11-23:

- **The aggregator** reads fleet, queue and GitHub state and serves it as
  JSON and pages: live needs-you and quota panels first (PRs #892, #900,
  #901, #920 in W43), growing to 29 routes and 21 console views at census.
- **The console** is the operator's web surface over the aggregator.
- **pm-dispatch** launches and enqueues work into the fleet queue; it was
  built and deployed 2026-10-30.
- **The notify path** — aggregator to Web Push to phone to answer — is the
  stack's end-to-end test of whether the project can reach Drew and take his
  answer back into the queue.
- **The estate it watches:** the PM census live-verified 50 Turso databases
  and 22 Cloudflare Workers on 2026-11-23. That census is the estate of
  record for the storage-placement item (merged-list item 11) and the backup
  item (item 7).

Costs live in the PM book, by Drew's ruling of 2026-11-23, and are covered
lightly there: monthly usage across the core quotas (Workers, Turso, each
LLM provider), pay-as-you-go spend covered separately, and plan arrangements
covered as existing without detail. This book does not reproduce cost
figures.

## Current state (2026-11-30T11:28Z)

- **Active P0 emergency (`#14866`):** the Cloudflare-first Workers + D1
  cutover (`priority/critical`) retires PM-Stack's earlier Workers no-go and
  reshapes hosted PM, queue, and storage placement across Tiers 0, 2, and 5.
- **Live issue census (`2026-11-30T11:28Z`):** `PR-06`'s `10:27Z` census
  recorded **238 Core / 285 Broad PM-Stack** open issues (`161` strict
  `epic/pm-stack`, `170` `app/pm-stack` live at `11:28Z`, plus post-`10:27Z`
  unlabelled follow-ons `#17145` and `#17163`). Former blockers and trackers
  `#13900`, `#9335`, `#9443`, `#9491`, and `#9084` have closed; active
  high-priority tracks include `#14048`, `#14059`, `#14084`, and `#14107`.
- **Hierarchy cap (`#1184`):** `#1184` remains at GitHub's hard `100/100`
  sub-issue cap (`5` open / `95` closed), blocking sub-issue linking under
  `#9060` until closed children are detached (Playbook `P3.1`).
- The aggregator and console are live. The notify relay is built but not
  deployed: its answer routes are unrouted, recorded as disagreement D5 in
  the PM survey.
- Completion is merged-list item 26, in flight. Backlog derivation (`#5007`)
  remains correctly gated on phase ordering — do not start yet. Decision
  sets v2 (`#9335`) closed on 2026-11-24.
- The PM stack is also the forks programme's home in this book's map: the
  OpenCode/OpenChamber convergence item (item 27) is carried as a liftable
  section of the PM book. See [The OpenCode and OpenChamber
  forks](forks.md).

## Where its detail lives

- Book: the [Project Management book](https://developing-today.github.io/code/pm/) —
  **live** at `/code/pm/` (59 chapters, sources at `pm-stack/book/`).
- This programme's slice: the PM book's [high-level
  roadmap](https://developing-today.github.io/code/pm/development/high-level-roadmap.html)
  carries items 26, 27, 29 and 30 in full; live issue tracking and the
  Workers + D1 reversal live in the [PM issue
  map](https://developing-today.github.io/code/pm/development/issue-map.html)
  and [programme roadmap](https://developing-today.github.io/code/pm/development/program-roadmap.html).
- Programme trackers: [#13900](https://github.com/developing-today/code/issues/13900)
  (PM-BOOK build tracker, closed 2026-11-24); platform tracker
  [#13504](https://github.com/developing-today/code/issues/13504).
- Merged-list items: 26, 27, 29 and 30 are PM-primary; PM also carries
  cross-links to items 1, 2, 7, 9, 11, 15, 17, 22, 23 and 28.

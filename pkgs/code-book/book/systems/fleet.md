# Fleet

Fleet is one multicall binary for the fleet's tools: a single executable that
behaves as many different programs depending on the name it is invoked under
and the first argument it is given. Invoked as `fleet`, it dispatches to one
of twelve domains — the work queue, secrets, placement and remote dispatch,
the session proxy, the message bridge, agent enrolment, search, the GitHub
passthrough, shell access, the laptop-agent client, and the dispatch clients.
Invoked under an alias name such as `repo-queue` or `secrets-broker`, it
routes straight into the corresponding domain. There is one binary to build,
install and keep current on every machine the fleet runs on.

Fleet exists because each fleet tool used to re-solve the same four problems:
a shared work queue where work is claimed by exactly one worker under a
time-limited lease; secrets resolved by name from a resident broker instead
of a 10–40 second vault call per lookup; remote build placement decided from
live capacity data across GitHub Actions copies of the fleet repositories;
and agent coordination — a mailbox, enrolment, a health check, and one rule
(the intake ladder) for what an agent works on next.

## Current state (2026-11-30T11:28Z)

- **Active P0 emergency (`#14866`):** Cloudflare-first Workers + D1 cutover
  (`priority/critical`, 12 sub-issues) is actively shifting live queue and
  hosted coordination onto D1 (`#14941`/`#14948` closed; `#14942`, `#14987`,
  and unlabelled `fleet-hosted` follow-on `#17168` open).
- **Live issue census (`2026-11-30T11:28Z`):** **184** strict 9-label open
  issues = **114 Fleet Platform + 70 `pm-orchestration`** (reconciling
  `PR-04`'s `10:27Z` snapshot of `185` after `#17074` closed at `11:01Z`),
  plus **10** open issues in sister repo `dezren39/fleet` (`#35–#39`, `#87`,
  `#88`, `#127`, `#128`, `#133`, after `#144` closed at `10:27:28Z`) and
  `0` in `developing-today/fleet` (`hasIssuesEnabled: false`).
- **Top native graph roots:** `#9434` (`14` direct / `51` transitive
  dependents, PR `#13341` merged) and parked root `#8581` (`5` direct / `21`
  transitive, awaiting owner decision) remain open; former high-fan-out roots
  `#9443` and `#9491` both closed on `2026-11-30T09:12Z`.
- The queue is the project's execution substrate and its correctness work is
  merged-list item 1: substantially landed on the original broker line
  (repair verb PR `#13218`, `#13091`, `#13146`, `#13191`, `#12236`, `#4986`
  closed) and now executing the `#14866` D1 hosted queue cutover.
- Any enrolled agent, of any kind, can claim any queue job under any name —
  the lane ruling implemented 2026-11-22 (`#12544`, PR `#12558`) and verified
  live.
- **Item 28 S3 deadline elapsed:** the quota plane's first seven-day
  observation interval (**`2026-11-30T02:30:06.420Z`**) **has elapsed** (~9
  hours before Census B2) and awaits weekly-review execution on `#13591`
  alongside `#12694` and `#9155` (`#5504` and `#13081` closed).

## Where its detail lives

- Book: the [Fleet book](https://developing-today.github.io/code/fleet/) —
  86 chapters, sources at `pkgs/fleet/book/`.
- Canonical issue map: the Fleet book's [programme issue
  map](https://developing-today.github.io/code/fleet/operations/program-issue-map.html)
  (consolidated single source separating Fleet Platform from
  `pm-orchestration`).
- This programme's slice: the Fleet book's [high-level
  roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
  carries fleet's share of the merged list (items 1, 2, 3 and 28 in full).
- Programme tracker: [#13272](https://github.com/developing-today/code/issues/13272).
- Merged-list items: 1, 2, 3 and 28 are fleet-primary; fleet also carries
  cross-links to items 6, 7, 9, 14, 17, 19, 25, 26, 27, 29 and 30.

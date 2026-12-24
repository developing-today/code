# Tracker refresh

- Status: draft
- Roadmap item: [`ROADMAP.md`](../../ROADMAP.md), all projects
- Design: none needed
- Issues: #12238, #12231, #21916

## Goal

GitHub's trackers say the same thing as the roadmaps: every open tracker has a place in the order, a next step and the labels that make it findable.

Read on 2026-12-24 from the 84 open issues that carry `epic`, `meta/epic` or `kind/tracker`, or are titled as an epic. The session that wrote this could push a branch but had no write access to issues, so the issue changes below are listed here and have not been made.

## Scope

In: the 84 trackers and the labels that carry the order.

Out: the bands. All 84 have exactly one, several were validated by a lane in December, and none is changed here. Also out: the 724 open issues of 2,259 that carry no `priority/*` label at all. Every open issue is meant to have one ([priority model](../../doc/agents/priority-model.md)); that is a triage sweep of its own.

## Steps

1. **Reopen #12231.** It was closed by a closing keyword in PR #18345, whose text said it did not close it. The audit stood at 8 of 9 and `id/v0.12.0` is untagged. Done when: it is open and carries `now`.
2. **Set the order labels.** Add `now` to #6797, #14942, #27652, #13843 and #12231. Add `next` to #8479, #14945, #9077, #8625 and #9106. #12229 has `now` already, and #1184 and #1047 have `next`. Done when: a search for each label returns that list.
3. **Replace the text of #12238** with [the text below](#text-for-12238). Done when: its Now list matches `ROADMAP.md`.
4. **Let a full `id` run on main finish.** `id-check.yml` puts every dispatch on main in one concurrency group with `cancel-in-progress: true`, and the fleet dispatches a new run about once an hour or two. 8 of the last 12 runs ended cancelled. Record it on #21916 and #29429, and either stop dispatching while one is running or give dispatches their own group, as scheduled runs have. Done when: three dispatched runs in a row reach a verdict.
5. **Add the missing labels** in the register's last column. Done when: every tracker outside "Fold" has an `app/` label, or an `area/` label where no app fits, and none lacks an effort size except the standing ones.
6. **Fold the six trackers** in the last table, by a person or a merged PR, since automation does not close issues (#10136). Done when: each is closed with a pointer or has a parent.
7. **Give the trackers without one a finish line.** #11967, #12538, #25896, #25987 to #25992 and #27622 state no done check for the whole. For the focus waves and #27622: every child is closed, or closed as not planned with a reason. For #11967: BA-W01 to BA-W08 are closed on their own gates. For #25896: the issue series filed from its design is closed and nothing live is outside controlled deploy. #12538 is folded instead. Done when: each body has a Definition of done section.

## Register

Bands and child counts are GitHub's own on 2026-12-24.

### Now

| Tracker                                                                    | Band   | Children closed | Next                                                                        | Labels to add                       |
| -------------------------------------------------------------------------- | ------ | --------------- | --------------------------------------------------------------------------- | ----------------------------------- |
| #8976 main-broken — main-branch CI failure reports                         | high   | 33 of 34        | Link the five open main-broken issues as children; the last batch is closed | `roadmap/fleet-health`              |
| #8988 storage program — backups, cold store, and disk headroom             | normal | 9 of 11         | Laptop at 2.1% free: #6797                                                  | `roadmap/fleet-health`              |
| #14866 move PM Stack, queues, and all unblocked services to Workers + D1 … | high   | 15 of 29        | #22556, then #14987 and #14945                                              | `roadmap/infra-independence` `epic` |
| #1233 queue fleet reliability — lane workers for every queue, certified …  | high   | 6 of 7          | #17145, waiting on the laptop                                               | `app/fleet` `roadmap/fleet-health`  |
| #8990 fleet tool — one door for coordination, mirroring, and backups       | high   | 8 of 16         | #8583: the outage and recovery drill                                        | `app/fleet` `roadmap/fleet-health`  |

### Next

| Tracker                                                                       | Band   | Children closed | Next                                                          | Labels to add                                               |
| ----------------------------------------------------------------------------- | ------ | --------------- | ------------------------------------------------------------- | ----------------------------------------------------------- |
| #8983 Atlas program — unified search and memory index over every corpus       | high   | 61 of 82        | #8479, then #8625                                             | `app/atlas`                                                 |
| #13658 our own OIDC/SAML/SSO identity provider                                | high   | none            | #9077: link and unlink, and one account through several doors | none                                                        |
| #9196 PM Stack & Fleet orchestration — priority, dispatch, and work-item …    | high   | 7 of 33         | 33 children, 7 closed; the children hold the work             | `roadmap/pm-stack` `effort/l`                               |
| #9155 Fleet CA, credentials & secrets — v0.3 design mill (Summit build-out)   | high   | 3 of 17         | #9160 provider results, then #9163                            | `roadmap/fleet-health` `effort/l`                           |
| #1334 pool & routing intelligence — lanes everywhere, live dispatch + …       | high   | 12 of 18        | #1187                                                         | `app/fleet` `roadmap/fleet-health` `epic`                   |
| #12694 Stage 3 — predictive, self-tuning quota operations                     | high   | 2 of 3          | The one child still open                                      | `app/fleet` `roadmap/fleet-health` `epic`                   |
| #9568 Reporting architecture — event-driven reporting, quota forecasting, …   | high   | 1 of 10         | #9570                                                         | `roadmap/pm-stack` `effort/l`                               |
| #10136 pm stack: close authority — automation must never close an issue       | high   | 6 of 8          | Eight issues closed with open children, #1234 with 19         | `roadmap/pm-stack`                                          |
| #9106 ID/Atlas extensible primitives, federation, namespaces — major design … | normal | 6 of 20         | The remaining rows in sequence, from #10192                   | `roadmap/id-program` `effort/l`                             |
| #1184 PM stack coherence - single-URL, fresh data, triage-able, hierarchical  | normal | 11 of 20        | #1182, then #14059                                            | `roadmap/pm-stack`                                          |
| #13504 PM platform on Cloudflare: what is left                                | normal | 3 of 5          | #13496, #13503                                                | `roadmap/pm-stack`                                          |
| #8991 pool routing — pool intelligence, live dispatch, and routing control    | normal | 5 of 6          | Fold into #1334 or say how the two differ                     | `app/fleet` `roadmap/fleet-health`                          |
| #1047 SaaS/cloud services completion — v2 live collectors, daily console …    | normal | 8 of 12         | 4 of 12 children open                                         | `roadmap/pm-stack`                                          |
| #8993 mcpx — one canonical MCP gateway and server parity                      | normal | 6 of 8          | #26822                                                        | `app/mcpx` `roadmap/infra-independence`                     |
| #1080 hardware inventory & first-node selection                               | normal | 1 of 5          | Hands: the inventory                                          | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1083 basement power & space                                                  | normal | 1 of 4          | Hands: power and space                                        | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1091 cloud extension (OCI free fleet & egress offload)                       | normal | 1 of 2          | The one child still open; not blocked                         | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #25896 unified PM/ID platform + fleet deploy/release system                   | low    | 8 of 8          | #28198, #28199                                                | `app/deploy` `roadmap/infra-independence` `effort/l` `epic` |

### Later

| Tracker                                                                        | Band   | Children closed | Next                                                            | Labels to add                                               |
| ------------------------------------------------------------------------------ | ------ | --------------- | --------------------------------------------------------------- | ----------------------------------------------------------- |
| #18437 ID research fan-out: corpus mining, research tracks, aggregation, …     | high   | 1 of 81         | 80 of 81 children open; pick from its December 10 order         | `roadmap/id-program`                                        |
| #6312 id: Phase 14 — hosted, federated, local-first (plan of record)           | normal | 29 of 40        | v3 and v4 outlines                                              | `roadmap/id-program`                                        |
| #20785 Spec-gen producer programme — work fitted to a no-compile, …            | normal | 8 of 23         | #20793, then #27631                                             | none                                                        |
| #27622 bounded deterministic codec, wire-format, and parser conformance test … | normal | none            | #27631                                                          | `app/id` `roadmap/id-program`                               |
| #23602 ID Midway 5/8 · Console platforming and exploration — eight Roc games   | normal | none            | 9 boxes open                                                    | `roadmap/id-program`                                        |
| #23605 ID Midway 8/8 · Large simulations and strategy — eight Roc games        | normal | none            | 7 boxes open                                                    | `roadmap/id-program`                                        |
| #9078 hosted editions — PM service, ID service, and fleet tool as workable …   | normal | 12 of 16        | 4 of 16 children open                                           | `roadmap/infra-independence`                                |
| #9109 Part C — Atlas-facing: storage economics, benchmarks, ID search, …       | normal | 6 of 8          | 2 of 8 children open                                            | `roadmap/id-program`                                        |
| #6018 atlas ingestion program: semi-automated updates, versioning, …           | normal | none            | File its children as sub-issues; it has none                    | `app/atlas`                                                 |
| #6666 atlas shard consumer: serve-mode (fleet serve search role) and #5668 …   | normal | 0 of 4          | 4 children open                                                 | none                                                        |
| #13926 Multi-transport reach — any protocol as a carrier                       | normal | 0 of 1          | The one child still open                                        | `app/fleet` `roadmap/infra-independence` `epic`             |
| #11967 Bedside & Away program                                                  | normal | 0 of 9          | #9365                                                           | none                                                        |
| #9399 pool & effort system — effort tiers per pool, OpenChamber category …     | normal | 16 of 18        | 2 of 18 children open                                           | `roadmap/fleet-health` `effort/l` `epic`                    |
| #8985 GitHub and dynamic compute — rulesets, CI capacity, and elastic …        | normal | 23 of 43        | 20 of 43 children open                                          | `app/fleet` `roadmap/fleet-health`                          |
| #8986 design register — every design tracked, boarded, and monitored           | normal | 10 of 23        | 13 of 23 children open                                          | `roadmap/pm-stack`                                          |
| #8987 Turso + Cloudflare integration — databases, edge, gateway, and DNS       | normal | 8 of 13         | 5 of 13 children open                                           | `app/fleet` `roadmap/infra-independence`                    |
| #8992 fleet apps — GitHub Apps registry, permissions, and org coverage         | normal | 1 of 2          | See #8886 below                                                 | `app/fleet` `roadmap/fleet-health`                          |
| #5765 deployment architecture — services layer + deploy tool (tracking)        | normal | 1 of 2          | #15827, #5772                                                   | `app/deploy` `roadmap/infra-independence` `effort/l` `epic` |
| #1817 Basement Talos/Cozystack cluster program                                 | normal | 4 of 9          | Programme home; waits on #1080 and #1083                        | `app/lab-cluster` `roadmap/lab-cluster` `epic`              |
| #6066 home lab build-out — racking, switches, edge routing, mesh Wi-Fi, …      | normal | 0 of 4          | Hands: racking and switches                                     | `app/lab-cluster` `roadmap/lab-cluster` `effort/l` `epic`   |
| #1085 storage assembly & design validation                                     | normal | none            | Waits on #1080 and #1083                                        | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1086 TALM + Talos bootstrap                                                   | normal | 1 of 1          | Waits on #1080 and #1083                                        | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1087 Cozystack platform                                                       | normal | 0 of 1          | Waits on #1080 and #1083                                        | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1088 platform services                                                        | normal | none            | Waits on #1080 and #1083                                        | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1090 observability, backup & recovery                                         | normal | none            | Waits on #1080 and #1083                                        | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1081 firmware / BIOS / BMC audit & standardization                            | normal | 0 of 4          | Waits on #1080                                                  | `app/lab-cluster` `roadmap/lab-cluster`                     |
| #1092 first workload - the ID app                                              | normal | none            | Waits on the platform                                           | `roadmap/lab-cluster`                                       |
| #25987 Focus Wave: Roc Puzzle & Tabletop Games                                 | low    | 37 of 55        | 18 children open                                                | none                                                        |
| #25988 Focus Wave: Roc Arcade & Sim Games                                      | low    | 31 of 44        | 13 children open                                                | none                                                        |
| #25989 Focus Wave: Roc Everyday & Maker Utilities                              | low    | 65 of 72        | 7 children open                                                 | none                                                        |
| #25990 Focus Wave: Web & Explorer Quick UX Wins                                | low    | 31 of 49        | 18 children open                                                | none                                                        |
| #25991 Focus Wave: Launchpad Android & Player Polish                           | low    | 20 of 29        | 9 children open                                                 | none                                                        |
| #25992 Focus Wave: Roc Substrate, Shared Libraries & App Completion            | low    | 10 of 30        | 20 children open                                                | none                                                        |
| #12950 fleet orchestration & dispatch — F4 design family (tracking home)       | low    | 10 of 17        | 7 of 17 children open                                           | `app/fleet` `roadmap/fleet-health` `effort/l`               |
| #12951 decisions system — P2 design family (tracking home)                     | low    | 0 of 1          | #8831                                                           | `roadmap/pm-stack` `effort/l`                               |
| #8989 SaaS service — ID, Atlas, and fleet as a managed service                 | low    | 4 of 4          | #1111                                                           | `app/fleet` `roadmap/infra-independence`                    |
| #3142 Long-term: migrate the pm stack into Supabase — refactor component …     | low    | 1 of 4          | Check against #14866: D1 has since been chosen for these stores | `app/pm-stack` `roadmap/pm-stack` `effort/l`                |
| #1888 mcpx docs: the book -- overview, manual and compendium (tracker)         | low    | 0 of 1          | #1890 first                                                     | `app/mcpx` `roadmap/infra-independence` `effort/l`          |
| #1890 mcpx docs: site platform -- generator, GitHub Pages, subdomain, agent …  | low    | none            | #1943                                                           | `app/mcpx` `roadmap/infra-independence` `effort/l`          |
| #1093 ESP32 wing                                                               | low    | none            | Side project, parked                                            | `app/lab-cluster` `roadmap/lab-cluster`                     |

### Standing

| Tracker                                                                        | Band   | Children closed | Next                                                       | Labels to add                           |
| ------------------------------------------------------------------------------ | ------ | --------------- | ---------------------------------------------------------- | --------------------------------------- |
| #12238 results first — priorities and order of work (2026-11-21)               | normal | none            | The index of this order. New text is below                 | none                                    |
| #7079 Closure audit: every closed issue/PR verified; unmerged branches + …     | normal | 1 of 1          | The closure audit; reopening #12231 is one of its findings | `app/fleet` `roadmap/fleet-health`      |
| #13871 Audit programme: seven-lane review of PRs, issues and designs …         | normal | none            | The seven audit lanes                                      | `app/fleet` `roadmap/fleet-health`      |
| #12457 maintenance                                                             | low    | 2 of 3          | Recurring upkeep                                           | none                                    |
| #12458 maintenance                                                             | low    | 9 of 11         | Recurring upkeep                                           | `roadmap/pm-stack`                      |
| #12459 maintenance                                                             | low    | 8 of 8          | Recurring upkeep                                           | `roadmap/infra-independence`            |
| #12460 maintenance                                                             | low    | 16 of 22        | Recurring upkeep                                           | `roadmap/fleet-health`                  |
| #12461 maintenance                                                             | low    | 0 of 1          | Recurring upkeep                                           | `roadmap/lab-cluster`                   |
| #12462 maintenance                                                             | low    | 9 of 9          | Recurring upkeep                                           | `roadmap/id-program`                    |
| #8978 daily maintenance — recurring daily innovation & flake-sync reports      | low    | 11 of 15        | Recurring reports                                          | `app/fleet` `roadmap/fleet-health`      |
| #8979 scheduled tasks — recurring Scheduled Bolt / Palette / Suggestions …     | low    | 31 of 34        | Recurring reports                                          | `app/fleet` `roadmap/fleet-health`      |
| #13240 ID program — full investigation, design completion & build-out …        | low    | none            | Programme home                                             | `app/id` `roadmap/id-program`           |
| #13241 Atlas program — full investigation, next-steps design & build-out …     | low    | none            | Programme home                                             | `app/atlas`                             |
| #13264 mcpx program — full-investigation prompt: design completion & …         | low    | 3 of 3          | Programme home                                             | `app/mcpx` `roadmap/infra-independence` |
| #13272 fleet program: full investigation, next-steps design & build-out prompt | low    | none            | Programme home                                             | `app/fleet` `roadmap/fleet-health`      |

### Fold into another tracker

| Tracker                                                                   | Band   | Children closed | Next                                                                      | Labels to add                            |
| ------------------------------------------------------------------------- | ------ | --------------- | ------------------------------------------------------------------------- | ---------------------------------------- |
| #13879 AUDIT-7 Lane 4 — MERGED-PR-AUDIT: merged PRs since 2026-10-23 vs … | normal | none            | At the 2,500-comment ceiling. #26732 carries it on                        | `app/fleet` `roadmap/fleet-health`       |
| #12538 Fleet unification slices (#8581 #8583 #8584)                       | normal | none            | #8581 and #8584 are closed; only #8583 is left and it is tracked itself   | `roadmap/fleet-health`                   |
| #13844 Turso-to-D1 migration audit + programme                            | normal | none            | Same move as #14866; keep the audit as a record and make it a child there | `app/fleet` `roadmap/infra-independence` |
| #8886 fleet GitHub Apps — permission parity, org coverage, registry       | low    | none            | No open children, and already a child of #8992                            | `app/fleet` `roadmap/fleet-health`       |
| #7297 Unowned PR batch from branch disposition (2026-11-07)               | low    | none            | A one-off batch from 2026-11-07. Move whatever is still open to #14166    | `app/fleet` `roadmap/fleet-health`       |
| #8324 Scheduled Suggestions — developing-today/code                       | low    | none            | One scheduled run's own issue, not a programme; belongs under #8979       | `app/fleet` `roadmap/fleet-health`       |

## Text for #12238

```markdown
The order of work across the repository, as set on 2026-12-24. The living documents are [`ROADMAP.md`](https://github.com/developing-today/code/blob/main/ROADMAP.md) and the project roadmaps under `planning/roadmaps/`; this issue is their index on GitHub. The [2026-11-21 plan](https://github.com/developing-today/code/blob/main/planning/plans/2026-11-21_results-first.md) keeps the evidence and the progress log. Labels carry the order: `fleet agent next` hands out `expedite` first, then `priority/critical`, `now`, `priority/high`, `next`.

## Top priorities, in order

| #   | Priority                                                                       | Issues                                                 |
| --- | ------------------------------------------------------------------------------ | ------------------------------------------------------ |
| 1   | **Make main believable.** `id` and `mcpx` are red, and fixes wait for runners. | #21916, #29429, #29470, #29501, #28540; nightly #13843 |
| 2   | **Disk headroom on the laptop.** 2.1% free against a floor of 10%.             | #6797, #8988                                           |
| 3   | **Finish the queue's move to D1.**                                             | #22556 (`expedite`), #14942, #14987, #23208            |
| 4   | **Test `id` before it merges.** 6 gate batches so far, no green streak.        | #12229, #27652                                         |
| 5   | **Re-run the Phase 12 exit audit and tag `id/v0.12.0`.** Needs 1.              | #12231                                                 |

## Now (`now`)

- [ ] #6797 laptop disk headroom
- [ ] #14942 fleet queue live plane on D1
- [ ] #12229 id: test pkgs/id changes before they merge
- [ ] #27652 id: fast smoke path before merge
- [ ] #13843 id e2e nightly green
- [ ] #12231 id: Phase 12 exit audit and the `id/v0.12.0` tag

## Next (`next`)

- #8479 Atlas: secret-bearing rows leave the production store
- #14945 PM hosted read surfaces
- #9077 one sign-in for our own services
- #8625 Atlas answers agents over MCP
- #9106 the remaining rows, in their recorded sequence
- #1184 PM stack coherence · #1047 usage hub

## Done from the 2026-11-21 list

- #12228 sessions fail over from a dead model door
- #12230 the unregistered suites
- #1372, #1374 id nightly VM tests
- #557, #1067, #805, #1062, #796 the Phase 12 items and the verification debt
- #12232 the #9106 walking skeleton
- #12233 no repeat triage, `feature_slice` kind
- #12234 the owner parks · #12235 the runner workflow · #12236 every lane on the intake ladder
- #6276 hosted worlds v1 · #6300 agents in worlds · #786, #787, #788 Phase 13 shells

## Hands items

- #12237 a `gh` sign-in for the codespace surface. It blocks only that surface.

## Definition of done

Every item under Now is closed on its own done check, and `id/v0.12.0` is tagged.

## How this issue is kept

A row is ticked or moved in the same PR that changes the roadmap. Triage verdicts and shift reports do not go here.
```

## Tests and evidence

None. This changes labels, issue text and issue state only.

## Rollout and rollback

Each step stands alone. To undo one, remove the labels it added or restore the issue's earlier text from its edit history.

## Risks

- **The counts age.** Read the issue before acting on a row.

## Progress

- 2026-12-24: Written with the roadmap update. No step has been applied.

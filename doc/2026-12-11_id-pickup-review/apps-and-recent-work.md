# Recent ID code, prior research and usable apps

## Scope and reproduction

This review pins [5ce210fd622b](https://github.com/developing-today/code/tree/5ce210fd622b6f04fde6cc5181f67118a1690e5b), December 10, 2026 at 17:45 Central. The path-bounded history contains 3,855 non-merge commits selected by the command below. We screened the history by subject and examined representative changes, chapter text, app manifests, READMEs and issue/PR searches. This is a source review. No new builds, device measurements, live traffic measurements or runtime certifications were conducted in this lane.

```sh
rev=5ce210fd622b6f04fde6cc5181f67118a1690e5b
git log --since=2026-11-23T00:00:00Z --no-merges --format='%h %cs %s' "$rev" -- pkgs/id
git ls-tree -r --name-only "$rev:pkgs/id/apps" | rg '/app.toml$' | wc -l
```

The second command returns **70 packaged manifests**. Apps added only on open PRs do not enter that figure. The December 7 research census and November cross-project ranking supply historical baselines. The canonical live tracker owns the current pickup order. [Current ID issue map](../../pkgs/id/book/research/current-issue-map.md) · [Whole-project ID roadmap](../../pkgs/id/book/design/high-level-roadmap.md)

## What changed on main

| Area | Evidence sampled from the pinned history | Consequence for pickup |
| --- | --- | --- |
| Semantic surfaces | [Semantic surfaces, D1 URI v2 and IDBUNDLE v1](https://github.com/developing-today/code/commit/3474527521ae), [Gopher and Gemini composite forms, PR #21770](https://github.com/developing-today/code/pull/21770) | Reuse id-render's existing lowering. Test an ordinary form submission, its result and its fallback with the same app input. |
| Live graph and transport | [GraphSub wire frames, host session and client mirror, PR #21771](https://github.com/developing-today/code/pull/21771), [Postcard world WebSockets](https://github.com/developing-today/code/commit/c1bff75b7a32) | Inspect the existing live_sub_wire and world_ws paths before specifying another protocol; test the adapter-to-app boundary separately. |
| Atlas and Turso | [Atlas hash-profile refusal](https://github.com/developing-today/code/commit/96fc7e1c0a71), [atomic Turso recommendation mutations](https://github.com/developing-today/code/commit/2681148665c8) | Preserve ID/Atlas identifier distinctions and the atomic transaction contract. A recommendation adapter proves one workload, leaving search, tenancy and metering to their own receipts. |
| Hosting and persistence | [World read-replica ruling, PR #20649](https://github.com/developing-today/code/pull/20649), [signed hosted binding rebind](https://github.com/developing-today/code/commit/559014be22ea), [D1 two-source export replay](https://github.com/developing-today/code/commit/591176584a42) | Start from implemented registry and export behavior; verify the chosen app across a reconnect before broadening placement. |
| Governance | [Meadowcap-style capability Area, PR #21749](https://github.com/developing-today/code/pull/21749), [LeaseMap same-epoch re-registration fence](https://github.com/developing-today/code/commit/137b2ed65603) | Track A’s Jini and Track C’s capability comparisons already have implementation slices. Require an integration proof before proposing another primitive. |
| App development | [Personal iCalendar, PR #21631](https://github.com/developing-today/code/pull/21631), [Patience and its Roc workflow, PR #21772](https://github.com/developing-today/code/pull/21772), [notes-wall verifier/book](https://github.com/developing-today/code/commit/14047b05f7a1) | Existing utility and hidden-information guests are usable witnesses. Preserve matching fixtures and distinguish the packaged guest, deterministic model and actual host exercise. |
| Embedded | [ESP32 skeleton, FakeBroker and conformance fixture](https://github.com/developing-today/code/commit/743ce5c2fd02) | Reuse the device state machine. Keep simulator, firmware build and physical-device receipts independently identifiable. |

## Research lineage

The maintained book [indexes all nine December 2 track records](../../pkgs/id/book/research/research-fanout-records.md). The work spans A historical worlds, B storage, C graph/access, D platforms, E protocols, F apps, G reproducibility, H hosting and I cross-cutting gaps. Adjacent [archive ledger](../../pkgs/id/book/research/archive-review.md) distinguishes 26 explicitly scoped archive anchors from the larger discovery corpus. The [phase-two filing manifest](../2026-12-03T00-15-00Z_design_id-phase2-aggregation/candidate-issues.toml) and open/closed GitHub issues should be checked together before assigning an idea number.

Track A already compares PLATO, Community Memory, MOO, Habitat, HyperCard, Jini and Croquet. Three mechanisms translate into concrete acceptance here: discover a stored item by a user tag and reopen its stable URI, preserve an authored item or edit across host changes and reconnect, and replay one ordered input capture across two independent hosts. [History chapter](../../pkgs/id/book/research/research-history.md) · [November ID/Atlas summit](../2026-11-13T03-40-00Z_design_id-atlas-summit/main.md) · [Track D evidence](../2026-12-02T19-30-00Z_research_track-d-platforms-components-caps-ecs/README.md) · [Track F evidence](../2026-12-02T19-30-00Z_research_track-f-apps-starter-library-roc/README.md)

## Two concrete decisions

1. **Keep app inventories verifiable.** The 42-app claim in the maintained first-apps chapter is now 28 manifests behind the pinned tree. A previous issue already repaired the four-to-42 drift. The new work derives the roster once and keeps declared adapter support distinct from execution evidence. Dated historical chapters and the curated capability witnesses retain their original scope. [First apps](../../pkgs/id/book/design/first-apps.md) · [Starter catalogue](../../pkgs/id/book/research/starter-catalogue.md) · [Earlier correction #19105](https://github.com/developing-today/code/issues/19105) · [New issue #21850](https://github.com/developing-today/code/issues/21850)
2. **Ship a calendar workflow on two clients.** The personal guest already imports and exports iCalendar, supports recurrence and lists a pinned subset of timezones and host alarms. The shared guest keeps all replicas in one app instance. The existing family issue now requests a real owner/recipient flow with free/busy projection, revocation, offline conflict and reconnection. Another calendar scaffold would duplicate both shipped apps. [Personal calendar](../../pkgs/id/apps/cal-personal/README.md) · [Shared calendar](../../pkgs/id/apps/cal-shared/README.md) · [Pickup acceptance on #21552](https://github.com/developing-today/code/issues/21552#issuecomment-7604849172)

The calculator family was closed by this review date. Hidden-information games and the board/dice/arcade family have existing open packets. Prefer an outstanding user workflow or missing surface witness on those packets. [Calculator #21551](https://github.com/developing-today/code/issues/21551) · [Hidden information #21455](https://github.com/developing-today/code/issues/21455) · [Arcade and board games #21553](https://github.com/developing-today/code/issues/21553)

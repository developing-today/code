# OpenChamber: prioritised issue map

**Snapshot: `2026-11-30T10:27Z` (fully paginated live GitHub GraphQL read of `developing-today-forks/openchamber`).** Issue states move continuously: an issue listed here as open was open at `2026-11-30T10:27Z`, and age is whole days from creation to `2026-11-30`.

This map lists every live open issue on `developing-today-forks/openchamber` at the snapshot: **`10` open issues** (down from `30` on `2026-11-23`: **`21` closed rows pruned**, including `#384`, `#937`, `#1573`, `#2081`, `#2274`, `#2564`, `#2586`, and **`1` newly opened `priority/high` CI regression added**: `#2802`). The companion map for the other fork is [OpenCode: prioritised issue map](opencode-issue-map.md), and live cross-repo edges plus operational sister repositories are tracked in [The forks programme dependency map](dependency-map.md). The `developing-today/code` OpenCode platform set (`21` open `epic/opencode-platform` issues) is tracked in [Project Management: prioritised issue map and dependency map](../development/issue-map.md) and framed in [Goals and intentions](goals-and-intentions.md).

## Ordering rule

All ten open issues on `developing-today-forks/openchamber` carry explicit priority labels (`priority/high`, `priority/normal`, `priority/low`). Order is: (1) `priority/high` → `priority/normal` → `priority/low` → unprioritised; (2) within a tier, `user/escalated` first; (3) then `status/blocked` / `queue/blocked`; (4) then oldest created first.

- **Milestones & native edges (`2026-11-30`):** On `developing-today-forks/openchamber`, `0` open issues carry a milestone (`null` across all 10) and `0` native `blockedBy` edges exist. *(Note: the companion fork `developing-today-forks/opencode` now carries the `OpenCode 2 fleet migration` milestone on 3 issues and 1 native `blockedBy` edge `#2290 ← #2875`; see [OpenCode: prioritised issue map](opencode-issue-map.md).)*

## The map (10 live open issues)

| # | Issue | Labels | Age (d) | Created |
| --- | --- | --- | ---: | --- |
| [25](https://github.com/developing-today-forks/openchamber/issues/25) | Handoff: release and live-validate the openchamber fork's work since v2.2.0 as an orchestrator using subagents | `needs-validation`, `status/blocked`, `source/human`, `priority/high`, `area/infra`, `user/escalated`, `effort/l`, `meta/enriched`, `kind/infrastructure`, `epic/opencode-platform` | 45 | 2026-10-16 |
| [1450](https://github.com/developing-today-forks/openchamber/issues/1450) | main CI failure: `.github/workflows/jules-daily-upstream-sync.yml` (run 41633212191) | `kind/bug`, `task/small-fix`, `status/blocked`, `priority/high`, `area/ci`, `effort/s`, `meta/enriched`, `source/ci-watch` | 27 | 2026-11-03 |
| [1642](https://github.com/developing-today-forks/openchamber/issues/1642) | main CI failure: `.github/workflows/agents.yml` (run 41997940196) | `kind/bug`, `task/small-fix`, `status/blocked`, `priority/high`, `area/ci`, `effort/s`, `queue/blocked`, `meta/enriched`, `source/ci-watch` | 25 | 2026-11-05 |
| [2802](https://github.com/developing-today-forks/openchamber/issues/2802) | `[main-ci]` `opencode-update` now blocked by `RouteRulesAdvanced` settings PUT 404 against new opencode rev | `kind/ci`, `status/needs-triage`, `priority/high`, `area/ci`, `effort/m`, `meta/enriched`, `source/ci-watch` | 1 | 2026-11-29 |
| [81](https://github.com/developing-today-forks/openchamber/issues/81) | Upgrade without dropped sessions: supervisor that owns the listener and the managed OpenCode children | `kind/feature`, `status/parked`, `source/human`, `priority/normal`, `queue/parked`, `effort/l`, `meta/enriched`, `epic/opencode-platform` | 43 | 2026-10-18 |
| [2153](https://github.com/developing-today-forks/openchamber/issues/2153) | Epic: OpenCode platform | `kind/chore`, `status/in-progress`, `priority/normal`, `epic`, `effort/l`, `meta/enriched`, `meta/epic`, `epic/opencode-platform` | 18 | 2026-11-12 |
| [2498](https://github.com/developing-today-forks/openchamber/issues/2498) | Model pool settings: follow-ups after the rebuild | `kind/feature`, `status/in-progress`, `source/queue-worker`, `priority/normal`, `app/web`, `work/assigned`, `effort/m`, `meta/enriched` | 8 | 2026-11-22 |
| [80](https://github.com/developing-today-forks/openchamber/issues/80) | Anti-slop lint backlog: 9,498 findings in 1,086 files, tracked by phase | `kind/debt`, `task/triage`, `status/in-progress`, `source/human`, `priority/low`, `effort/l`, `meta/enriched`, `meta/epic`, `status/triaged` | 43 | 2026-10-18 |
| [1437](https://github.com/developing-today-forks/openchamber/issues/1437) | Anti-slop phase 1: ~499 mechanical findings (separate statements, renames, named owner types) | `kind/debt`, `task/triage`, `status/parked`, `source/queue-worker`, `priority/low`, `queue/parked`, `work/assigned`, `effort/m`, `meta/enriched` | 27 | 2026-11-03 |
| [1438](https://github.com/developing-today-forks/openchamber/issues/1438) | Anti-slop phase 2: ~1,799 owner-type findings (unknowns, dictionaries, chained assertions, widening) | `kind/debt`, `status/in-progress`, `source/queue-worker`, `priority/low`, `effort/l`, `meta/enriched` | 27 | 2026-11-03 |

## Pruned closed rows since `2026-11-23` (21 closed)

Twenty-one issues from the `2026-11-23` snapshot are now **CLOSED** (`70.0%` burn-down) and removed from the live map: `#21`, `#147`, `#224`, `#322`, `#384`, `#937`, `#1439`, `#1573`, `#2081`, `#2126`, `#2274`, `#2290`, `#2325`, `#2564`, `#2572`, `#2573`, `#2580`, `#2581`, `#2583`, `#2585`, and `#2586`.

## Record notes on this map

- **CI remains the urgent top tier:** Three of the four `priority/high` rows (`#1450`, `#1642`, and newly opened `#2802`) are CI failures. `#2802` (`2026-11-29`) supersedes the closed embedded-OpenCode migration `#384` as the active cross-fork regression (`RouteRulesAdvanced` settings PUT 404 against the newer `opencode` revision). `#1450` and `#1642` also sit downstream of the `developing-today/code#6992` `pm-dispatch` HTTP 502 daily upstream-sync outage.
- **Former record defects D52, D53, D55 settled:** All four subjects of the `2026-11-23` record notes — `#2564` (D52, preview-grant symlink fix PR `#2579`), `#2081` (D53, open with `status/done` + `queue/done`), `#2274` and `#2586` (D55, Actions disabled vs running) — are now **CLOSED**.
- **Platform epic prioritised:** `openchamber#2153` (*Epic: OpenCode platform*) now carries `priority/normal` and `status/in-progress` (mirroring `opencode#2319`), retiring the earlier note that it sat unprioritised. The fork's shipped record stays in [Our changes, shipped and in flight](our-changes.md).

Sources. Live paginated GitHub GraphQL census (`2026-11-30T10:27Z`) of `developing-today-forks/openchamber`; [OpenCode: prioritised issue map](opencode-issue-map.md); [The forks programme dependency map](dependency-map.md).

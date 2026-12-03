# The OpenCode and OpenChamber forks

The project maintains forks of OpenCode and OpenChamber — the agent harness
and its chamber/session surface that the fleet's OpenCode sessions run in.
The forks carry the project's routing, quota and plugin adaptations: the
provider pools and their ordering doctrine, the mcpx plugin, and the fixes
that upstream releases do not carry for this fleet's way of working. They
are high-volume working repositories in their own right: in the
retrospective's merged-PR spine, the OpenCode fork merged 181 PRs in W43 and
366 in W44, and the OpenChamber fork 181 and 365 in the same weeks.

## The problem the forks programme answers

The two forks duplicate machinery. AUDIT-7's Lane 7 census (18,594 items,
report PR #13904 merged) named the forks its top convergence candidate:
quota and routing fixes recur in both forks — 249 titles in one, 201 in the
other — and across the census window the forks' work was 66 percent
fix-titled. That reactive stream is the finding merged-list item 27 answers:
converge the duplicated machinery into one shared routing implementation,
and finish the OpenCode 2 configuration and plugin migration (#730, #3286,
the mcpx plugin v2 remainder #2841).

## Current state (2026-11-30T11:28Z)

- Both forks are in flight, worked daily. In `developing-today/code`, `#3286`
  closed on 2026-11-25, while OpenCode 2 configuration validation (`#730`),
  fleet pool/routing intelligence (`#1334`), `#1858`, mcpx plugin v2
  remainder (`#2841`), and AUDIT-7 Lane 7 (`#13874`) remain open.
- **Live sister-repository census (`2026-11-30T11:28Z`):**

| Repository                           | Live Open (`11:28Z`) | Notes & Native Edges                                                                                               |
| ------------------------------------ | -------------------: | ------------------------------------------------------------------------------------------------------------------ |
| `developing-today-forks/opencode`    |               **19** | Reconciles `PR-06` `10:27Z` (`18`) − `#2795` closed `10:51Z` + `#2961`/`#2962` opened; native edge `#2290 ← #2875` |
| `developing-today-forks/openchamber` |               **10** | Includes `#2802` alongside `#25`, `#80`, `#81`, `#1437`, `#1438`, `#1450`, `#1642`, `#2153`, `#2498`               |
| `dezren39/darwin-nix`                |               **19** | 4 native edges (`#672 ← #656,#659`, `#1395 ← #1393,#1394`)                                                         |
| `dezren39/hatch`                     |                **8** | `#1`, `#8`, `#9`, `#10`, `#11`, `#13`, `#30`, `#33`                                                                |
| `dezren39/fleet`                     |               **10** | `#35–#39`, `#87`, `#88`, `#127`, `#128`, `#133` (`#144` closed `10:27:28Z`)                                        |
| `dezren39/hatch-personal`            |          _(private)_ | External private-repository access boundary (Class [C] gate)                                                       |

- Fork sync is fleet infrastructure, not fork-local: pushes to the fleet
  repository's main branch sync across forks, with failures collected into a
  todo issue in this repo (first filed as `#12484`; after the token fix,
  `#12490`).

## Where its detail lives

This chapter is the high-level treatment, by design. The detailed treatment
lives in the published [Project Management book](https://developing-today.github.io/code/pm/)
(build tracker [#13900](https://github.com/developing-today/code/issues/13900)
closed 2026-11-24):

- Merged-list item 27: [PM book high-level roadmap](https://developing-today.github.io/code/pm/development/high-level-roadmap.html).
- Cross-fork dependency graph: [OpenCode & OpenChamber dependency map](https://developing-today.github.io/code/pm/opencode-openchamber/dependency-map.html).
- Convergence evidence: AUDIT-7 Lane 7,
  [#13874](https://github.com/developing-today/code/issues/13874).

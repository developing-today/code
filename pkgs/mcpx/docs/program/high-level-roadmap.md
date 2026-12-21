# High-level roadmap

This chapter is mcpx's section of the whole-project priority list: the merged census of record for the Code Book programme. The full merged list, ordered across the whole project, lives in the [Code Book](https://developing-today.github.io/code/code/); the Code Book delivery tracker [#13905](https://github.com/developing-today/code/issues/13905) closed 2026-11-26 and the PM book delivery tracker [#13900](https://github.com/developing-today/code/issues/13900) closed 2026-11-24. The ordering logic is stated once in the Code Book and summarised here: execution substrate first (nothing else lands without a trustworthy queue, build capacity, and transport), then the physical substrate, then the data substrate, then search intelligence, then the ID platform build-out, then the gateway, PM and fork surfaces, then the record itself. Within a tier, dependency order wins; ties break on leverage.

One item is mcpx's own and is given in full below. The remaining mcpx-assigned items belong primarily to another book; they appear as one-line entries at the end, each linking to the primary book's high-level roadmap chapter (or book root). The [MCPX research and implementation plan](overview.md) carries the implementation order and acceptance conditions, and the [MCPX issue map](issue-map.md) carries live membership, native `blockedBy` edges, status, and evidence issue by issue. Statuses below were refreshed against live GitHub GraphQL at **2026-11-30T10:28:39Z** (originally baselined on the 2026-11-23 census). Timing is taken from the record: where the record has no target date, this chapter says so rather than projecting one.

## 25. mcpx completion — main CI health, auth/door surfaces, OAuth, and embedding

> **Active P0 reliability gate (`2026-11-30T10:28:39Z`):** **`priority/critical` [#16561](https://github.com/developing-today/code/issues/16561)** (`main-broken: developing-today/code mcpx @23a7ad7 — basic: test`) is **OPEN** (`status/in-progress`, `queue/claimed`). Remediated by `PR-01` in this series (complementing upstream PRs `#17060`, `#17127`, and `#17129`), it stays open until a fresh green `main` CI run confirms closure and outranks all feature expansion work.

- **Type:** problem.
- **Description:** Keep the canonical MCP gateway green on `main` (`#16561`), finish daemon per-user/per-key authentication (`#13659`), the public door Worker at `mcpx.security.cab` (`#13657`), OAuth conformance (`#1950`), and the embedding/API surfaces (`#1877`), while coordinating cross-program MCP seams with Atlas (`#17146 → #8625`), OpenCode v2 (`#730 → #2841`), and Fleet Design Mill (`#10389`).
- **Status (live `2026-11-30T10:28:39Z`):** core reliability milestones landed; active work centers on `#16561` CI health, auth/door surfaces, and cross-program seams.
  - **Landed and closed since the 2026-11-23 census:** supervised stdio ([#1384](https://github.com/developing-today/code/issues/1384), [#9963](https://github.com/developing-today/code/issues/9963), [#15397](https://github.com/developing-today/code/issues/15397) — all closed 2026-11-30), cold-restart session resume ([#1414](https://github.com/developing-today/code/issues/1414)), code-mode interop ([#1940](https://github.com/developing-today/code/issues/1940)), nightly stress and darwin grace stabilization ([#3016](https://github.com/developing-today/code/issues/3016), [#16797](https://github.com/developing-today/code/issues/16797) via PR `#17060`, [#17062](https://github.com/developing-today/code/issues/17062) via PR `#17129`), and the **entire 8-setting / coverage-exemption tail** ([#8465](https://github.com/developing-today/code/issues/8465)–[#8474](https://github.com/developing-today/code/issues/8474) and [#13481](https://github.com/developing-today/code/issues/13481), including formerly flag-held `#8472` and `#8473`, with final `#8465` closed `2026-11-30T03:03Z`).
  - **Correction on [#1950](https://github.com/developing-today/code/issues/1950):** OAuth authorization for remote servers and `/mcp` (61 conformance rows) remains **OPEN** (an earlier draft erroneously credited [PR #12869](https://github.com/developing-today/code/pull/12869), which was `authz-stdio-use-environment` rather than OAuth closure).
  - **Active open focus items:** [#16561](https://github.com/developing-today/code/issues/16561) (`priority/critical`, `main-broken`), [#13659](https://github.com/developing-today/code/issues/13659) (daemon per-user/per-key auth), [#13657](https://github.com/developing-today/code/issues/13657) (`mcpx.security.cab` door Worker), [#1950](https://github.com/developing-today/code/issues/1950) (OAuth conformance), [#15098](https://github.com/developing-today/code/issues/15098) (gopls worktree live proof on laptop `mcpx.service`), [#17146](https://github.com/developing-today/code/issues/17146) → [#8625](https://github.com/developing-today/code/issues/8625) (Atlas four-surface MCP credentials & query surface), [#730](https://github.com/developing-today/code/issues/730) → [#2841](https://github.com/developing-today/code/issues/2841) (OpenCode v2 plugin retirement, prose `#1858`), [#1877](https://github.com/developing-today/code/issues/1877) (embedding API), Design Mill passes [#10389](https://github.com/developing-today/code/issues/10389)/[#10390](https://github.com/developing-today/code/issues/10390)/[#10393](https://github.com/developing-today/code/issues/10393)/[#10394](https://github.com/developing-today/code/issues/10394)/[#10395](https://github.com/developing-today/code/issues/10395)/[#10405](https://github.com/developing-today/code/issues/10405), and parked exploration [#13669](https://github.com/developing-today/code/issues/13669) (Rust pilot).
- **Most related:** [#16561 `main-broken` CI](https://github.com/developing-today/code/issues/16561) · [#13264 mcpx programme tracker](https://github.com/developing-today/code/issues/13264) · [#8993 canonical gateway epic](https://github.com/developing-today/code/issues/8993) · [#1900 backlog super-tracker](https://github.com/developing-today/code/issues/1900) · [#13659 daemon auth](https://github.com/developing-today/code/issues/13659) · [#13657 door Worker](https://github.com/developing-today/code/issues/13657) · [#1950 OAuth conformance](https://github.com/developing-today/code/issues/1950) · [#1877 embedding mcpx](https://github.com/developing-today/code/issues/1877) · [#17146](https://github.com/developing-today/code/issues/17146) → [#8625](https://github.com/developing-today/code/issues/8625) · [#730](https://github.com/developing-today/code/issues/730) → [#2841](https://github.com/developing-today/code/issues/2841) · [MCPX issue map](issue-map.md).
- **Timing:** the exemption tail burned to zero across 2026-11-17 → 2026-11-30 (`#8465` closed `03:03Z`), supervised stdio (`#1384`, `#9963`, `#15397`) and nightly stress (`#3016`, `#16797`, `#17062`) all closed on 2026-11-30, and `#17146` opened 2026-11-30 after `#16880` closed. No projected completion date is in the record; work advances by verification gates (starting with green `main` CI on `#16561` and the four Drew/host external gates `#1943`, `#8809`, `#8810`, `#15098`).
- **Ordering rationale:** mcpx is the tool gateway every agent already uses daily, so `main` CI stability (`#16561`) and auth/isolation boundaries outrank feature expansion; it sits in Tier 5 of the merged list because Tiers 0–4 are its dependencies, not its dependents.

```mermaid
flowchart LR
  ci["#16561 CRITICAL main-broken"] --> ready["Green main CI"]
  auth["#13659 Daemon auth & #13657 Door Worker"] --> surface["Multi-client MCPX surface"]
  oauth["#1950 OAuth (OPEN)"] --> surface
  a17146["#17146 Atlas 4-surface creds"] --> a8625["#8625 Atlas MCP surface"]
  o730["#730 OpenCode v2 port"] --> o2841["#2841 v1 plugin retirement"]
  o1858["#1858 opencode v2 rewrite"] -.->|"prose"| o2841
```

See [MCPX issue map](issue-map.md) for the complete 44-issue open register, native parent-child hierarchy, and closed-since-census ledger.

## Census B2 updates (2026-11-30)

The merged list was re-censused live on 2026-11-30 (Census B2, Code Book).
Item 25 changed as follows; the canonical record is the merged list
itself.

- The supervisor programme completed: #1384 and #9963 both closed
  2026-11-30. Session resume (#1414) closed 2026-11-25. The
  settings-effect-probe exemption tail burned further: #8472 closed
  2026-11-26 and #8473 closed 2026-11-23.
- The item now also carries the mcpx main-broken chain, #16561
  (priority/critical): its root-cause fix merged 2026-11-30 (PR #17138)
  and the issue stays open until the first clean post-merge mcpx main
  run is recorded.

## Cross-linked items — primary in another book

Each entry is one line: the item as this book consumes it, linking to the primary book's high-level roadmap chapter (or book root), where the item is given in full.

- **12. Atlas↔ID integration — search runs across the core system** — the MCP surface both sides share runs through mcpx. [Atlas high-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- **14. Atlas as a multi-client search service** — per-client ceilings are enforced here, and cross-client acceptance (`#8625`) is natively gated on `#17146`. [Atlas high-level roadmap](https://developing-today.github.io/code/atlas/design/high-level-roadmap.html)
- **22. Dynamic Android platform and the shells programme** — harness adapters (`#1861`) are the agent-side shells of the same contract. [ID high-level roadmap](https://developing-today.github.io/code/id/design/high-level-roadmap.html)
- **27. OpenCode / OpenChamber forks programme** — the mcpx opencode plugin v2 ([#1858](https://github.com/developing-today/code/issues/1858), remainder [#2841](https://github.com/developing-today/code/issues/2841) natively blocked by `#730`) and harness adapters are mcpx's stake. Primary in the [PM book](https://developing-today.github.io/code/pm/) (`#13900` closed 2026-11-24; Code Book `#13905` closed 2026-11-26).
- **28. Fleet secrets, CA and quota plane** — per-client ceilings are the mcpx-facing design question of the quota plane. [Fleet high-level roadmap](https://developing-today.github.io/code/fleet/development/high-level-roadmap.html)
- **29. Design-register burn-down (AUDIT-7)** — supervised stdio (`#1384`/`#9963`) closed 2026-11-30; Design Mill passes (`#10389–#10405`) remain open. Primary in the [PM book](https://developing-today.github.io/code/pm/); audit umbrella [#13871](https://github.com/developing-today/code/issues/13871).
- **30. The books and Spaces themselves** — this book is the GitHub Pages root (`https://developing-today.github.io/code/`) the other books join (`#13905` closed 2026-11-26). The merged list lives in the [Code Book](https://developing-today.github.io/code/code/).

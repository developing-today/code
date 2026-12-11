# The forks programme dependency map

**Snapshot: `2026-11-30T10:27Z` (fully paginated live GitHub GraphQL read across `developing-today/code`, `developing-today-forks/opencode`, `developing-today-forks/openchamber`, `dezren39/darwin-nix`, and `dezren39/hatch`).**

This chapter separates **verified active edges** (native GitHub `blockedBy` edges and explicit cross-repo prose dependencies naming `owner/repo#N`) from **settled / historical edges** whose targets have closed, tracks the operational sister repositories (`dezren39/darwin-nix`, `dezren39/hatch`, and the private `dezren39/hatch-personal` access boundary), and states the standing **Cross-repo dependency tracking rule**.

> **Correction to the `2026-11-23` edition:** The earlier edition claimed that no explicit dependency field existed on the fork repos (and cited now-closed `opencode#2502`). Live GraphQL on `2026-11-30T10:27Z` confirms that GitHub's native `blockedBy` field **is active** on same-repo edges across `developing-today-forks/opencode` (`opencode#2290 ← opencode#2875`), `dezren39/darwin-nix` (`#672 ← #656, #659`; `#1395 ← #1393, #1394`), and `developing-today/code` (`#2841 ← #730`; `#15339`–`#15345 ← #2072`). However, **`0` cross-repo native `blockedBy` edges** exist across all five public repositories today, which makes the explicit cross-repo tracking rule below essential.

## Active live edges (`2026-11-30T10:27Z`)

### Native same-repo GitHub `blockedBy` edges

| Dependent                                                                                                                               | Blocker(s)                                                                                                                                       | Repository                        | Summary                                                                                                                    |
| --------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| [`opencode#2290`](https://github.com/developing-today-forks/opencode/issues/2290)                                                       | [`opencode#2875`](https://github.com/developing-today-forks/opencode/issues/2875)                                                                | `developing-today-forks/opencode` | OpenCode 2 plugin port + rebase blocked by merge-forward of upstream `dev` into fork `main`                                |
| [`darwin-nix#1395`](https://github.com/dezren39/darwin-nix/issues/1395)                                                                 | [`darwin-nix#1393`](https://github.com/dezren39/darwin-nix/issues/1393), [`darwin-nix#1394`](https://github.com/dezren39/darwin-nix/issues/1394) | `dezren39/darwin-nix`             | `deploy-pm-stack` flake deploy app (`epic/pm-stack`) blocked by `deploy-openchamber`/`deploy-mcpx` and `deploy-proxies`    |
| [`darwin-nix#672`](https://github.com/dezren39/darwin-nix/issues/672)                                                                   | [`darwin-nix#656`](https://github.com/dezren39/darwin-nix/issues/656), [`darwin-nix#659`](https://github.com/dezren39/darwin-nix/issues/659)     | `dezren39/darwin-nix`             | Reliability review & mcpx wiring epic blocked by `just switch` activation failure (`#656`) and disk-space pruning (`#659`) |
| [`code#2841`](https://github.com/developing-today/code/issues/2841)                                                                     | [`code#730`](https://github.com/developing-today/code/issues/730)                                                                                | `developing-today/code`           | Downstream OpenCode 2 integration blocked by `.opencode` v2 config/plugin port                                             |
| [`code#15339`](https://github.com/developing-today/code/issues/15339)–[`#15345`](https://github.com/developing-today/code/issues/15345) | [`code#2072`](https://github.com/developing-today/code/issues/2072)                                                                              | `developing-today/code`           | All 7 OpenChamber scheduled-task migration waves (`#2174`) blocked by unified observability & usage export (`#2072`)       |

### Verified cross-repo and integration prose dependencies

1. **`code#5060` (OPEN) → `opencode#2490` and `opencode#2491` (OPEN):** Drew's server-control consolidation ruling ([`code#5060`](https://github.com/developing-today/code/issues/5060)) governs both [`opencode#2490`](https://github.com/developing-today-forks/opencode/issues/2490) (provider-only session-cookie credential) and [`opencode#2491`](https://github.com/developing-today-forks/opencode/issues/2491) (merge OpenChamber's server-side control into OpenCode). See [The forks: what they are and why we carry them](the-forks.md).
2. **`code#11711` (OPEN mirror) ← `opencode#2638` (OPEN CI failure):** [`code#11711`](https://github.com/developing-today/code/issues/11711) (`status/waiting-dependency`) mirrors the live `agents` workflow failure on [`opencode#2638`](https://github.com/developing-today-forks/opencode/issues/2638).
3. **`code#6992` (OPEN `pm-dispatch` HTTP 502) → fork CI / daily upstream-sync fan-out:** [`code#6992`](https://github.com/developing-today/code/issues/6992) (`priority/high`, `pm-dispatch` `POST /v1/sessions` and `/v1/tasks` returning HTTP 502) fans out across the broken daily sync and agents CI paths tracked in [`opencode#2638`](https://github.com/developing-today-forks/opencode/issues/2638), [`openchamber#1450`](https://github.com/developing-today-forks/openchamber/issues/1450), and [`openchamber#1642`](https://github.com/developing-today-forks/openchamber/issues/1642).
4. **`opencode#2677` (OPEN upstream sync follow-ups) ← `opencode#2785` (OPEN CI silence):** Follow-ups from the `2026-11-22` upstream sync ([`opencode#2677`](https://github.com/developing-today-forks/opencode/issues/2677)) cannot verify cleanly while CI run silence ([`opencode#2785`](https://github.com/developing-today-forks/opencode/issues/2785), `priority/high`, `user/escalated`) persists.
5. **`openchamber#2802` (OPEN `opencode-update` PUT 404) ← newer `opencode` fork revision:** Newly opened [`openchamber#2802`](https://github.com/developing-today-forks/openchamber/issues/2802) (`2026-11-29`, `priority/high`) supersedes closed `openchamber#384` as the active cross-fork compatibility break (`RouteRulesAdvanced` settings PUT 404 against the new `opencode` rev).
6. **`code#1187` (OPEN dispatch v1.1) and integration surfaces:** [`code#1187`](https://github.com/developing-today/code/issues/1187) (OpenChamber dispatch v1.1: admission control, hand-backs, stall nudges, harvesting) builds on historical closed claimant contracts (`code#1338`, `code#4912`, `code#7770`); see [Our changes, shipped and in flight](our-changes.md). Scheduled jobs remain coupled to the claimant babysitter and the aggregator's quota snapshot (`code#2174`, `code#2072` → `#15339`–`#15345`).
7. **Operational sister-repo cross-links:**
   - [`darwin-nix#2315`](https://github.com/dezren39/darwin-nix/issues/2315) (OPEN) ← `code#16577` (`fleet git-credential` laptop follow-up)
   - [`darwin-nix#2353`](https://github.com/dezren39/darwin-nix/issues/2353) (OPEN) ↔ `dezren39/hatch-personal#86` (private boundary — laptop half of autocommit conflict-marker guard)
   - [`hatch#13`](https://github.com/dezren39/hatch/issues/13) (OPEN) ← `code#2227` (fleet content-creation throttle remaining phases)

## Dependency DAG (`2026-11-30T10:27Z`)

Solid arrows (`-->`) denote verified native GitHub `blockedBy` edges (`blocker --> dependent`); dashed arrows (`-.->`) denote verified cross-repo or prose dependencies.

```mermaid
flowchart LR
    subgraph CodeRepo["developing-today/code"]
        C6992["code#6992 pm-dispatch HTTP 502"]
        C5060["code#5060 Consolidation ruling"]
        C11711["code#11711 Mirror of opencode#2638"]
        C730["code#730 OpenCode 2 config/plugins"]
        C2841["code#2841 OpenCode 2 integration"]
        C2072["code#2072 Observability export"]
        C15339["code#15339-#15345 Scheduled waves (7)"]
        C16577["code#16577 fleet git-credential"]
        C2227["code#2227 Content throttle"]

        C730 --> C2841
        C2072 --> C15339
    end

    subgraph OpenCodeFork["developing-today-forks/opencode (18 open)"]
        OC2875["opencode#2875 Merge-forward dev"]
        OC2290["opencode#2290 Port v1 plugins"]
        OC2490["opencode#2490 Session-cookie cred"]
        OC2491["opencode#2491 Server consolidation"]
        OC2638["opencode#2638 agents CI failure"]
        OC2785["opencode#2785 CI run silence"]
        OC2677["opencode#2677 Upstream sync follow-ups"]

        OC2875 --> OC2290
        OC2785 -.-> OC2677
    end

    subgraph OpenChamberFork["developing-today-forks/openchamber (10 open)"]
        OCH1450["openchamber#1450 daily sync CI"]
        OCH1642["openchamber#1642 agents CI"]
        OCH2802["openchamber#2802 PUT 404 on rev"]
    end

    subgraph DarwinNix["dezren39/darwin-nix (19 open)"]
        DN1393["darwin-nix#1393 deploy-openchamber/mcpx"]
        DN1394["darwin-nix#1394 deploy-proxies"]
        DN1395["darwin-nix#1395 deploy-pm-stack"]
        DN656["darwin-nix#656 just switch failure"]
        DN659["darwin-nix#659 disk pruning"]
        DN672["darwin-nix#672 reliability epic"]
        DN2315["darwin-nix#2315 laptop git-cred"]
        DN2353["darwin-nix#2353 autocommit guard"]

        DN1393 --> DN1395
        DN1394 --> DN1395
        DN656 --> DN672
        DN659 --> DN672
    end

    subgraph HatchRepos["dezren39/hatch (8 open) & Private Boundary"]
        H13["hatch#13 Content throttle"]
        HP86["hatch-personal#86 (Private boundary)"]
    end

    C5060 -.-> OC2490
    C5060 -.-> OC2491
    OC2638 -.-> C11711
    C6992 -.-> OC2638
    C6992 -.-> OCH1450
    C6992 -.-> OCH1642
    OC2875 -.-> OCH2802
    C16577 -.-> DN2315
    C2227 -.-> H13
    HP86 -.-> DN2353
```

## Settled / historical edges (retired from `2026-11-23`)

Six edges from the `2026-11-23` snapshot are now settled because their targets closed, plus one historical origin reference whose source survey closed:

1. `code#1344` / `code#1357` / `code#1363` (attach-first family) — all **CLOSED** (`Oct–Nov 2026`).
2. `code#13675` (**CLOSED `2026-11-26`**) ← `opencode#2782` (**CLOSED `2026-11-24`**).
3. `opencode#2681` (**CLOSED `2026-11-27`**) ← `opencode#2674/#2676/#2679`.
4. `opencode#2505` (**CLOSED `2026-11-24`**, TursoDB CI test gap on PR `#2499`) — note the underlying evaluation spike `opencode#2492` remains **OPEN** (`status/in-progress`).
5. `openchamber#384` (**CLOSED `2026-11-27`**, embedded OpenCode v2) — superseded by newly opened `openchamber#2802` (`2026-11-29`).
6. `openchamber#1573` (**CLOSED `2026-11-24`**) and `openchamber#937` (**CLOSED `2026-11-27`**) (parent PR `#216` closed `2026-11-08`).
7. [`darwin-nix#1777`](https://github.com/dezren39/darwin-nix/issues/1777) (OPEN, declarative `rustdesk` + `rd-picker-autogrant` units) ← `code#2775` (**CLOSED `2026-11-23T06:09:40Z`**) — historical origin/migration reference only, not an active live blocker.

## Operational sister repositories

PM-Stack deployment, laptop host automation, and agent environment governance depend on three sister repositories outside `developing-today-forks/*`. Their live `2026-11-30T10:27Z` states are recorded below so operational blockers are visible alongside the fork maps.

### `dezren39/darwin-nix` — 19 live open issues (4 native `blockedBy` edges)

Native same-repo `blockedBy` edges: **`#672 ← #656, #659`** and **`#1395` (`deploy-pm-stack`, `epic/pm-stack`) `← #1393, #1394`**.

| #                                                          | Created    | Labels                                                                                                       | Native / prose edges                      | Title                                                                                                                             |
| ---------------------------------------------------------- | ---------- | ------------------------------------------------------------------------------------------------------------ | ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| [656](https://github.com/dezren39/darwin-nix/issues/656)   | 2026-10-22 | `kind/bug`, `status/blocked`, `priority/high`, `user/escalated`, `queue/blocked`, `epic/fleet-orchestration` | **blocking `#672`**                       | `just switch` has not completed since gen 304 (`2026-10-19`); three later attempts registered a generation but never activated it |
| [373](https://github.com/dezren39/darwin-nix/issues/373)   | 2026-10-17 | `source/human`, `priority/high`, `user/escalated`, `kind/infrastructure`, `epic/storage`                     | —                                         | Investigate: free disk space keeps dropping fast between cleans                                                                   |
| [2352](https://github.com/dezren39/darwin-nix/issues/2352) | 2026-11-29 | `kind/bug`, `status/blocked`, `priority/high`, `area/nixos`, `source/dispatch`                               | —                                         | `amd-6`: openchamber systemd launcher points at a deleted `/tmp` target — service will not survive a reboot                       |
| [2353](https://github.com/dezren39/darwin-nix/issues/2353) | 2026-11-29 | `status/blocked`, `priority/high`, `area/nix`, `area/scripts`, `kind/enhancement`                            | prose: `hatch-personal#86`                | `laptop-autocommit`: add a conflict-marker guard before the commit (`hatch-personal#86` laptop half)                              |
| [1394](https://github.com/dezren39/darwin-nix/issues/1394) | 2026-11-03 | `status/blocked`, `priority/normal`, `user/escalated`, `queue/blocked`, `epic/fleet-orchestration`           | **blocking `#1395`**                      | `deploy-proxies`: one flake deploy app for the provider proxy set (epic `#973`)                                                   |
| [372](https://github.com/dezren39/darwin-nix/issues/372)   | 2026-10-17 | `task/small-fix`, `status/blocked`, `user/review`, `priority/normal`, `queue/blocked`                        | —                                         | Task: finish the Datadog MCP OAuth sign-in                                                                                        |
| [1395](https://github.com/dezren39/darwin-nix/issues/1395) | 2026-11-03 | `task/triage`, `status/blocked`, `priority/normal`, `queue/blocked`, `epic/pm-stack`                         | **blockedBy `#1393`, `#1394`**            | `deploy-pm-stack`: flake deploy app for aggregator/projector/tunnel/ready-for-agent (epic `#973`)                                 |
| [2315](https://github.com/dezren39/darwin-nix/issues/2315) | 2026-11-28 | `kind/feature`, `status/blocked`, `priority/normal`, `area/nix`, `source/fleet-monitor`                      | prose: `code#16577`                       | Ship `fleet git-credential` to the laptop seat and switch its git credential config (`code#16577` follow-up)                      |
| [659](https://github.com/dezren39/darwin-nix/issues/659)   | 2026-10-22 | `task/triage`, `priority/normal`, `kind/infrastructure`, `epic/storage`                                      | **blocking `#672`**                       | reliability #1: disk space — `~/.local/share/opencode/tmp` grows without bound, old DB backups never pruned                       |
| [672](https://github.com/dezren39/darwin-nix/issues/672)   | 2026-10-22 | `kind/chore`, `priority/normal`, `epic`, `meta/epic`, `epic/mcpx`                                            | **blockedBy `#656`, `#659`**              | Tracking: resolve the `2026-10-19` reliability review findings, wire all 18 MCP servers through `mcpx`, fix deploy interruptions  |
| [973](https://github.com/dezren39/darwin-nix/issues/973)   | 2026-10-27 | `task/triage`, `priority/normal`, `epic`, `meta/epic`, `epic/saas-service`                                   | —                                         | Backport all SaaS deploys into `nix run` flake commands                                                                           |
| [1393](https://github.com/dezren39/darwin-nix/issues/1393) | 2026-11-03 | `status/parked`, `priority/normal`, `queue/parked`, `epic/fleet-orchestration`                               | **blocking `#1395`**                      | `deploy-openchamber` + `deploy-mcpx`: flake deploy apps for store-pinned services (epic `#973`)                                   |
| [1777](https://github.com/dezren39/darwin-nix/issues/1777) | 2026-11-10 | `priority/normal`, `kind/infrastructure`, `epic/fleet-orchestration`                                         | origin: `code#2775` (closed `2026-11-23`) | Declare `rustdesk` + `rd-picker-autogrant` units (from closed `code#2775`) — staged, never kill running service                   |
| [2356](https://github.com/dezren39/darwin-nix/issues/2356) | 2026-11-29 | `status/needs-triage`, `priority/normal`, `area/nix`, `kind/infrastructure`                                  | —                                         | Antigravity ACP lane stack: durable Nix module for bridge/keeper/auth-verify units + boot auth persistence                        |
| [11](https://github.com/dezren39/darwin-nix/issues/11)     | 2026-09-28 | `priority/low`, `queue/exempt`                                                                               | —                                         | Dependency Dashboard                                                                                                              |
| [1871](https://github.com/dezren39/darwin-nix/issues/1871) | 2026-11-13 | `priority/low`, `effort/xs`, `source/dispatch`                                                               | —                                         | Scheduled Bolt — `dezren39/darwin-nix`                                                                                            |
| [1883](https://github.com/dezren39/darwin-nix/issues/1883) | 2026-11-14 | `kind/chore`, `priority/low`, `source/dispatch`                                                              | —                                         | Scheduled Suggestions — `dezren39/darwin-nix`                                                                                     |
| [1889](https://github.com/dezren39/darwin-nix/issues/1889) | 2026-11-15 | `kind/performance`, `priority/low`, `source/dispatch`                                                        | —                                         | Scheduled Bolt — `dezren39/darwin-nix`                                                                                            |
| [1895](https://github.com/dezren39/darwin-nix/issues/1895) | 2026-11-15 | `kind/chore`, `priority/low`, `source/dispatch`                                                              | —                                         | Scheduled Suggestions — `dezren39/darwin-nix`                                                                                     |

### `dezren39/hatch` — 8 live open issues (0 native edges)

| #                                                 | Created    | Labels                                                                     | Title                                                                                                                                     |
| ------------------------------------------------- | ---------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| [13](https://github.com/dezren39/hatch/issues/13) | 2026-11-14 | `enhancement`, `epic/fleet-orchestration`, `priority/normal`               | Fleet content-creation throttle: remaining phases — throttle wrapper, circuit breaker, comment reduction, gap detector (from `code#2227`) |
| [30](https://github.com/dezren39/hatch/issues/30) | 2026-11-29 | `bug`, `priority/normal`                                                   | hatch primary (`/home/hatch`) cannot merge `origin/main`: platform guard refuses rename/unlink of `TOOLS.md`                              |
| [1](https://github.com/dezren39/hatch/issues/1)   | 2026-10-31 | `documentation`, `priority/low`                                            | Repo hygiene: history & tip cleanup notes (low priority, measured `2026-10-31`)                                                           |
| [8](https://github.com/dezren39/hatch/issues/8)   | 2026-11-12 | `design`, `epic/design-register`, `epic/storage`, `priority/low`           | Nix persistence design — never-delete monotonic store (shipped — tracking home)                                                           |
| [9](https://github.com/dezren39/hatch/issues/9)   | 2026-11-12 | `design`, `epic/design-register`, `epic/storage`, `priority/low`           | Sol's six-point nix simplification plan (shipped — tracking home)                                                                         |
| [10](https://github.com/dezren39/hatch/issues/10) | 2026-11-12 | `design`, `epic/design-register`, `priority/low`                           | Comprehensive environment knowledge base — `notes/` build-out (shipped — tracking home)                                                   |
| [11](https://github.com/dezren39/hatch/issues/11) | 2026-11-12 | `design`, `epic/design-register`, `epic/opencode-platform`, `priority/low` | OpenCode server on the sandbox (shipped — tracking home)                                                                                  |
| [33](https://github.com/dezren39/hatch/issues/33) | 2026-11-29 | `documentation`, `priority/low`                                            | Dependency Dashboard                                                                                                                      |

### `dezren39/hatch-personal` — Private-repo access boundary

`dezren39/hatch-personal` is a **private repository** (`"private": true`). It is referenced in public issue titles/prose by `darwin-nix#2353` (`hatch-personal#86` laptop half) and `developing-today/code#1810`. Its issue graph and contents are **intentionally excluded** from this public book: public documentation records only the boundary pointer and never scrapes or mirrors private repository data.

## Cross-repo dependency tracking rule

Because GitHub's native `blockedBy` relationship currently contains **`0` cross-repo edges** across `developing-today/code` and all four public sister repositories (`opencode`, `openchamber`, `darwin-nix`, `hatch`), cross-repo blockers can become invisible to single-repo graph queries unless recorded consistently. Every cross-repo dependency MUST follow three rules:

1. **Always use explicit `owner/repo#N` notation** in issue titles, bodies, and book maps whenever a blocker or dependent lives in another repository (for example, `developing-today-forks/opencode#2638` or `dezren39/darwin-nix#1395`). Bare `#N` links are ambiguous across repos.
2. **Maintain a mirror issue in `developing-today/code`** whenever a fork or operational sister-repo failure blocks `developing-today/code` delivery or CI (as [`code#11711`](https://github.com/developing-today/code/issues/11711) mirrors `developing-today-forks/opencode#2638`), and close the mirror when the upstream sister issue closes.
3. **Never apply `status/blocked` or `queue/blocked` without naming the blocker.** If the blocker is in the same repo, wire a native GitHub `blockedBy` edge (as `opencode#2290 ← opencode#2875` and `darwin-nix#1395 ← #1393, #1394` do); if the blocker is cross-repo, private (`hatch-personal`), or an external/API cap (`#1184`), name the exact `owner/repo#N` or boundary condition explicitly in the issue body and in this map.

For the wider estate, the fleet book's agent chapter records how the `opencode` and `openchamber` kinds enrol and take work: [Agents: enrolment, doctor and the intake ladder](https://developing-today.github.io/code/fleet/concepts/agents.html).

Sources. Live paginated GitHub GraphQL census (`2026-11-30T10:27Z`) of `developing-today/code`, `developing-today-forks/opencode`, `developing-today-forks/openchamber`, `dezren39/darwin-nix`, and `dezren39/hatch`; [OpenCode: prioritised issue map](opencode-issue-map.md); [OpenChamber: prioritised issue map](openchamber-issue-map.md); [Project Management: prioritised issue map and dependency map](../development/issue-map.md).

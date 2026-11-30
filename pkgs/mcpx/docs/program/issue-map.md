# MCPX issue map

> **Live GraphQL snapshot (`2026-11-30T10:28:39Z`).** This chapter replaces the stale 2026-11-23 census (where 69 of 143 rows have since closed) with the live open MCPX programme, active `main-broken` CI status, native GitHub `blockedBy` edges, and native parent-child hierarchy. Each row links to its own live issue; always re-check live comments, queue state, and open PRs before picking up or merging work.

## Critical CI and active blockers

- **`priority/critical` — [#16561](https://github.com/developing-today/code/issues/16561) (`main-broken: developing-today/code mcpx @23a7ad7 — basic: test`):** **STILL OPEN** (`app/mcpx`, `main-broken`, `status/in-progress`, `queue/claimed`; latest update [comment](https://github.com/developing-today/code/issues/16561#issuecomment-7275383088)). This is the top reliability gate on `main` (remediated by `PR-01` in this series alongside upstream PRs `#17060`, `#17127`, and `#17129`; remains open until a fresh green `main` CI run confirms closure).
- **Live open→open native `blockedBy` edges (2):**
  1. **[#730](https://github.com/developing-today/code/issues/730) → [#2841](https://github.com/developing-today/code/issues/2841):** OpenCode v2 plugin port natively blocks v1 retirement remainder (`#730` carries contradicting `status:in-review`, `status/parked`, `queue/parked`, `status/triaged` labels).
  2. **[#17146](https://github.com/developing-today/code/issues/17146) → [#8625](https://github.com/developing-today/code/issues/8625):** Newly opened `priority/high` Atlas four-surface MCP credential configuration + probe natively blocks the Atlas MCP query surface (`#17146` replaced `#16880`, which closed `2026-11-30T06:02Z`).
- **Graph & PR hygiene gaps observed at `2026-11-30T10:28:39Z`:**
  - **Missing `status/blocked` (1):** [#8625](https://github.com/developing-today/code/issues/8625) has live open native blocker `#17146` but carries only `status/needs-triage`.
  - **Stale closed `blockedBy` edges (2 on `#8625`):** `#16880` (closed `2026-11-30T06:02Z`) and `#8623` (closed `2026-11-26T23:44Z`) still linger on `#8625`.
  - **Prose-only open dependency (1):** [#1858](https://github.com/developing-today/code/issues/1858) → [#2841](https://github.com/developing-today/code/issues/2841) (`SET-REMAINDER` v1 retirement prose link).
  - **Human / host external gates without native `blockedBy` (4):** [#1943](https://github.com/developing-today/code/issues/1943) (`user/escalated`, DNS/CNAME), [#8809](https://github.com/developing-today/code/issues/8809) (`user/escalated`, Drew OAuth/PAT), [#8810](https://github.com/developing-today/code/issues/8810) (`user/escalated`, Drew OS/SSH), and [#15098](https://github.com/developing-today/code/issues/15098) (`queue/blocked`, laptop `mcpx.service` gopls live proof).
  - **Stale draft PR:** [PR #13371](https://github.com/developing-today/code/pull/13371) (`isDraft: true`, open) still targets already-closed `#13349` and `#3016`.

## Current membership (`2026-11-30T10:28:39Z`)

Live GitHub GraphQL queries returned:

- **`label:app/mcpx` OPEN:** **9** (`#1861, #2841, #10471, #12459, #13657, #13659, #13669, #15098, #16561`)
- **`label:epic/mcpx-platform` OPEN:** **24** (`#1858, #1861, #1877, #1884, #1885, #1887, #1888, #1889, #1890, #1891, #1892, #1900, #1911, #1915, #1925, #1927, #1929, #1931, #1943, #1950, #2841, #8809, #8810, #8822`)
- **Overlap (`app/mcpx ∩ epic/mcpx-platform`):** **2** (`#1861`, `#2841`) → **31** distinct labelled issues
- **Additional `label:epic/mcpx` homes OPEN:** **+2** (`#8993`, `#13264`) → **33** core labelled MCPX issues (`epic/mcpx-maintenance` `#12459` is already in `app/mcpx`)
- **Key cross-program seam issues OPEN:** **+11** (`#8625`, `#17146`, `#730`, `#8983`, `#8986`, `#10389`, `#10390`, `#10393`, `#10394`, `#10395`, `#10405`) → **44** total live open issues mapped below
- **Broad open search (`is:issue is:open mcpx`):** **112** repo-wide matches ([App query](https://api.github.com/search/issues?q=repo%3Adeveloping-today%2Fcode+is%3Aissue+is%3Aopen+label%3Aapp%2Fmcpx) · [Platform query](https://api.github.com/search/issues?q=repo%3Adeveloping-today%2Fcode+is%3Aissue+is%3Aopen+label%3Aepic%2Fmcpx-platform) · [Mention search](https://api.github.com/search/issues?q=repo%3Adeveloping-today%2Fcode+is%3Aissue+is%3Aopen+mcpx))

## Dependency and hierarchy graph

Solid arrows (`-->`) denote live open→open native GitHub `blockedBy` edges; dashed arrows (`-.->`) denote prose-only dependencies or native parent-child hierarchy links verified at **2026-11-30T10:28:39Z**.

```mermaid
flowchart TD
  subgraph CriticalCI["Critical CI Gate (Main Branch)"]
    n16561["#16561 CRITICAL main-broken (basic: test)"]
    n10471["#10471 HIGH CI over budget (parked)"]
    n15098["#15098 gopls live proof (host gate)"]
  end
  subgraph NativeDeps["Live Native blockedBy & Prose Edges"]
    n730["#730 OpenCode v2 plugin port"] --> n2841["#2841 opencode v2 SET-REMAINDER"]
    n1858["#1858 opencode v2 rewrite"] -.->|"prose dep"| n2841
    n17146["#17146 HIGH Atlas 4-surface MCP creds"] --> n8625["#8625 HIGH Atlas MCP query surface"]
  end
  subgraph Homes["Native Parent Hierarchy: MCPX Homes"]
    n8993["#8993 epic: canonical mcpx gateway"] -.->|"parent"| n8822["#8822 mcpx dedup (tracking home)"]
    n8993 -.->|"parent"| n12459["#12459 epic(mcpx): maintenance"]
    n1900["#1900 backlog super-tracker"] -.->|"parent"| n1885["#1885 extensibility tracker"]
    n1900 -.->|"parent"| n1887["#1887 remote surfaces tracker"]
    n1900 -.->|"parent"| n1889["#1889 runtimes tracker"]
    n1900 -.->|"parent"| n1891["#1891 AI layer & search tracker"]
    n1900 -.->|"parent"| n1892["#1892 docs & testing strategy"]
    n1892 -.->|"parent"| n1888["#1888 mcpx docs book tracker"]
    n1891 -.->|"parent"| n1925["#1925 model provider & profiles"]
    n1891 -.->|"parent"| n1927["#1927 check/refuse/repair ladder"]
    n1891 -.->|"parent"| n1929["#1929 exec lifecycle hooks"]
    n1891 -.->|"parent"| n1931["#1931 administration by intent"]
  end
  subgraph Seams["Native Parent Hierarchy: Cross-Program Seams"]
    n8983["#8983 epic: Atlas program"] -.->|"parent"| n8625
    n8986["#8986 epic: design register"] -.->|"parent"| n8809["#8809 Drew OAuth/PAT logins"]
    n8986 -.->|"parent"| n8810["#8810 Drew local CLI OS/SSH"]
    n8986 -.->|"parent"| n10389["#10389 Design mill: one fleet surface"]
    n8986 -.->|"parent"| n10390["#10390 Pass 1: fleet subcommands"]
    n8986 -.->|"parent"| n10393["#10393 Pass 4: MCP everywhere"]
    n10389 -.->|"parent"| n10394["#10394 Pass 5: embedding research"]
    n10389 -.->|"parent"| n10395["#10395 Pass 6: fork upkeep"]
    n10389 -.->|"parent"| n10405["#10405 Supplement: middle-road fleet MCP"]
  end
```

## Native parent-child rollup (open children only)

| Parent | Live open native children | Closed native children (count) |
| --- | --- | --- |
| [#8993](https://github.com/developing-today/code/issues/8993) | [#8822](https://github.com/developing-today/code/issues/8822), [#12459](https://github.com/developing-today/code/issues/12459) | 0 |
| [#1900](https://github.com/developing-today/code/issues/1900) | [#1885](https://github.com/developing-today/code/issues/1885), [#1887](https://github.com/developing-today/code/issues/1887), [#1889](https://github.com/developing-today/code/issues/1889), [#1891](https://github.com/developing-today/code/issues/1891), [#1892](https://github.com/developing-today/code/issues/1892) | 1 (`#1893`) |
| [#1891](https://github.com/developing-today/code/issues/1891) | [#1925](https://github.com/developing-today/code/issues/1925), [#1927](https://github.com/developing-today/code/issues/1927), [#1929](https://github.com/developing-today/code/issues/1929), [#1931](https://github.com/developing-today/code/issues/1931) | 5 (`#1902`, `#1904`, `#1923`, `#1933`, `#1936`) |
| [#1892](https://github.com/developing-today/code/issues/1892) | [#1888](https://github.com/developing-today/code/issues/1888) | 0 |
| [#8983](https://github.com/developing-today/code/issues/8983) | [#8625](https://github.com/developing-today/code/issues/8625) *(plus 25 other Atlas open children; 26 open / 81 total)* | 55 |
| [#8986](https://github.com/developing-today/code/issues/8986) | [#8809](https://github.com/developing-today/code/issues/8809), [#8810](https://github.com/developing-today/code/issues/8810), [#10389](https://github.com/developing-today/code/issues/10389), [#10390](https://github.com/developing-today/code/issues/10390), [#10393](https://github.com/developing-today/code/issues/10393) *(plus 13 other non-MCPX open children; 18 open / 23 total)* | 5 (`#5983`, `#8806`, `#8811`, `#8864`, `#10392` — only `#10392` is a Design Mill child; `#10391` has `parent: null`) |
| [#10389](https://github.com/developing-today/code/issues/10389) | [#10394](https://github.com/developing-today/code/issues/10394), [#10395](https://github.com/developing-today/code/issues/10395), [#10405](https://github.com/developing-today/code/issues/10405) *(3 open / 4 total)* | 1 (`#10396`, Design mill pass 7, closed `2026-11-26`) |

## Critical CI, runtime and verification (3 open)

| Issue | Scope | Priority | Status / gate labels | Parent | Native `blockedBy` | Latest comment | Next action |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [#16561](https://github.com/developing-today/code/issues/16561) main-broken: developing-today/code mcpx @23a7ad7 — basic: test | `app/mcpx` | **`priority/critical`** | `main-broken`, `status/in-progress`, `queue/claimed` | — | None | [Read](https://github.com/developing-today/code/issues/16561#issuecomment-7275383088) | Top P0 CI gate; remediated by `PR-01`, keep open until a fresh green `main` run confirms closure. |
| [#10471](https://github.com/developing-today/code/issues/10471) mcpx CI over budget (rolling) | `app/mcpx` | `priority/high` | `status/parked`, `queue/parked`, `status/triaged` | — | None | [Read](https://github.com/developing-today/code/issues/10471#issuecomment-7260066616) | Recompute median CI runtime across five eligible green runs once `#16561` settles. |
| [#15098](https://github.com/developing-today/code/issues/15098) mcpx: complete gopls worktree live proof after PR #8049 | `app/mcpx` | `priority/normal` | `queue/blocked`, `status/triaged` | — | None *(host `mcpx.service` gate)* | [Read](https://github.com/developing-today/code/issues/15098#issuecomment-7260742600) | Run live gopls worktree proof against laptop `mcpx.service`. |

## Programme trackers and homes (8 open)

| Issue | Scope | Priority | Status / gate labels | Parent | Native `blockedBy` | Latest comment | Next action |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [#13264](https://github.com/developing-today/code/issues/13264) mcpx program — full-investigation prompt: design completion & build-out | `epic/mcpx` | `priority/low` | `status/in-progress`, `user/review` | — | None | [Read](https://github.com/developing-today/code/issues/13264#issuecomment-7263195983) | Keep programme research chapters, issue map, and audit receipts aligned. |
| [#8993](https://github.com/developing-today/code/issues/8993) epic: mcpx — one canonical MCP gateway and server parity | `epic/mcpx` | `priority/normal` | `status/in-progress`, `queue/claimed` | — | None | [Read](https://github.com/developing-today/code/issues/8993#issuecomment-7269319128) | Programme epic owning `#8822` and `#12459`. |
| [#1900](https://github.com/developing-today/code/issues/1900) mcpx: the backlog build-out — every theme, in one order (super tracker) | `epic/mcpx-platform` | `priority/normal` | `status/triaged` | — | None | [Read](https://github.com/developing-today/code/issues/1900#issuecomment-7259729398) | Reconcile relocated historical issue numbers before wiring dependencies. |
| [#12459](https://github.com/developing-today/code/issues/12459) epic(mcpx): maintenance | `app/mcpx` | `priority/low` | — | `#8993` | None | [Read](https://github.com/developing-today/code/issues/12459#issuecomment-7257351630) | Standing maintenance home for recurring upkeep and regressions. |
| [#8822](https://github.com/developing-today/code/issues/8822) mcpx dedup — one canonical mcpx source in developing-today/code (shipped — tracking home) | `epic/mcpx-platform` | `priority/low` | `status/needs-triage` | `#8993` | None | [Read](https://github.com/developing-today/code/issues/8822#issuecomment-7258511967) | Keep as shipped tracking home; verify any new follow-ups individually. |
| [#1888](https://github.com/developing-today/code/issues/1888) mcpx docs: the book -- overview, manual and compendium (tracker) | `epic/mcpx-platform` | `priority/low` | `status/in-progress`, `queue/claimed` | `#1892` | None | [Read](https://github.com/developing-today/code/issues/1888#issuecomment-7269324874) | Keep book coverage, `compendium.manifest.json`, and `DOC-01` gates current. |
| [#1890](https://github.com/developing-today/code/issues/1890) mcpx docs: site platform -- generator, GitHub Pages, subdomain, agent markdown | `epic/mcpx-platform` | `priority/low` | `status/triaged` | — | None | [Read](https://github.com/developing-today/code/issues/1890#issuecomment-7259666036) | Verify Pages root (`https://developing-today.github.io/code/`) and agent twins. |
| [#1892](https://github.com/developing-today/code/issues/1892) mcpx: design a comprehensive docs and testing strategy | `epic/mcpx-platform` | `priority/low` | — | `#1900` | None | [Read](https://github.com/developing-today/code/issues/1892#issuecomment-7259720047) | Keep docs-history, link checks, and surface inventory gates coupled. |

## Auth, public endpoint and remote surfaces (8 open)

| Issue | Scope | Priority | Status / gate labels | Parent | Native `blockedBy` | Latest comment | Next action |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [#13659](https://github.com/developing-today/code/issues/13659) mcpx: per-user/per-key authentication in the daemon, aligned with CapabilityCeiling/PolicySession | `app/mcpx` | `priority/normal` | `status/in-progress`, `queue/queued` | — | None | [Read](https://github.com/developing-today/code/issues/13659#issuecomment-7257863407) | Implement per-user/per-key daemon auth per [Daemon authentication](../daemon-auth.md). |
| [#13657](https://github.com/developing-today/code/issues/13657) mcpx: public endpoint at mcpx.security.cab with OAuth/Google-SSO front door and machine bearer | `app/mcpx` | `priority/low` | `status/in-progress` | — | None | [Read](https://github.com/developing-today/code/issues/13657#issuecomment-7258653743) | Build out door Worker per [The door Worker at mcpx.security.cab](../worker.md). |
| [#1950](https://github.com/developing-today/code/issues/1950) mcpx: OAuth authorization for remote servers and for /mcp (61 conformance rows) | `epic/mcpx-platform` | `priority/normal` | — | — | None | [Read](https://github.com/developing-today/code/issues/1950#issuecomment-7259720666) | **Still OPEN** (note: PR `#12869` was `authz-stdio-use-environment`, not OAuth closure); verify client & resource-server OAuth rows. |
| [#1887](https://github.com/developing-today/code/issues/1887) mcpx: surfaces -- reaching the daemon over ssh and the browser (tracker) | `epic/mcpx-platform` | `priority/low` | `status/triaged` | `#1900` | None | [Read](https://github.com/developing-today/code/issues/1887#issuecomment-7259607638) | Tie socket, SSH, and browser transport claims to runnable evidence. |
| [#1884](https://github.com/developing-today/code/issues/1884) mcpx: one convention for renewing TTLs -- touch-on-read | `epic/mcpx-platform` | `priority/low` | `status/triaged` | — | None | [Read](https://github.com/developing-today/code/issues/1884#issuecomment-7259789117) | Align per-resource TTL touch-on-read with ADR `0006`. |
| [#1943](https://github.com/developing-today/code/issues/1943) mcpx docs: a custom subdomain for the site (DNS, CNAME, HTTPS) | `epic/mcpx-platform` | `priority/normal` | `status/blocked`, `user/escalated`, `queue/blocked` | — | None *(Drew/DNS gate)* | [Read](https://github.com/developing-today/code/issues/1943#issuecomment-7270165842) | External DNS/CNAME gate held for Drew; keep Pages root until authorized. |
| [#8809](https://github.com/developing-today/code/issues/8809) mcpx parity: GitHub / Atlassian / Datadog MCP server logins (Drew-gated OAuth/PAT) | `epic/mcpx-platform` | `priority/normal` | `status/blocked`, `user/escalated` | `#8986` | None *(Drew OAuth/PAT gate)* | [Read](https://github.com/developing-today/code/issues/8809#issuecomment-7258457606) | External interactive OAuth/PAT login gate owned by Drew. |
| [#8810](https://github.com/developing-today/code/issues/8810) One-command local agent CLI via this VM's mcpx — needs Drew's OS / call-method / auth answers | `epic/mcpx-platform` | `priority/normal` | `status/blocked`, `user/escalated`, `queue/blocked` | `#8986` | None *(Drew SSH/OS gate)* | [Read](https://github.com/developing-today/code/issues/8810#issuecomment-7266298176) | External OS/call-method/auth decision gate owned by Drew. |

## Cross-program integrations, plugins and Design Mill (16 open)

| Issue | Scope | Priority | Status / gate labels | Parent | Native `blockedBy` | Latest comment | Next action |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [#8625](https://github.com/developing-today/code/issues/8625) atlas memory slice 3: MCP query surface over the unified Atlas index (mcpx namespace) | seam (`epic/atlas`) | `priority/high` | `status/needs-triage` *(missing `status/blocked`)* | `#8983` | **`#17146` (OPEN)**; stale closed: `#16880`, `#8623` | [Read](https://github.com/developing-today/code/issues/8625#issuecomment-7275093489) | Blocked on `#17146`; add `status/blocked` and prune stale closed edges `#16880`/`#8623`. |
| [#17146](https://github.com/developing-today/code/issues/17146) atlas: four-surface MCP credential configuration + probe with negative tests (#8625 remainder) | seam (`area/atlas-search`) | `priority/high` | — | — | None (`blocking: #8625`) | None | Newly opened 2026-11-30; unblocks `#8625` once four-surface credential probes pass. |
| [#8983](https://github.com/developing-today/code/issues/8983) epic: Atlas program — unified search and memory index over every corpus | seam (`epic/atlas`) | `priority/high` | `status/needs-triage` | — | None | [Read](https://github.com/developing-today/code/issues/8983#issuecomment-7258584169) | Atlas programme epic owning `#8625`. |
| [#2841](https://github.com/developing-today/code/issues/2841) mcpx opencode v2 plugin: implement the #1858 SET-REMAINDER items (1)-(5) | `app/mcpx`, `epic/mcpx-platform` | `priority/normal` | `status/blocked`, `queue/blocked` | — | **`#730` (OPEN)** *(+ prose `#1858`)* | [Read](https://github.com/developing-today/code/issues/2841#issuecomment-7263217022) | Items 1–4 landed; v1 retirement waits on `#730` (and prose `#1858`). |
| [#730](https://github.com/developing-today/code/issues/730) OpenCode 2: validate .opencode config against the v2 schema and port the v1 plugins | seam (`epic/opencode-platform`) | `priority/normal` | `status:in-review`, `status/parked`, `queue/parked`, `status/triaged` | — | None (`blocking: #2841`) | [Read](https://github.com/developing-today/code/issues/730#issuecomment-7271563192) | Reconcile parked/in-review labels; finishing unblocks `#2841`. |
| [#1858](https://github.com/developing-today/code/issues/1858) mcpx: port the opencode plugin to opencode v2 | `epic/mcpx-platform` | `priority/low` | `status/triaged` | — | None *(prose blocks `#2841`)* | [Read](https://github.com/developing-today/code/issues/1858#issuecomment-7259684659) | Coordinate final v1 retirement with `#2841` and `#730`. |
| [#1861](https://github.com/developing-today/code/issues/1861) mcpx: a harness-free plugin core, with adapters for codex, claude code, pi, manus | `app/mcpx`, `epic/mcpx-platform` | `priority/low` | `status/triaged` | — | None | [Read](https://github.com/developing-today/code/issues/1861#issuecomment-7270526726) | Adapter research recorded under `docs/adapters/`; verify shared discovery & identity. |
| [#1877](https://github.com/developing-today/code/issues/1877) mcpx: embedding mcpx -- a public Go API, the C ABI, WASM, and mcpx as its own upstream | `epic/mcpx-platform` | `priority/low` | `status/triaged` | — | None | [Read](https://github.com/developing-today/code/issues/1877#issuecomment-7259756238) | Version `pkg/client` Go contract with real consumers before C/WASM ABI. |
| [#1885](https://github.com/developing-today/code/issues/1885) mcpx: extensibility -- plugins, hooks, tool sources, embedding (tracker) | `epic/mcpx-platform` | `priority/low` | `status/triaged` | `#1900` | None | [Read](https://github.com/developing-today/code/issues/1885#issuecomment-7260550337) | Route extension operations through declared API with authority enforcement. |
| [#8986](https://github.com/developing-today/code/issues/8986) epic: design register — every design tracked, boarded, and monitored | seam (`design-register`) | `priority/normal` | `status/in-progress`, `user/review` | — | None | [Read](https://github.com/developing-today/code/issues/8986#issuecomment-7266514768) | Design-register epic parenting `#8809`, `#8810`, `#10389`, `#10390`, `#10393`. |
| [#10389](https://github.com/developing-today/code/issues/10389) Design mill: one fleet surface for OpenCode, OpenChamber, ID, and mcpx | seam (`design-register`) | `priority/high` | `status/triaged` | `#8986` | None | [Read](https://github.com/developing-today/code/issues/10389#issuecomment-7260199505) | Parent of passes 5 (`#10394`), 6 (`#10395`), and supplement (`#10405`). |
| [#10390](https://github.com/developing-today/code/issues/10390) Design mill pass 1: fleet subcommands for the four tools | seam (`design-register`) | `priority/normal` | `status/triaged` | `#8986` | None | [Read](https://github.com/developing-today/code/issues/10390#issuecomment-7260218947) | Verify endpoint and credential resolution on a real pass-through verb. |
| [#10393](https://github.com/developing-today/code/issues/10393) Design mill pass 4: MCP everywhere — fleet MCP via mcpx, namespaces, fan-out, remote graph | seam (`design-register`) | `priority/normal` | `status/needs-triage` | `#8986` | None | [Read](https://github.com/developing-today/code/issues/10393#issuecomment-7260253279) | Specify scoped discovery, fan-out loop detection, and partial failures. |
| [#10394](https://github.com/developing-today/code/issues/10394) Design mill pass 5: embedding research — ID and mcpx inside fleet | seam (`design-register`) | `priority/normal` | `status:in-review`, `status/triaged` | `#10389` | None | [Read](https://github.com/developing-today/code/issues/10394#issuecomment-7260262687) | Compare real call-site needs before expanding Go/FFI embedding. |
| [#10395](https://github.com/developing-today/code/issues/10395) Design mill pass 6: fork upkeep — upstream merges + feature-gap analysis | seam (`design-register`) | `priority/normal` | `status/triaged` | `#10389` | None | [Read](https://github.com/developing-today/code/issues/10395#issuecomment-7260006659) | Track OpenCode / OpenChamber fork upkeep alongside `#1858` / `#2841`. |
| [#10405](https://github.com/developing-today/code/issues/10405) Design mill supplement: middle-road fleet MCP, ID graph publication, transitive capability purity | seam (`design-register`) | `priority/normal` | `status/triaged` | `#10389` | None | [Read](https://github.com/developing-today/code/issues/10405#issuecomment-7260362988) | Require capability attenuation and provenance across remote graph hops. |

## AI layer, runtimes and long-horizon exploration (9 open)

| Issue | Scope | Priority | Status / gate labels | Parent | Native `blockedBy` | Latest comment | Next action |
| --- | --- | --- | --- | --- | --- | --- | --- |
| [#1891](https://github.com/developing-today/code/issues/1891) mcpx: the AI layer and search -- where a model comes from (tracker) | `epic/mcpx-platform` | `priority/normal` | `status/in-progress`, `queue/claimed` | `#1900` | None | [Read](https://github.com/developing-today/code/issues/1891#issuecomment-7259701410) | Keep deterministic discovery/validation independent of optional models. |
| [#1925](https://github.com/developing-today/code/issues/1925) mcpx: where the model comes from — provider layer, model profiles, post-Sampling | `epic/mcpx-platform` | `priority/low` | `status/triaged` | `#1891` | None | [Read](https://github.com/developing-today/code/issues/1925#issuecomment-7261113988) | Preserve no-spend behavior and reconcile with `docs/script-generate.md`. |
| [#1927](https://github.com/developing-today/code/issues/1927) mcpx: checking, refusing and repairing a request — graded ladder | `epic/mcpx-platform` | `priority/low` | `status/triaged` | `#1891` | None | [Read](https://github.com/developing-today/code/issues/1927#issuecomment-7259632138) | Return deterministic diagnostics first; re-check authorization after repair. |
| [#1929](https://github.com/developing-today/code/issues/1929) mcpx: lifecycle hooks on exec — prePrompt/postPrompt/onError | `epic/mcpx-platform` | `priority/low` | `status/triaged` | `#1891` | None | [Read](https://github.com/developing-today/code/issues/1929#issuecomment-7259660995) | Define hook deadlines, cancellation, and side-effect boundaries per stage. |
| [#1931](https://github.com/developing-today/code/issues/1931) mcpx: administration by intent — finish operation surface, route intent | `epic/mcpx-platform` | `priority/normal` | `status/needs-review` | `#1891` | None | [Read](https://github.com/developing-today/code/issues/1931#issuecomment-7259703380) | Map intent to declared operations with input preview and normal authz. |
| [#1889](https://github.com/developing-today/code/issues/1889) mcpx: runtimes, languages and dependencies (tracker) | `epic/mcpx-platform` | `priority/low` | `status/triaged` | `#1900` | None | [Read](https://github.com/developing-today/code/issues/1889#issuecomment-7259656882) | Specify runtime selection and dependency planning independently. |
| [#1911](https://github.com/developing-today/code/issues/1911) mcpx: how the JavaScript runtime is chosen and automatic validate/compile step | `epic/mcpx-platform` | `priority/normal` | `status/parked`, `queue/parked` | — | None | [Read](https://github.com/developing-today/code/issues/1911#issuecomment-7259761577) | Verify runtime choice and typechecking across installed runtimes when unparked. |
| [#1915](https://github.com/developing-today/code/issues/1915) mcpx: resolve a script's import graph statically and prepare missing dependencies | `epic/mcpx-platform` | `priority/normal` | `status/needs-review` | — | None | [Read](https://github.com/developing-today/code/issues/1915#issuecomment-7259798082) | Review open work and test dynamic and unavailable dependency graphs. |
| [#13669](https://github.com/developing-today/code/issues/13669) story: pilot moving mcpx to Rust — what it takes, what it gains, measured | `app/mcpx` | `priority/low` | `status/parked` | — | None | [Read](https://github.com/developing-today/code/issues/13669#issuecomment-7268829419) | Parked exploration; do not activate ahead of Go gateway reliability (`#16561`). |

## Adjacent open cross-program trackers (7 open)

Still-open adjacent cross-program trackers that intersect MCPX without duplicating broader search noise:

| Issue | Scope | Next action |
| --- | --- | --- |
| [#1850](https://github.com/developing-today/code/issues/1850) Event store: one table for every statistic, from any source | adjacent | Reconcile event-store schema and stats consumers with the gateway call record. |
| [#10357](https://github.com/developing-today/code/issues/10357) Design: automatic context propagation — every fleet action carries its origin | adjacent | Propagate non-secret origin and correlation across Fleet and MCPX. |
| [#13241](https://github.com/developing-today/code/issues/13241) Atlas program — full investigation, next-steps design & build-out | adjacent | Coordinate four-surface MCP credential acceptance (`#17146 → #8625`) with Atlas. |
| [#13272](https://github.com/developing-today/code/issues/13272) Fleet program: full investigation, next-steps design & build-out | adjacent | Coordinate fleet MCP delegation and build-container venues. |
| [#13404](https://github.com/developing-today/code/issues/13404) Self-hosted Desktop Commander MCP endpoint: Worker front door, Access gate, laptop bridge | adjacent | Align remote bridge and Access gate with `docs/worker.md` (`#13657`). |
| [#13506](https://github.com/developing-today/code/issues/13506) Rename sensitivity ladder identifiers in code to canonical public/internal/private/sensitive | adjacent | Coordinate sensitivity ceiling names across Atlas, ID, Fleet, and MCPX. |
| [#13871](https://github.com/developing-today/code/issues/13871) Design-register audit umbrella (AUDIT-7) | adjacent | Cross-project design-register burn-down tracking MCPX design families. |

## Recently closed since the 2026-11-23 census

**69** of the 143 rows in the 2026-11-23 census have **closed as completed** by `2026-11-30T10:28:39Z` and have been removed from the active tables above:

- **Supervised stdio chain (100% closed `2026-11-30`):** [#15397](https://github.com/developing-today/code/issues/15397) (`04:52Z`), [#9963](https://github.com/developing-today/code/issues/9963) (`05:10Z`), [#1384](https://github.com/developing-today/code/issues/1384) (`05:11Z`).
- **Nightly stress, darwin grace, and e2e stabilization (closed `2026-11-30`):** [#16797](https://github.com/developing-today/code/issues/16797) (`03:17Z`, PR `#17060`), [#17062](https://github.com/developing-today/code/issues/17062) (`04:20Z`, PR `#17129`), [#3016](https://github.com/developing-today/code/issues/3016) (`07:31Z`, PR `#17127` / `#17129`), plus earlier verification/CI rows (`#13349`, `#13393`, `#12738`, `#2686`, `#1983`, `#13386–#13388`, `#1985`, `#1987`, `#1905`, `#13168`, `#13193`).
- **Entire 8-setting / coverage-exemption tail (100% closed):** [#8465](https://github.com/developing-today/code/issues/8465)–[#8474](https://github.com/developing-today/code/issues/8474) and [#13481](https://github.com/developing-today/code/issues/13481) — including formerly flag-held `#8473` (11-23) and `#8472` (11-26), `#13481` (11-29), and final `#8465` (`2026-11-30T03:03Z`), plus `#4375` and `#8242`.
- **Session resume, conformance, release, and Nov-23 filings:** [#1414](https://github.com/developing-today/code/issues/1414), [#1940](https://github.com/developing-today/code/issues/1940), [#1957](https://github.com/developing-today/code/issues/1957), [#7843](https://github.com/developing-today/code/issues/7843), [#9900](https://github.com/developing-today/code/issues/9900), [#1881](https://github.com/developing-today/code/issues/1881), [#8017](https://github.com/developing-today/code/issues/8017), [#1894](https://github.com/developing-today/code/issues/1894), and all six Nov-23 filings (`#13544`, `#13568`, `#13572`, `#13573`, `#13575`, `#13577`).
- **Adjacent decisions & programme closures:** [#12900](https://github.com/developing-today/code/issues/12900) (`2026-11-26`, superseded by `#5350`), [#16880](https://github.com/developing-today/code/issues/16880) (`2026-11-30T06:02Z`, replaced by `#17146` on `#8625`), [#10392](https://github.com/developing-today/code/issues/10392) (`2026-11-30T10:11Z`, Design Mill pass 3), [#13900](https://github.com/developing-today/code/issues/13900) (`2026-11-24`), [#13905](https://github.com/developing-today/code/issues/13905) (`2026-11-26`), and earlier adjacent items (`#1868`, `#1822`, `#8866`, plus 24 closed broad-search rows).

## Refresh

Run the linked searches with `per_page=100` (or GraphQL `search` / `issues` pagination), follow every page, reject incomplete results, and deduplicate by issue ID. Walk native `subIssues` under `#8993`, `#1900`, `#1891`, `#1892`, `#8983`, `#8986`, and `#10389`, and walk native `blockedBy` / `blocking` edges for every mapped issue via GitHub GraphQL (`GraphQL-Features: sub_issues`). Refresh newest comments and open draft PRs before publishing. Imported issue bodies can refer to the old `dezren39/nix` numbering; reconcile those through migration records before assigning a dependency.

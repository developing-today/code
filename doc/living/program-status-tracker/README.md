---
created: 2026-12-20
last-modified: 2026-12-20
revision: 1
---

# Programme Status & Tracking Hub

Central living dashboard for managing status, ownership, branches, PRs, issues, blockers, and next steps across every in-scope engineering stream in `developing-today/code` (and connected Cloudflare, Fleet, Atlas, Super, and Google Drive surfaces).

> Companion ledger: [`census-verification-ledger.md`](census-verification-ledger.md) — item-by-item disposition of all **66 goals**, **88 memory topics**, and **4 other memory areas** from PR #28462 (`572bb8a`, [`doc/2026-12-20T08-06-33Z_census_lean-system-inventory/census.md`](../../2026-12-20T08-06-33Z_census_lean-system-inventory/census.md)).
>
> Research catalog: [`../research-catalog/README.md`](../research-catalog/README.md) — structured entries for games, software/tools, protocols/standards, topics/concepts, and crosscutting concerns. Canonical per-game docs for the ROC Arcade catalog live in `doc/roc-arcade-program/games/` (zero duplication).

## 1. Status Taxonomy

| Status | Meaning |
| --- | --- |
| `VERIFIED_DONE` | Empirically verified against `main` (and live endpoints where applicable) with recorded SHA/test/probe proof. |
| `IN_PROGRESS` | Active workstream with open PR, branch, or active execution wave. |
| `GAP` | In-scope requirement confirmed missing, drifted, or incomplete; linked to a tracking issue. |
| `REOPENED` | Previously marked complete/closed, now found incomplete or regressed on verification. |
| `BLOCKED` | Stopped by an explicit external dependency, missing credential, unavailable hardware/channel, or owner hands step. |
| `OUT_OF_SCOPE` | Non-engineering, personal, household, finance, email-summary, or SaaS account-connection chore. Recorded once with justification and not revisited. |

## 2. Master Programme Dashboard

| Stream | Status | Owner / Branch / PR | Key Issues / Epics | Blockers | Last Verified SHA | Next Step |
| --- | --- | --- | --- | --- | --- | --- |
| **Census Audit (PR #28462)** | `IN_PROGRESS` | `docs/program-status-and-research-catalog` (Wave 1) | #28462, #25896, #27657, #13926, #20785 | Missing Turso CLI/tokens for storage recheck; laptop channel down for laptop goals | `5df45a58` | Merge Wave 1 ledger, then resolve remaining gaps across Waves 2–5 |
| **Unified PM/ID & Fleet (`#25896`)** | `IN_PROGRESS` | `archer/25900-version-core` (Wave 2), PR #25964 (Wave 2) | #25896, #25900, #25907, #25897–#25914 | None for #25900/#25964 | `5df45a58` | Rebase/merge-up & natively test #25900 (`cargo test`/`clippy`) and #25964 |
| **Super World & Launchpad (`#27657`)** | `IN_PROGRESS` | `main` (`id-launchpad` live HTTP 200) | #27657, #27658–#27668, #27678, #27681–#27692, #28140, #28142 | Physical phone/gamepad QA for live feel; `roc` absent locally for Roc app builds | `5df45a58` | Re-run/record batched room & 40-byte graph range latency (#27692) in Wave 3 |
| **Hosted Edition / Cloudflare (`#27686`)** | `IN_PROGRESS` | Cloudflare MCP (`234b866b...`) | #27686, #2285, #3403, #9935 | WFP `dispatch_namespaces` HTTP 403 `code 10121` on account; FedRAMP entitlement unverified | `5df45a58` | Provision `id-hosted-tenancy` D1, US/EU R2 buckets, deploy `id-hosted-worker`, update `wrangler.toml` & schedule registry |
| **ROC Arcade Catalog & Program (`#28437`, `#28315`)** | `IN_PROGRESS` | `feat/roc-arcade-census-and-platform-upgrade` (`55089d57`) | #28437, #28438, #28443–#28455, #28315–#28324 | `roc` compiler absent locally (code PR must be CI-gated) | `55089d57` | Land docs + research dossiers + `games/` template/index/per-game docs on `main`; open CI-gated Draft PR for `.roc` code |
| **Drive Patch-Series Exchange (`#20785`)** | `IN_PROGRESS` | `antigravity-patches/developing-today-code/published/` (5,676 folders; 596 post-Wave-20) | #20785, #27621–#27623, #21513 (closed), #28159 | `PROGRESS-21513-b397-STOP-CLOSED.md` holds 264 `b398–b463` folders; `roc` & `org.json` jar absent offline | `21b528be` (W20) | Audit & integrate Lane C/B/A post-Wave-20 series, flag `b398–b463` for review, sync Sheet formula-safely |
| **Atlas Cross-Linking (`#8983`, `#9091`)** | `GAP` | `doc/living/atlas-v1-design-set-ledger.md` | #8983, #9091, #9092–#9101, #19497–#19510 | None for cross-linking | `5df45a58` | Cross-link #20785, #28437, #28438, #28443–#28455, #28315–#28324, #28140, #28142, Cloudflare & Super surfaces in Wave 5 |
| **Turso + Cloudflare (`#8805`)** | `BLOCKED` | `doc/living/turso-cloudflare-integration.md` | #8805, #5468, #6581, #5690–#5693 | Missing `turso` CLI and `TURSO_API_TOKEN`/`TURSO_AUTH_TOKEN`/`LIBSQL_AUTH_TOKEN` | `5df45a58` | Keep declarative integration docs current; live DB checks wait on Turso credentials |
| **Multi-Transport Reach (`#13926`)** | `GAP` | Design/queue stage | #13926, #13929 | No active lane dispatched | `5df45a58` | Cross-link in research catalog (`protocols-standards/` & `topics-concepts/`) |
| **Recursive Research Catalog** | `IN_PROGRESS` | `doc/living/research-catalog/` | #18437, #28437 (new root epic queued in Wave 5) | None | `5df45a58` | Execute Passes 1 & 2 over games, tools, protocols, concepts, and crosscutting concerns |

## 3. Live Deployment Snapshot (Verified 2026-12-20)

| Surface | URL / ID | Observed State | Evidence |
| --- | --- | --- | --- |
| `id-launchpad` Worker | `https://id-launchpad.developing-today.workers.dev` | `LIVE` (HTTP 200) | `/version` → 200 (`{"version":"1231b38d61ec130b87a0c49142f3585b2c8a9f85"}`), `/try/super/` → 200 (5,730 B), `/try/league/api?scope=midway` → 200 (320 B), `/try/runs?limit=1` → 200 (30 B) |
| `id-explorer` Worker | `https://id-explorer.developing-today.workers.dev` | `LIVE` (Access-gated) | Bound to `PACKAGES` R2, `ID_EXPLORER` DO, `STORE` DO, `COMMUNITY` DO (`id-launchpad`), `ACCESS_TEAM_DOMAIN=snowy-sun-58a9.cloudflareaccess.com` |
| `id-hosted-worker` | Not yet deployed (queued in Wave 3) | `GAP` | `pkgs/id/hosted-worker/wrangler.toml` still has placeholder D1 UUID `00000000-0000-0000-0000-000000000001`; `npm test` passes `712/712` |
| Cloudflare Zones | `developing.today` (pending), `developing-today.com` (pending), `security.cab` (active) | `VERIFIED` | Account `234b866b99ce2b142d7963d8d139cbfa` via Cloudflare MCP |
| Workers for Platforms | `dispatch_namespaces` | `BLOCKED` | HTTP 403 `code 10121` — not enabled on account |
| Turso CLI / API | `TURSO_AUTH_TOKEN`, `TURSO_API_TOKEN`, `LIBSQL_AUTH_TOKEN` | `BLOCKED` | CLI absent and env vars unset in this VM |

## 4. Recursive Exploration Queue

Items discovered during audits and research passes are queued here and worked through iteratively. Every newly discovered item gets a tracker row, a linked issue (research or design/implementation), and a starter-draft article.

| Status | Item | Category | Issue / Epic | Article Path | Discovered From | Next Action |
| --- | --- | --- | --- | --- | --- | --- |
| `IN_PROGRESS` | Roc Language & Compiler (`nightly` / `0.1.0`) | Software / Tool | #18437, #28315 | [`../research-catalog/software-tools/roc.md`](../research-catalog/software-tools/roc.md) | Wave 1 seed | Enrich with cross-links in Wave 5 |
| `IN_PROGRESS` | Iroh P2P Stack (`iroh`, `iroh-blobs`, `iroh-relay`) | Software / Tool | #13926, #28444 | [`../research-catalog/software-tools/iroh.md`](../research-catalog/software-tools/iroh.md) | Wave 1 seed | Cross-link multi-transport & DHT discovery |
| `IN_PROGRESS` | Cloudflare `workerd` & Durable Objects | Software / Tool | #27686, #28444 | [`../research-catalog/software-tools/cloudflare-workerd.md`](../research-catalog/software-tools/cloudflare-workerd.md) | Wave 1 seed | Update with live `id-hosted-worker` deployment facts in Wave 3/5 |
| `IN_PROGRESS` | Turso / libSQL | Software / Tool | #8805, #5468 | [`../research-catalog/software-tools/turso-libsql.md`](../research-catalog/software-tools/turso-libsql.md) | Wave 1 seed | Cross-link Hrana & embedded replicas in Wave 5 |
| `IN_PROGRESS` | ProseMirror | Software / Tool | #28444, #28273 | [`../research-catalog/software-tools/prosemirror.md`](../research-catalog/software-tools/prosemirror.md) | Wave 1 seed | Compare vs CRDTs in Wave 5 |
| `IN_PROGRESS` | `mcpx` MCP Multiplexer | Software / Tool | #8993, #12459 | [`../research-catalog/software-tools/mcpx.md`](../research-catalog/software-tools/mcpx.md) | Wave 1 seed | Link Code Mode & session leasing |
| `GAP` | `agent-fs` (shared filesystem for AI agents) | Software / Tool | Pending Wave 5 issue | [`../research-catalog/software-tools/agent-fs.md`](../research-catalog/software-tools/agent-fs.md) | Census `look-into-agent-fs-and-llm-wiki-further` | Dedicated research run & ID graph comparison |
| `GAP` | `llm-wiki` (LLM-maintained markdown KB) | Software / Tool | Pending Wave 5 issue | [`../research-catalog/software-tools/llm-wiki.md`](../research-catalog/software-tools/llm-wiki.md) | Census `look-into-agent-fs-and-llm-wiki-further` | Dedicated research run & Vault/Atlas fit |
| `GAP` | OpenFeature + OpenTelemetry Flags | Software / Tool | #25896 | [`../research-catalog/software-tools/openfeature-otel.md`](../research-catalog/software-tools/openfeature-otel.md) | Unified PM/ID epic #25896 | Dedicated eval of Cloudflare flag provider |
| `IN_PROGRESS` | `id-graph/v1` Data Model & Triple Index | Protocol / Standard | #27667, #27690, #28444 | [`../research-catalog/protocols-standards/id-graph-v1.md`](../research-catalog/protocols-standards/id-graph-v1.md) | Wave 1 seed | Link BM25 & query language gap #27690 |
| `IN_PROGRESS` | `id.run/v1` Run Log & Replay Envelope | Protocol / Standard | #27664, #28438 | [`../research-catalog/protocols-standards/id-run-v1.md`](../research-catalog/protocols-standards/id-run-v1.md) | Wave 1 seed | Cross-link stacked replay overlays |
| `IN_PROGRESS` | `id.leaderboard/v1` Standings Protocol | Protocol / Standard | #27664, #27700 | [`../research-catalog/protocols-standards/id-leaderboard-v1.md`](../research-catalog/protocols-standards/id-leaderboard-v1.md) | Wave 1 seed | Link shard merge & Pool exclusion |
| `IN_PROGRESS` | ID `wants` Capability Protocol | Protocol / Standard | #27664, #28215 | [`../research-catalog/protocols-standards/id-wants-protocol.md`](../research-catalog/protocols-standards/id-wants-protocol.md) | Wave 1 seed | Track 0/285 `[capabilities]` manifest adoption |
| `IN_PROGRESS` | Drive Patch-Series Exchange (`v2.0.0`) | Protocol / Standard | #20785, #27621 | [`../research-catalog/protocols-standards/drive-patch-exchange-v2.md`](../research-catalog/protocols-standards/drive-patch-exchange-v2.md) | Wave 1 seed | Update with Wave 4 landing stats |
| `IN_PROGRESS` | ProseMirror Collaborative Steps Contract | Protocol / Standard | #28275, #28290 | [`../research-catalog/protocols-standards/prosemirror-collab-steps.md`](../research-catalog/protocols-standards/prosemirror-collab-steps.md) | Wave 1 seed | Link conflict UX #26263 |
| `IN_PROGRESS` | Deterministic Replay Overlays | Topic / Concept | #28438 | [`../research-catalog/topics-concepts/deterministic-replay-overlays.md`](../research-catalog/topics-concepts/deterministic-replay-overlays.md) | Wave 1 seed | Expand in Wave 5 with lockstep formats |
| `IN_PROGRESS` | Multi-Transport Carriers & Asymmetric Routing | Topic / Concept | #13926, #13929 | [`../research-catalog/topics-concepts/multi-transport-carriers.md`](../research-catalog/topics-concepts/multi-transport-carriers.md) | Wave 1 seed | Queue WebTransport/WebRTC starter drafts |
| `IN_PROGRESS` | Signed Validators & Offline `*` Audit Flag | Topic / Concept | #28444, #27665 | [`../research-catalog/topics-concepts/signed-validators-offline-audit.md`](../research-catalog/topics-concepts/signed-validators-offline-audit.md) | Wave 1 seed | Link `score-verifier.mjs` & trust labels |
| `IN_PROGRESS` | Graph Sharding (`1M → 10M → 100M → 1B`) | Topic / Concept | #27667, #28168, #28444 | [`../research-catalog/topics-concepts/graph-sharding-100m-to-1b.md`](../research-catalog/topics-concepts/graph-sharding-100m-to-1b.md) | Wave 1 seed | Add Wave 3 measurements |
| `IN_PROGRESS` | Version Algebra & Git-Tag Release Authority | Topic / Concept | #25896, #25899, #25900 | [`../research-catalog/topics-concepts/version-algebra-git-tags.md`](../research-catalog/topics-concepts/version-algebra-git-tags.md) | Wave 1 seed | Update after #25900 merges in Wave 2 |
| `IN_PROGRESS` | Latency Ladder (`100ms → 10ms → <1ms`) | Crosscutting | #27692, #28444 | [`../research-catalog/crosscutting/latency-ladder.md`](../research-catalog/crosscutting/latency-ladder.md) | Wave 1 seed | Record Wave 3 room & range metrics |
| `IN_PROGRESS` | UX, Mobile Controls & Accessibility | Crosscutting | #27658, #28272, #28443 | [`../research-catalog/crosscutting/ux-mobile-accessibility.md`](../research-catalog/crosscutting/ux-mobile-accessibility.md) | Wave 1 seed | Queue AccessKit/ARIA canvas starter draft |
| `IN_PROGRESS` | Fail-Closed Security & Jurisdiction Isolation | Crosscutting | #27686, #3401, #9935 | [`../research-catalog/crosscutting/security-fail-closed-jurisdictions.md`](../research-catalog/crosscutting/security-fail-closed-jurisdictions.md) | Wave 1 seed | Update with Wave 3 R2 jurisdiction probe |
| `IN_PROGRESS` | Offline Continuity & Reconnect Revalidation | Crosscutting | #27665, #28175 | [`../research-catalog/crosscutting/offline-sync-revalidation.md`](../research-catalog/crosscutting/offline-sync-revalidation.md) | Wave 1 seed | Link SW fetch-disconnect finding |
| `IN_PROGRESS` | Testing Doctrine (PBT, MBT, Named Oracles) | Crosscutting | #25896, `AGENTS.md` | [`../research-catalog/crosscutting/testing-doctrine-pbt-mbt.md`](../research-catalog/crosscutting/testing-doctrine-pbt-mbt.md) | Wave 1 seed | Track CI gating for `.roc`/`org.json` |
| `IN_PROGRESS` | Declarative Cloudflare & Turso Deployment | Crosscutting | #27686, #8805 | [`../research-catalog/crosscutting/declarative-cf-turso-deploy.md`](../research-catalog/crosscutting/declarative-cf-turso-deploy.md) | Wave 1 seed | Document MCP deploy + Surface 7 rule |

## Change log

- r1 (2026-12-20): Initial living Programme Status & Tracking Hub created in Wave 1 with dashboard, live Cloudflare snapshot, and seeded Recursive Exploration Queue.

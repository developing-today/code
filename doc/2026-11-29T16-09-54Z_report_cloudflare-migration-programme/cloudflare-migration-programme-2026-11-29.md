# Cloudflare migration programme — kickoff record: Drew's ruling, the mcpx answer, and the verified inventory

- **Date:** 2026-11-29
- **Author:** Archer
- **Programme:** [#14866](https://github.com/developing-today/code/issues/14866) — move PM Stack, queues, and all unblocked services to Workers + D1 (Cloudflare-first)
- **Predecessor record:** [Service validation — Cloudflare porting, Turso residency, laptop hard blocks](../2026-11-29T15-42-51Z_report_service-validation/service-validation-2026-11-29.md) (2026-11-29; one of its findings is corrected in §3 below)

## 1. Drew's ruling (2026-11-29 ~09:30 CST)

> "openchamber opencode mcpx bundle dont have to move they are a unit. mcpx in cloudflare I think should exist but can't remember. proceed migrating rest into cloudflare and can keep laptop as a fallback if that's helpful"

- The OpenChamber + OpenCode server + mcpx bundle is **exempt** — it stays on the laptop as a unit (consistent with #14866's own direct-access exception). Nothing in this programme plans or starts moving any of it.
- Everything else migrates to Cloudflare.
- The laptop may remain as a **fallback** where helpful — the settled PM design D2 shape: hosted tier primary; automatic fallback to the laptop tier for reads; writes never auto-fall.

## 2. The mcpx question — answered and verified 2026-11-29

Drew asked whether mcpx exists in Cloudflare. It does — as a door, not as a hosted daemon:

- A Cloudflare Worker named **`mcpx`** is deployed on the fleet account (`234b866b…`): created 2026-11-23T21:00:57Z, deployed 2026-11-23T21:09:11Z (read live 2026-11-29 via the `cf` CLI account worker list; 31 Workers are deployed on the account).
- It serves the single route **mcpx.security.cab** (`workers_dev` off; source `pkgs/mcpx/worker/`). It is an **OAuth 2.1 authorization server + gated, filtered MCP proxy**: it checks the caller (OAuth tokens it issues, or the machine bearer), applies the `ns` selector filter at the JSON-RPC layer, and proxies `/mcp` to the laptop daemon via `mcpx-link.security.cab` (a Cloudflare Access service-token door) → the sandbox-link tunnel → the laptop bridge (127.0.0.1:8932) → the daemon.
- Its only storage binding is **`OAUTH_KV`** (a KV namespace: OAuth clients, pending approvals, hashed codes/tokens). **No D1, no R2.** All mcpx function still executes in the laptop daemon — by design, and now by Drew's exemption ruling as well.
- Live probes 2026-11-29 15:39–15:40 UTC: `GET https://mcpx.security.cab/healthz` → `{"ok":true,"service":"mcpx"}`; `GET /.well-known/oauth-authorization-server` → the full RFC 8414 document exactly as the source specifies (issuer, `/authorize`, `/token`, `/register`, S256 only, scope `mcpx`, service documentation pointing at #13657).
- Issue bookkeeping: the "Worker does not exist on the account" blocker [#13770](https://github.com/developing-today/code/issues/13770) and its CI failure [#13754](https://github.com/developing-today/code/issues/13754) are both **CLOSED** — the first deployment landed 2026-11-23. [#13657](https://github.com/developing-today/code/issues/13657) (the door's specification) remains OPEN for its acceptance list. The mcpx book chapter's "not yet deployed" caveat (drafted 2026-11-24) is stale against the 2026-11-29 probe.
- Recorded on the programme epic: [#14866 comment 7258590975](https://github.com/developing-today/code/issues/14866#issuecomment-7258590975).

## 3. Correction: the fleet-platform D1 move WAS executed

The service-validation record (§1's predecessor) reported the fleet-platform Turso→D1 move (audit [#13844](https://github.com/developing-today/code/issues/13844), items G1–G3) as "designed but never executed", because its GitHub route degraded mid-check; it named this as the open follow-up. Re-checked 2026-11-29 with live reads, **execution records exist and the main cutover landed**:

- [#15611](https://github.com/developing-today/code/issues/15611) (CLOSED): PM Stack host processes — aggregator stores, decision-events sync, gather-quota, quota recorder, external-comms pusher, `scripts/fleet_turso.py` — moved from Turso fleet-platform to D1 fleet-platform through the d1-gateway Worker, with a `FLEET_PLATFORM_URL` rollback path.
- [#15671](https://github.com/developing-today/code/issues/15671) (CLOSED): the github-ci Worker's ci_events writes and the pruner moved to D1; the cutover delta was made FK-safe, with `--lagging` semantics for writers that cannot be held (D1 may trail the source there, never lead).
- [#14840](https://github.com/developing-today/code/issues/14840) (CLOSED): the queue and dispatch jobs stores moved to D1 the same way (the broker has run on D1 via a systemd drop-in since 2026-11-26).
- Verified live 2026-11-29 via the `cf` CLI: D1 `fleet-platform` (`57d15925-b0b8-4466-a92c-c200a6af4c45`, created 2026-11-25T03:14:57Z) holds 93 tables / ~530 MB, seeded by the fleet-queue-backup export (its `_fleet_queue_backup_meta` records `exported_at: 2026-11-25T11:11:17Z`) and live since the #15611/#15671 switch.
- **Remainder:** the push registry flip — [#15561](https://github.com/developing-today/code/issues/15561) (OPEN; slice 1, the switchable store, and slice 2, the copy + hash-verify tooling, are closed; the flip itself is outstanding, so Turso is still the registry default) — plus the trailing `--lagging` tables (e.g. `agent_mirror_*`; newest scheduler-run row in D1 is dated 2026-11-06) and fleet-mirror's retirement once parity is proven.
- This correction is also recorded on the audit issue: [#13844 comment 7258601380](https://github.com/developing-today/code/issues/13844#issuecomment-7258601380).

## 4. Migration inventory

Estate facts verified live 2026-11-29 via the `cf` CLI (account `234b866b…`) unless noted: 31 Workers deployed (several deployed within the last 24h — the hosted tier is current); D1 databases provisioned include `fleet-queue` (live), `fleet-platform` (live, §3), `fleet-mirror`, `fleet-dispatch-jobs`, `bedside-and-away`, `voice-line-ledger`, `pm-service`, `decision-events`, `fleet-config`. **Provisioned is not migrated:** D1 `fleet-mirror`, `bedside-and-away`, and `voice-line-ledger` were empty shells (only the `_cf_KV` system table) at first read today.

| Item | State today | Target / remainder | Laptop fallback | Issue |
|---|---|---|---|---|
| fleet-platform (telemetry mirror & aggregates) | Live on D1 for PM Stack + github-ci paths (§3); was 87% of all estate writes while on Turso (2026-11-23 audit) | Push registry flip; trailing `--lagging` tables; fleet-mirror retirement | Turso copy readable until parity proven | [#15561](https://github.com/developing-today/code/issues/15561), [#13844](https://github.com/developing-today/code/issues/13844) |
| Queue broker process / door cutover | Store live on D1 (#14840). CF-2b end-state decided: the broker becomes a client of the hosted door; the laptop keeps local transports + fan-out. Both CF-2b prerequisites — door caller-auth [#14978](https://github.com/developing-today/code/issues/14978) and the schema gap [#14985](https://github.com/developing-today/code/issues/14985) — are **CLOSED**, so the live shadow + cutover is unblocked on its own terms. Today's broker-path failures are the incident on [#16762](https://github.com/developing-today/code/issues/16762) | CF-2b live shadow window, then cutover | Laptop broker process | [#14987](https://github.com/developing-today/code/issues/14987) (CF-2b) |
| pm-notify function | Worker deployed 2026-11-26, but its feed is the laptop aggregator and the dead-man's-switch proof is open. **Live failure 2026-11-29:** silent since 12:40:32Z, snapshotSeq stuck at 16, the silent-alert reached **0 subscriptions** — evidence on [#14950 comment 7258597464](https://github.com/developing-today/code/issues/14950#issuecomment-7258597464) | A subscription set that reaches Drew + a hosted feed path; the CF-10 drill (silence → push → recovery → push) as proof | Laptop aggregator feed (D2 read fallback) | [#14950](https://github.com/developing-today/code/issues/14950) (CF-10) |
| PM aggregator function | Laptop process; decisions store + fleet feed on laptop disk; tier-1 hosted reads exist by design in front of it | Hosted surfaces/read waves (CF-5 family), front door + tunnel tier (CF-4), consolidation into pm-core | Laptop aggregator is the tier-2 fallback | [#14944](https://github.com/developing-today/code/issues/14944), [#14967](https://github.com/developing-today/code/issues/14967)–[#14970](https://github.com/developing-today/code/issues/14970), [#8570](https://github.com/developing-today/code/issues/8570) |
| pm-dispatch control plane | Jobs **store** already D1 (#14840; D1 `fleet-dispatch-jobs` holds the jobs table, 6 rows, newest 2026-11-23 — the programme is quiet); the dispatch programme still runs on the laptop | Hosted control plane (Worker + scheduled triggers) over the D1 store; execution arms stay with their session homes (laptop OpenCode = exempt unit; Actions exec = already hosted) | Laptop dispatcher as fallback executor on the same D1 store | [#16850](https://github.com/developing-today/code/issues/16850) (new, 2026-11-29) |
| Fleet conductor | Laptop programme, no Cloudflare presence; silent ~29h at kickoff because its scheduler is stood down (the silence is owned by the #15123 family, not this programme) | Hosted control plane (Worker + Cron Triggers + D1 state) with a recorded single-driver handover rule | Laptop conductor | [#16851](https://github.com/developing-today/code/issues/16851) (new, 2026-11-29) |
| voice-line-ledger | Live in Turso (Worker's `TursoClient`, `pm-stack/voice-line-worker/src/ledger.ts`); D1 namesake provisioned 2026-11-25, was an empty shell | D1 cutover — **started 2026-11-29, see §5** | — | [#16852](https://github.com/developing-today/code/issues/16852) (new, 2026-11-29) |
| notes-submissions | Live in Turso, small; no D1 provisioned yet; its DB token **is** in the fleet secrets broker by name (`turso.notes-submissions-token`) | Provision D1, copy, retarget, retire Turso | — | [#16852](https://github.com/developing-today/code/issues/16852) |
| bedside-and-away | Live in Turso, small; D1 namesake provisioned but empty; a `bedside-and-away-backend` Worker exists | Owned by its own product programme — only the Turso retirement is tracked here | — | epic [#11967](https://github.com/developing-today/code/issues/11967) |
| muse-meta (coordination store) | Live in Turso (638K rows at the 2026-11-23 audit); audit verdict G6 MOVE-WITH-BRIDGE, low priority; no D1 yet | D1 with a bridge period | Turso until bridge parity | [#13844](https://github.com/developing-today/code/issues/13844) |
| fleet-mirror | Live lagging Turso copy of fleet-platform; D1 namesake an empty shell | **Retires** after fleet-platform parity — not a migration | — | follows #15561 / #13844 |
| Frozen staging/recovery copies (8 Turso DBs, 2026-11-17/18) | Frozen | **Retire** — cleanup, not migration | — | [#13844](https://github.com/developing-today/code/issues/13844) |
| fleet-queue Turso copy | Frozen since the 2026-11-25 D1 cutover, but still read as if current by the monitor digest + turso-exec tooling | Repoint readers at the live broker/D1, then retire the copy | — | [#2154](https://github.com/developing-today/code/issues/2154) |

**Stays in Turso by design — never migrate:** Atlas (33 DBs; audit G7, native libSQL vector search) and great-star-lord.

**Noted, not sliced here:** pm-service's tenant store is libSQL-HTTP with an unverified endpoint (its D1 namesake exists, created 2026-11-27) — endpoint verification folds into the CF-5c slice ([#14969](https://github.com/developing-today/code/issues/14969)); the fleet-hosted non-queue doors (RP/tenancy) are deployed and, with caller-auth now landed (#14978), their remaining wiring belongs to the id programme; the PM console's Turso admin module retires as the stores above retire.

**Desktop Commander:** its door Worker is hosted (created/deployed 2026-11-23, route commander.security.cab), but the process executes commands against the laptop's own filesystem — machine-bound by nature, like the exempt bundle. Treated as laptop-unit in practice; recorded here in case Drew wants it treated differently.

## 5. First slice started — voice-line-ledger (#16852)

Executed 2026-11-29, recorded on [#16852 comment 7258658229](https://github.com/developing-today/code/issues/16852#issuecomment-7258658229):

- The ledger schema was verified from source (`ensureSchema` in `ledger.ts`): `sessions` + `status_snapshots`.
- **Both tables were created in D1 `voice-line-ledger`** with exactly those definitions (via the `cf` CLI) and read back — the D1 is no longer an empty shell.
- The flip follows the proven d1-gateway pattern (#14835, #15611): the gateway serves the Turso pipeline protocol over D1, so the retarget is a `TURSO_URL` change in `wrangler.toml` + `cloudflare.config.ts`, no ledger code changes.
- Remaining, in order: (1) row copy via the repo's cutover tooling (`infra/fleet-queue-backup/bin/delta_to_d1.py`) from a seat holding the voice-line DB token — the token is a Worker/GitHub-environment secret, **not in the fleet secrets broker by name** (checked 2026-11-29), so this step waits on the laptop seat or on escrowing the token into the broker by name; (2) the flip PR; (3) live verification (a real call's session row read back from D1); (4) Turso retirement.

## 6. Sequencing and what waits on the laptop

Laptop-independent first: #15561 flip → #16852 small stores → #14987 CF-2b shadow/cutover → #16850 / #16851 control planes → the aggregator family (#14944, #14967–#14970, #8570).

**Waiting on the laptop leg, precisely:** verifying the aggregator's on-disk store contents for its data move; any writer that exists only as a laptop process until its hosted replacement lands (the current dispatch runner for #16850, the conductor for #16851); the voice-line row copy (§5, token seat); final parity checks against laptop-fed writers for the trailing fleet-platform tables. Nothing else in this inventory waits on the laptop.

**Needs Drew:** nothing at kickoff. The one judgment call taken without him, recorded for correction: Desktop Commander treated as laptop-unit in practice (§4) because its process is the laptop's filesystem by nature.

— Archer, 2026-11-29

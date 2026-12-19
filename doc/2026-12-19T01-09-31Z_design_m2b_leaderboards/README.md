# M2b Design: Universal `id.leaderboard/v1`, Trust Provenance, Hard Pool Exclusion & `#27669`/`#27700` Integration

- **UTC Timestamp:** `2026-12-19T01-09-31Z` (updated for Iteration 2 remediation)
- **Status:** Active design & implementation record
- **Milestone / Lane:** M2b (`feat/m2b-universal-leaderboards`)
- **Epic & Tracking:** `#27657`, `#27664`, `#27700`, `#27962` (refs merged PR `#27669`, M2a PR `#27950`, `doc/super/status.md` `S13.8`–`S13.11`)

---

## 1. Scope & Architecture

M2b generalizes Launchpad's `/try/league/api` (`pkgs/id-explorer/src/league.mjs`) and Super's personal/official scoring primitives (`pkgs/id-explorer/super/{boards,sdk,scores}.mjs`) into the universal **`id.leaderboard/v1`** contract while preserving 100% legacy compatibility for Midway, Pacifism (`21..28`), and Wake Rush (`src/wake-league.mjs`, with optional `isHidden = null` moderation hook).

### 1.1 Backwards-Compatible Routing, Optional `env`, & Fail-Closed D1 Errors
- `leagueResponse(request, storage, actor, admit, env = null)` accepts an optional 5th `env` argument without editing `src/public.ts`.
- `d1TableExists()` treats **only** SQLite missing-table errors (`/no such table/i`) as `false` and re-throws transient D1 errors (returning HTTP `503` on reads instead of masquerading as empty `sources.runsPublic: false`).
- When `env?.GRAPH` is absent or `runs_public` does not exist, `GET` reads **fail closed** with `sources.runsPublic: false` and `rows: []` (zero fabricated `verified` rows).
- On `POST` with `message.runId`, verification **fails closed** with HTTP `503` if `!env?.GRAPH`, `runs_public` is missing, or D1 throws; `404` if unknown `runId`; `403` if `owner !== viewer`, `app_id !== scope`, or `isPoolExcluded(app_id)`; and `400` if `runs_public.offline !== 0` without `offline: true`.
- **Follow-up required:** `pkgs/id-explorer/src/public.ts:167-171` must pass `this.env` as the 5th argument so live `id-launchpad` `/try/league/api` queries D1 `runs_public` (`#27962` item 1).

### 1.2 Hard Pool Exclusion (First, Before Routing & On Every Read)
- `src/league.mjs` (`isPoolExcluded`), `super/boards.mjs` (`isPoolGame`), and `super/sdk.mjs` (`isExcludedPool`) share identical normalization: fast non-Unicode-property strip (`POOL_FAST_STRIP_RE`) followed by `\p{M}\p{Cc}\p{Cf}` + filler/soft-hyphen/BiDi strip (`POOL_STRIP_RE`) **before** up to 5 safe `decodeURIComponent` passes, collapsing `[\s_./\\-]+ -> "-"`, `NFD` + strip + `NFKC` + strip, lowercasing, and matching exact + separator-stripped flat forms of:
  `{"pool", "super-backroom-pool", "backroom-pool", "super-pool", "pool-table", "backroom-pool-table", "super-pool-table", "super-backroom-pool-table"}`.
- Stripping before `NFKC` keeps 500 KB `\u200b` inputs fast (`< 5 ms` / well under `50 ms` test guard).
- Verified **0 false positives** across all **286 unique app IDs** (`284` `src/packaged.json` entries, `82` `midway` games, `285` `pkgs/id/apps/` dirs), explicitly keeping **`pool-chemistry`** allowed.
- On `GET` for excluded Pool (both `?scope=` and `?game=`): HTTP `200`, `{ format: "id.leaderboard/v1", scope, disabled: true, reason: "pool_has_no_score", rows: [], selfReportedRows: [], stepAssistedRows: [], offlineRows: [] }`, `cache-control: private, no-store`, `x-content-type-options: nosniff`, **no CORS header**.
- On `POST` for excluded Pool: HTTP `403`, `{ disabled: true, reason: "pool_has_no_score", error: "Pool has no score or leaderboard." }` before initializing tables or persisting anything.
- `super/boards.mjs` returns `{ ok: false, disabled: true, reason: "pool_has_no_score" }` from `record()`, drops tainted Pool and JS prototype-key rows (`__proto__`, `constructor`, `prototype`, `toString`, `valueOf`, `hasOwnProperty`) from `personal()`, hides `Add last round` and `api.boardSource` in `boards()` (even when a non-pool game is paired with a Pool `api.boardSource`), and rejects Pool aliases in `signedStandings()`.
- `super/sdk.mjs` keeps replay (`ok: true`) functional for Pool transcripts while forcing `candidate: false`, `eligible: false`, attaching `leaderboard: { disabled: true, reason: "pool_has_no_score" }`, and refusing to call `authorize` in `assessScore()`.

### 1.3 Strict Trust Provenance, Disjoint Buckets & `mode` AND `trust` Intersection
- `runs_public` rows from M2a (`src/runs.mjs`) are fetched via a **single** filtered SQL scan (`app_id=? AND status='ended' AND score IS NOT NULL`, plus strict `settings_hash` cohort filter and `offline=0` when `!includeOffline`).
- Strict read-side classification (defense in depth, zero `Number(null)` or string coercion):
  - Non-`ended` status, non-`number`/non-finite/`< 0`/`> 1e9` scores (`-0` normalized to `0`), invalid `owner`, or non-finite `updatedAt` (fallback `ended_at` / `started_at`) are skipped.
  - `row.offline !== 0` -> `trust: "offline"`, `badge: nextTickAssisted ? "offline * · step-assisted" : "offline *"`, `offlineMarker: "*"` (hidden unless `includeOffline=true`; `NULL`/corrupt `offline` fails closed as offline).
  - `row.trust === "verified" && row.offline === 0 && row.replayed === 1 && row.next_tick_assisted === 0 && row.settings_changed === 0 && row.restarted === 0` -> `trust: "verified"`, `badge: "verified"`.
  - Everything else (including pre-verify, synthetic `run_starter_404`, `NULL` flags, `next_tick`, `settings_changed`, `restarted`, and forged `trust="audited"` rows) -> `trust: "self_reported"`, `badge: nextTickAssisted ? "step-assisted" : "self-reported"`.
- **Disjoint buckets with zero shared mutable row references:**
  - `verifiedMap`: `(audited | verified) && !offline && !nextTickAssisted && !adjusted`
  - `selfMap`: `self_reported && !offline && !nextTickAssisted`
  - `stepMap`: `nextTickAssisted && !offline` (`badge: "step-assisted"`)
  - `offlineMap`: `offline` (populated only when `includeOffline === true`)
  - `finalizeBucket()` clones every entry (`{ ...row }`) before assigning ranks (`groupByTrust: true` on `selfReportedRows`, `stepAssistedRows`, `offlineRows`, and `trust=all`).
- **`mode` and `trust` are strict intersection (AND) filters** (`mode=next_tick` never overrides explicit `trust`):
  - `mode=next_tick` + `trust=verified|audited|verified_tier` -> `rows: []`
  - `mode=next_tick` + `trust=self_reported|step_assisted` -> `stepAssistedRows`
  - `mode=next_tick` + `trust=offline` -> `includeOffline ? offlineRows.filter(r => r.nextTickAssisted) : []`
  - `mode=next_tick` + `trust=all` -> disjoint online + optional offline step-assisted rows sorted by `compareLeaderboardRows`
  - `mode=continuous` + `trust=step_assisted` -> `rows: []`
  - Default (`trust` omitted/`verified_tier`, `mode` omitted/`continuous`) -> strictly `verifiedRows`.
- Client `POST` claims in `league_entries` reject server-owned fields and prototype-pollution keys, accept case-insensitive `content-type: application/json`, reject `cohort` values `"all"`, `"."`, `".."`, cap distinct cohorts per `(id, scope)` at `32` (`409` on overflow), and always assign `offline ? "offline" : "self_reported"`.
- **`super/scores.mjs` exact 4-key room-projection contract preserved:** `openScores(sql).read()` returns `{ name, points, at, tag }` without adding `trust`, keeping `doc/super/bench/ranked-socket.mjs` (`S4.14`) passing unchanged. Per `pkgs/id-explorer/super/scores.md:31-33`, DO-simulated Rally turns prove legal controls within timing budget — not anti-bot proof — and durable bests can outlive evicted input events (`#27700`).
- `super/boards.mjs` relabels non-offline personal rows to `"Self-reported"` (and `"Offline *"` when offline), enforces UTF-8 byte length (`<= 65536` bytes), fail-closed `hasProtoKey` (`depth > 32` or cycle -> reject), rejects BiDi/invisible/control/filler chars in `name`, rejects `-0` scores and contradictory `(verified|audited) + nextTickAssisted: true`, and strictly validates `avatarP2` (`p2:` bounds `[36,16,12,12,8,8,10,16]`).

### 1.4 Privacy, Cohort Isolation, Permanent Withdrawal Watermarks, Moderation & `S13.11`
- Identity enrichment reads `profile_cards`, `league_players`, and `display_profiles` (sanitizing `lp?.name` and `dp?.alias` via `validText(..., 24)` before falling back to memoized `defaultAlias(trueColor(id))` / `encodePortrait(portraitFor(id))`), **never** reading `private_names`. `validText` rejects `\p{Cc}\p{Cs}\p{Cf}\p{Bidi_Control}\p{Zl}\p{Zp}\u00ad\u061c\u3164\uffa0` and blank-after-strip.
- `cohort=default` (omitted or explicit) is strictly isolated: `league_entries` filters `cohort='default'`; `runs_public` filters `(settings_hash='default' OR settings_hash='' OR settings_hash IS NULL)`; `league_scores` matches Midway `difficulty=2` (and `0` rows for Pacifism, which only has `21..28`); `wake_rankings` matches `difficulty=0 AND stage=0 AND lap=0` (`"0".."2"` -> `d:0:0`; `"d:s:l"` -> exact). `cohort=all` explicitly mixes cohorts.
- `filter=friends` (auth `401`) unions `viewer`, `league_follows`, `social_edges (blocked=0)`, and `social_pairs (accepted=1)`, excluding only `viewer`'s own `social_edges (blocked=1)` peers.
- `page:<32hex>` returns uniform **`404`** (zero existence oracle) for missing or unauthorized non-public pages; owners may `GET` (even without `filter=mine`) and `POST`; non-owner `POST` returns uniform `404`.
- **Permanent withdrawal watermarks:** `action: "withdraw"` deletes DO tables (`league_follows`, `wake_rankings`, `league_scores`, `league_entries`, `league_players`), upserts `league_optout(id, withdrawn_at)`, and upserts `league_optout_watermarks(id, withdrawn_at = MAX(withdrawn_at, now))`. Rejoining via `action: "profile"` deletes only `league_optout`, keeping `league_optout_watermarks` permanently so pre-withdrawal `runs_public` rows (`!(started_at > cutoff && ended_at > cutoff && updated_at > cutoff)`) stay suppressed across all scopes even if later re-verified.
- `league_moderation` filters both generalized `generalizedStandings()` and legacy `standings()` / `wakeStandings()` (via optional 4th `isHidden = null` param) *before* competition ranking and `LIMIT 100`.
- `compareLeaderboardRows` defines a strict 10-field weak order (`Object.hasOwn(TRUST_ORDER, t)` -> `nextTickAssisted` -> `offline` -> `adjusted` -> `score DESC` -> `updatedAt ASC` -> `playerId ASC` -> `cohort ASC` -> `runId ASC` -> `scope ASC`). `mergeShardStandings` normalizes `scope`/`appId`/`game`, rejects invalid/negative/`> 1e9` scores (`-0 -> 0`), demotes assisted/adjusted `verified`/`audited` rows to `self_reported`, intersects `mode` and `trust`, deduplicates via `JSON.stringify` tuple keys, and is verified against an independent reference oracle for commutativity, associativity, and idempotence (`S13.11`).

---

## 2. Measured Query Latency & Scaling Path

- In-memory `node:sqlite` benchmark (single `settings_hash` cohort in `runs_public`, `LIMIT 100`, 5 warm-up iterations + **25 measured samples**, nearest-rank `p50/p95/p99` where `p99` of 25 samples equals `max`):
  - Iteration 1 baseline (before single-scan refactor, 3 `ROW_NUMBER()` window scans): `N=1000`, `p50=66.61 ms`, `p95=161.95 ms`, `p99=193.57 ms`.
  - Iteration 2 unmemoized fallback profile (`N=1000`, 25 samples, `17.89 ms` raw SQLite scan + `15.65 ms` `100x portraitFor` hashing): `p50=36.07–46.74 ms`, `p95=65.97–82.04 ms`, `p99=102.17–109.67 ms` (`max=109.67 ms`; under parallel test load up to `p95=131.50 ms`).
  - Iteration 2 with bounded pure-function memoization (`DEFAULT_IDENTITY_CACHE`, max 4,096 entries, warm `task-76`, `--test-concurrency=1`):
    - **`N=1000`:** `p50=23.04 ms`, `p95=31.32 ms`, `p99=35.36 ms`, `max=35.36 ms`
    - **`N=2000`:** `p50=42.68 ms`, `p95=78.20 ms`, `p99=83.67 ms`, `max=83.67 ms`
- **Path to `< 10 ms` / `< 1 ms` and `10x`+ scale (`#27962` item 5):**
  1. Add D1 covering index `runs_public_board(app_id, status, settings_hash, offline, score DESC, updated_at ASC, owner ASC)` in `src/runs.mjs` (deferred to keep `src/runs.mjs` untouched in M2b).
  2. Materialize per-`(app_id, cohort)` top-100 shard tables / DO-cached snapshots updated incrementally on verified run completion.
  3. Fan out cross-game global boards via `mergeShardStandings()` across per-game shards (`S13.11`).

---

## 3. Out-of-Scope Defects Tracked in Follow-Up Issue (`#27962`)

1. `pkgs/id-explorer/src/public.ts:167-171` — pass `this.env` as 5th argument to `leagueResponse(...)` so live `id-launchpad` `/try/league/api` reads D1 `runs_public`.
2. `pkgs/id-explorer/super/avatars/{achievements,bubbles,sprites-25d}.mjs` — `/pool/i` substring regex falsely excludes `pool-chemistry`.
3. `pkgs/id-explorer/super/world.mjs:535` vs `613` — `rallyScores.rev` mismatch (`+1` on withdraw vs `next.rev` on credit).
4. `pkgs/id-explorer/super/main.mjs:702-703` (`api` omits `boardSource`) and `super/main.mjs:762` (`boards(api)` call site) — `api.boardSource` not wired yet.
5. D1 covering index `runs_public_board` + remaining `#27700` live Rally/DO lease & `50/150/300/600ms` latency-window checks.

---

## 4. Verification Criteria

**Verified when:** ALL of the following hold simultaneously inside `/tmp/wt-m2b-leaderboards`:
1. `node --test --test-concurrency=1 test/league.test.mjs test/league-generalized.test.mjs test/wake-records.test.mjs test/midway-scores.test.mjs` passes (`21/21`, including independent `S13.11` oracle, mutant kills `M1`/`M14`/`M10c`/`M17`/`M25`, `VETO-1`/`VETO-2`, `H-1`/`H-2`/`H-3`, synthetic `run_starter_404` & `runs_public` D1 shim — note: end-to-end `src/runs.mjs` `STARTER=404/500` runs in M2a — `#27669`, `#27700` 10+ accounts, `N=1000` `p95 < 100 ms` + `N=2000` stats, and Miniflare `workerd`).
2. `node --test --test-concurrency=1 super/*.test.mjs` passes with zero failures (including `M23` and `'View official scores'` click DOM rendering in `super/boards.test.mjs`), and `super/boards.mjs` keeps only `./sdk.mjs` static import while `super/sdk.mjs` and `super/scores.mjs` keep zero static imports.
3. `node doc/super/bench/ranked-socket.mjs` exits `0` (`S4.14`).
4. `./node_modules/.bin/esbuild src/public.ts --bundle --format=esm --external:cloudflare:* --external:node:* --outfile=/dev/null` exits `0`.
5. `python3 -I scripts/research_workflow.py check` exits `0`.

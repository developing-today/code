# M2b Design: Universal `id.leaderboard/v1`, Trust Provenance, Hard Pool Exclusion & `#27669`/`#27700` Integration

- **UTC Timestamp:** `2026-12-19T01-09-31Z`
- **Status:** Active design & implementation record
- **Milestone / Lane:** M2b (`feat/m2b-universal-leaderboards`)
- **Epic & Tracking:** `#27657`, `#27664`, `#27700` (refs merged PR `#27669`, M2a PR `#27950`, `doc/super/status.md` `S13.8`–`S13.11`)

---

## 1. Scope & Architecture

M2b generalizes Launchpad's `/try/league/api` (`pkgs/id-explorer/src/league.mjs`) and Super's personal/official scoring primitives (`pkgs/id-explorer/super/{boards,sdk,scores}.mjs`) into the universal **`id.leaderboard/v1`** contract while preserving 100% legacy compatibility for Midway, Pacifism (`21..28`), and Wake Rush (`src/wake-league.mjs`).

### 1.1 Backwards-Compatible Routing & Optional `env`
- `leagueResponse(request, storage, actor, admit, env = null)` accepts an optional 5th `env` argument without editing `src/public.ts`.
- When `env?.GRAPH` is absent or `runs_public` does not exist, reads **fail closed** with `sources.runsPublic: false` (zero fabricated `verified` rows).
- **Follow-up required:** `pkgs/id-explorer/src/public.ts:167-171` must pass `this.env` as the 5th argument so live `id-launchpad` `/try/league/api` queries D1 `runs_public`.

### 1.2 Hard Pool Exclusion (First, Before Routing & On Every Read)
- Both `src/league.mjs` (`isPoolExcluded`) and standalone `super/boards.mjs` (`isPoolGame`) / `super/sdk.mjs` (`isExcludedPool`) normalize candidate IDs via up to 2 safe `decodeURIComponent` passes, NFKC normalization, `\p{Cf}` format-character stripping (zero-width/BiDi), whitespace trimming, lowercasing, collapsing `[\s_/-]+ -> "-"`, and matching both the exact alias set and separator-stripped flat set:
  `{"pool", "super-backroom-pool", "backroom-pool", "super-pool", "pool-table", "super-backroom-pool-table"}`.
- Verified **0 false positives** across all **286 unique app IDs** (`284` `src/packaged.json` entries, `82` `midway` games, `285` `pkgs/id/apps/` dirs), explicitly keeping **`pool-chemistry`** allowed.
- On `GET` for excluded Pool (both `?scope=` and `?game=`): HTTP `200`, `{ format: "id.leaderboard/v1", scope, disabled: true, reason: "pool_has_no_score", rows: [], selfReportedRows: [], stepAssistedRows: [], offlineRows: [] }`, `cache-control: private, no-store`, `x-content-type-options: nosniff`, **no CORS header**.
- On `POST` for excluded Pool: HTTP `403`, `{ disabled: true, reason: "pool_has_no_score", error: "Pool has no score or leaderboard." }` before initializing tables or persisting anything.
- `super/boards.mjs` returns `{ ok: false, disabled: true, reason: "pool_has_no_score" }` from `record()`, drops tainted Pool rows from `personal()`, hides `Add last round` and `api.boardSource` in `boards()`, and rejects Pool aliases in `signedStandings()`.
- `super/sdk.mjs` keeps replay (`ok: true`) functional for Pool transcripts while forcing `candidate: false`, `eligible: false`, attaching `leaderboard: { disabled: true, reason: "pool_has_no_score" }`, and refusing to call `authorize` in `assessScore()`.

### 1.3 Strict Trust Provenance & Segregation (Zero Laundering)
- `runs_public` rows from M2a (`src/runs.mjs`) are fetched via a **single** filtered SQL scan (`app_id=? AND status='ended' AND score IS NOT NULL`, plus `settings_hash=?` for explicit cohorts and `offline=0` when `!includeOffline`) — eliminating 3–4 redundant `ROW_NUMBER()` window scans and temp B-tree sorts.
- Strict read-side classification (defense in depth):
  - `offline === 1` -> `trust: "offline"`, `badge: "offline *"`, `offlineMarker: "*"` (excluded unless `includeOffline=true`).
  - `trust === "verified" && replayed === 1 && offline === 0 && next_tick_assisted === 0 && settings_changed === 0 && restarted === 0` -> `trust: "verified"`, `badge: "verified"`.
  - Everything else (including pre-verify, `STARTER=404/500`, `next_tick`, `settings_changed`, `restarted`, and forged `trust="audited"` rows) -> `trust: "self_reported"`, `badge: nextTickAssisted ? "step-assisted" : "self-reported"`.
- Client `POST` claims in `league_entries` explicitly reject server-owned fields (`trust`, `replayed`, `verified`, `audited`, `rank`, `eligible`, `playerId`, `id`, `owner`, `badge`, `offlineMarker`) and prototype-pollution keys (`__proto__`, `constructor`, `prototype`), always assigning `offline ? "offline" : "self_reported"`.
- Default `rows` returns **strictly `verifiedRows`** (`["audited", "verified"]`, non-assisted, non-offline, non-adjusted), sorted `score DESC, updatedAt ASC, playerId ASC` with competition ranks (`1, 1, 3`). Companion buckets `selfReportedRows`, `stepAssistedRows`, and `offlineRows` remain segregated. `trust=all` orders by `TRUST_ORDER (audited < verified < self_reported < offline)` before `score DESC` so forged `self_reported` totals cannot outrank verified runs.
- `super/scores.mjs` annotates `openScores(sql).read()` rows with `trust: "audited"` (without modifying `rally_best_v1` schema or exposing `actor`), explicitly noting DO simulation enforces legal controls within timing budget rather than anti-bot proof (`#27700`).
- `super/boards.mjs` relabels non-offline personal rows from `"Online"` to `"Self-reported"` (and `"Offline *"` when offline), enforces UTF-8 byte length (`<= 65536` bytes) in `signedStandings()`, rejects prototype-pollution keys, strictly validates optional `avatarP2` (`p2:` bounds `[36,16,12,12,8,8,10,16]`), `trust`, and `nextTickAssisted`, and guards `api.boardSource` against mismatched games.

### 1.4 Privacy, Withdrawal, Moderation, `#27669` & `S13.11` Shard Merge
- Identity enrichment reads `profile_cards` (`validPortrait`), `league_players`, and `display_profiles` (falling back to `encodePortrait(portraitFor(playerId))` and `defaultAlias(trueColor(playerId))`), **never** reading `private_names`.
- `filter=friends` (requires auth `401`) unions `viewer`, `league_follows`, `social_edges (blocked=0)`, and `social_pairs (accepted=1)`, excluding only `viewer`'s own `social_edges (blocked=1)` peers (never leaking another user's blocks).
- `page:<32hex>` scopes fail closed unless `pages` table has `scope='public'` or owner match under `filter=mine` (`404`/`403` otherwise).
- `action: "withdraw"` works even without a `league_players` row: deletes `league_follows`, `wake_rankings`, `league_scores`, `league_entries`, `league_players`, and upserts a `league_optout(id, withdrawn_at)` tombstone suppressing previously published `runs_public` rows until explicit `action: "profile"` opt-back-in.
- `league_moderation(target_key, kind, scope, reason, created_at)` provides a fail-closed DO-level moderation primitive hiding moderated players or runs on read without exposing any unauthenticated mutation endpoint.
- Pure exported `mergeShardStandings(shards, opts)` proves **`S13.11`**: `topN(mergeShardStandings(perGameShards)) === topN(global)` with ties, trust ordering, and Pool exclusion.
- `#27669` flagship apps (`shogi`, `rhythm-lanes`, `connect-four`, `reversi`, `mancala`, `checkers`, `chess`, `metronome-tap-tempo`) plus `pool-chemistry` all rank cleanly through `?scope=<appId>` with `metric` and `cohort`.

---

## 2. Measured Query Latency & Scaling Path

- In-memory `node:sqlite` benchmark (`1,000` verified `runs_public` rows in a single `settings_hash` cohort, `25` iterations, `LIMIT 100` + `avatarP2`/`displayName` enrichment):
  - Before single-scan refactor (3 `ROW_NUMBER()` window scans): `p50=66.61 ms`, `p95=161.95 ms`, `p99=193.57 ms`
  - After single-scan refactor (1 filtered `runs_public` scan): `p50=18.89–28.96 ms`, `p95=45.79–49.06 ms`, `p99=47.78–51.54 ms` (**3.8–4.0x faster p99**, under the `100 ms` bar; `>= 10 ms` remaining primarily from SQLite row scan + `portraitFor` hashing of 100 rows).
- **Path to `< 10 ms` / `< 1 ms` and `10x`+ scale:**
  1. Add D1 covering index `runs_public_board(app_id, settings_hash, trust, replayed, offline, score DESC)` (avoided in M2b to keep `src/runs.mjs` untouched).
  2. Materialize per-`(app_id, cohort)` top-100 shard tables / DO-cached snapshots updated incrementally on verified run completion, eliminating full-cohort scans on read.
  3. Fan out cross-game global boards via `mergeShardStandings()` across per-game shards (`S13.11`).

---

## 3. Out-of-Scope Defects Tracked in Follow-Up Issue (`#27962`)

1. `pkgs/id-explorer/src/public.ts:167-171` — pass `this.env` as 5th argument to `leagueResponse(...)` so live `id-launchpad` `/try/league/api` reads D1 `runs_public`.
2. `pkgs/id-explorer/super/avatars/{achievements,bubbles,sprites-25d}.mjs` — `/pool/i` substring regex falsely excludes `pool-chemistry`.
3. `pkgs/id-explorer/super/world.mjs:535` vs `613` — `rallyScores.rev` mismatch (`+1` on withdraw vs `next.rev` on credit).
4. `pkgs/id-explorer/super/main.mjs:702-703` — `api.boardSource` not wired into `boards(api)`.
5. D1 covering index `runs_public_board` + remaining `#27700` live Rally/DO lease & `50/150/300/600ms` latency-window checks.

---

## 4. Verification Criteria

**Verified when:** ALL of the following hold simultaneously inside `/tmp/wt-m2b-leaderboards`:
1. `node --test test/league.test.mjs test/league-generalized.test.mjs test/wake-records.test.mjs test/midway-scores.test.mjs` passes (`20/20`, including seeded PBT/MBT, `runs_public` D1 shim, `STARTER=404/500`, `#27669`, `#27700` 10+ accounts & 1000-row `< 100 ms`, and Miniflare `workerd`).
2. `node --test --test-concurrency=1 super/*.test.mjs` passes with zero failures, and `super/boards.mjs` keeps only `./sdk.mjs` static import while `super/sdk.mjs` and `super/scores.mjs` keep zero static imports.
3. `./node_modules/.bin/esbuild src/public.ts --bundle --format=esm --external:cloudflare:* --external:node:* --outfile=/dev/null` exits `0`.
4. `python3 -I scripts/research_workflow.py check` exits `0`.

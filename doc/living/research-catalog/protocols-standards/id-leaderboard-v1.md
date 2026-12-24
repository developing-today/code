# `id.leaderboard/v1` Trust-Provenance Standings

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27664`, `#27700`, `#27962`
- **Related Entries:** [`id-run-v1.md`](id-run-v1.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

`id.leaderboard/v1` defines a multi-scope leaderboard response and ingestion contract separating verified/audited runs from self-reported and offline runs, with explicit shard-merge support and moderation/opt-out watermarks.

## 2. Architecture / Mechanics / Specification

- Served at `/try/league/api?scope=<app>` (`pkgs/id-explorer/src/league.mjs`).
- Strict trust-provenance vocabulary (`league.mjs`): `TRUST_LEVELS` (`audited`, `verified`, `self_reported`, `offline`), `TRUST_FILTERS` (`verified_tier`, `verified`, `audited`, `self_reported`, `offline`, `step_assisted`, `all`), `MODES` (`continuous`, `next_tick`), and `FILTERS` (`global`, `friends`, `mine`). Client score claims never self-upgrade trust (`FORBIDDEN_SCORE_KEYS` stripped).
- Fail-closed `runs_public` & `runId` handling (`503` on missing `env.GRAPH`/table or transient pre-commit D1 failure; honest `standingsUnavailable: true` post-commit).
- Disjoint `offlinePlain` and `offlineStep` buckets; canonical Pool exclusion in `pkgs/id-explorer/src/pool-id.mjs` blocks 8 `POOL_EXCLUDED_IDS` (`pool`, `super-backroom-pool`, `backroom-pool`, `super-pool`, `pool-table`, `backroom-pool-table`, `super-pool-table`, `super-backroom-pool-table`) with invisible-character stripping, up to `MAX_PERCENT_DECODE_ROUNDS = 16` percent-decode passes (fail-closed on residual `%` in strict mode), and NFD/NFKC normalization while allowing `pool-chemistry`.
- `mergeShardStandings` combines per-shard top-K results deterministically; `league.mjs` also maintains a bounded per-storage/per-DB board cache (`BOARD_CACHE_TTL_MS = 5000`, `BOARD_CACHE_MAX_ENTRIES = 128`, invalidated by `invalidateLeagueCache`).

## 3. State of the Art & Prior Art

Comparable to Speedrun.com verified leaderboards, Steam Leaderboards, and retro-achievement softcore/hardcore splits. Strengths: explicit trust provenance prevents cheating from polluting verified tiers. Indexing & caching: `runsPublicSchemaSql` in `pkgs/id-explorer/src/runs.mjs` now creates composite board indexes `runs_public_board ON runs_public(app_id, settings_hash, trust, replayed, offline, score DESC)` and partial `runs_public_board_rank ON runs_public(app_id, settings_hash, score DESC, updated_at ASC) WHERE status='ended' AND score IS NOT NULL` (`#27962`), addressing the earlier unindexed warm D1 `N=2000` p95 (`50–158 ms`).

## 4. Related Entities for Recursive Discovery

- Top-K distributed merge algorithms
- Anti-cheat replay verification

## Supplemental: Relevance to `developing-today/code`

- Design record: `doc/2026-12-19T01-09-31Z_design_m2b_leaderboards/README.md`.
- Implementation: `pkgs/id-explorer/src/league.mjs`, `pkgs/id-explorer/src/pool-id.mjs`, `pkgs/id-explorer/src/runs.mjs`, and `pkgs/id-explorer/player/club/app-services.mjs`.
- Live endpoint verified HTTP 200 at `https://id-launchpad.developing-today.workers.dev/try/league/api?scope=midway`.

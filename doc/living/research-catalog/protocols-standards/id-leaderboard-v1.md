# `id.leaderboard/v1` Trust-Provenance Standings

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#27664`, `#27700`, `#27962`
- **Related Entries:** [`id-run-v1.md`](id-run-v1.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

`id.leaderboard/v1` defines a multi-scope leaderboard response and ingestion contract separating verified/audited runs from self-reported and offline runs, with explicit shard-merge support and moderation/opt-out watermarks.

## 2. Architecture / Mechanics / Specification

- Served at `/try/league/api?scope=<app>`.
- Fail-closed `runs_public` & `runId` handling (`503` on pre-commit D1 failure; honest `standingsUnavailable: true` post-commit).
- Disjoint `offlinePlain` and `offlineStep` buckets; normalized alias exclusion for `pool` (allowing `pool-chemistry`).
- `mergeShardStandings` combines per-shard top-K results deterministically.

## 3. State of the Art & Prior Art

Comparable to Speedrun.com verified leaderboards, Steam Leaderboards, and retro-achievement softcore/hardcore splits. Strengths: explicit trust provenance prevents cheating from polluting verified tiers. Limits: warm D1 `N=2000` p95 reached `50–158 ms` pending composite index `#27962`.

## 4. Related Entities for Recursive Discovery

- Top-K distributed merge algorithms
- Anti-cheat replay verification

## Supplemental: Relevance to `developing-today/code`

- Design record: `doc/2026-12-19T01-09-31Z_design_m2b_leaderboards/README.md`.
- Live endpoint verified HTTP 200 at `https://id-launchpad.developing-today.workers.dev/try/league/api?scope=midway`.

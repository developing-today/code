# `id.leaderboard/v1` Trust-Provenance Standings

- **Status:** `Active Baseline`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#20785`, `#28437`, `#27664`, `#27700`, `#27962`
- **Related Entries:** [`id-run-v1.md`](id-run-v1.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md), [`rollback-netcode-ggpo-ggrs-deterministic-multiplayer.md`](../topics-concepts/rollback-netcode-ggpo-ggrs-deterministic-multiplayer.md), [`STATUS-lane1-b009.md`](../STATUS-lane1-b009.md)
- **Last Updated:** `2026-12-21`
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

- Top-K distributed merge algorithms & deterministic tie-breaking by `(score, verified_at, run_id)`
- Anti-cheat replay verification & GGRS `SyncTestSession` determinism checks
- RetroAchievements Hardcore vs. Softcore trust tiers
- Comparable to Speedrun.com verified leaderboards, Steam Leaderboards, and RetroAchievements Hardcore vs. Softcore splits.
- **Strengths**: Explicit trust provenance prevents unverified offline or tampered client submissions from polluting verified standings while keeping offline play rewarding.
- **Limits & Performance Notes**: Warm D1 `N=2000` p95 reached `50–158 ms` pending composite index `#27962`. For high-frequency arcade catalogs (e.g., 60 Hz deterministic games with rollback or run-ahead replays), leaderboard ingestion must stay decoupled from synchronous WASM replay verification via queued workers.

## 3. State of the Art, Trade-Offs & Prior Art

- **Status:** `Active Baseline` (Refreshed in Lane 1 `b009`)

1. **Deterministic Input Capture**: Arcade titles targeting the `offlineStep` bucket should step simulation on a fixed tick (e.g., 60 Hz) and serialize quantized input events rather than wall-clock deltas or display refresh rates.
2. **Contract Regression Tests**: Assert (a) `503` fail-closed behavior on pre-commit D1 faults, (b) `standingsUnavailable: true` honesty on post-commit read faults, (c) disjointness of `offlinePlain` and `offlineStep`, and (d) deterministic tie-breaking in `mergeShardStandings`.
3. **Index Rollout (`#27962`)**: Re-benchmark warm `N=2000` and `N=20000` D1 p95 latency before and after composite index migration.

## 6. Sources & Repository References

- [M2b Leaderboards Design Record](../../../2026-12-19T01-09-31Z_design_m2b_leaderboards/README.md)
- Live Endpoint: `https://id-launchpad.developing-today.workers.dev/try/league/api?scope=midway`
- Tracked GitHub Issues: `#27664`, `#27700`, `#27962`, `#28437`, `#28438`

## 5. Verification & Arcade Integration Checklist

- **Warm D1 Latency (`N=2000` rows)**: Measured p95 latency sits at **`50–158 ms`** on current schema without the targeted composite index.
- **Tracked Optimization (`#27962`)**: Adding a composite index over `(scope, provenance_bucket, score_ordering, created_at/run_id)` eliminates full-partition scans during top-K reads and stabilizes p95 latency as arcade catalog participation grows across `#28437` and `#28438`.
- **Shard Merge Scaling**: `mergeShardStandings` bounds memory and sort cost to `O(S * K log(S * K))` for `S` shards and top-`K` entries per bucket, keeping Worker CPU time well inside Cloudflare Workers limits.

## 4. Performance Profile & Known Bottlenecks

| Failure Point                             | Protocol Behavior                                                                 | Client / UI Expectation                                                                                              |
| :---------------------------------------- | :-------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------- |
| **Pre-commit D1 / `runs_public` failure** | **Fail closed** with HTTP `503` (never silently accepts or fabricates a `runId`)  | Retry with exponential backoff; retain local run payload                                                             |
| **Post-commit standings read failure**    | Return accepted `runId` alongside explicit **`standingsUnavailable: true`** flag  | Confirm run persistence to player; render honest "standings temporarily unavailable" state instead of an empty board |
| **Multi-shard aggregation**               | **`mergeShardStandings`** deterministic top-K merge with total tie-break ordering | Identical standings order regardless of shard response arrival order                                                 |

## 3. Failure Semantics & Data Integrity

- **Live Reference Endpoint**: `https://id-launchpad.developing-today.workers.dev/try/league/api?scope=midway` (verified HTTP 200).
- **Scope Routing & Alias Hygiene**:
  - Each arcade title or league binds to a normalized `scope` identifier.
  - Normalized alias exclusion guards against accidental cross-game collisions (e.g., excluding bare `pool` alias while permitting distinct scoped apps such as `pool-chemistry`).
- **Provenance Buckets (Disjoint)**:
  - `offlinePlain`: Self-reported offline runs without deterministic step-replay verification.
  - `offlineStep`: Offline runs accompanied by deterministic step/input logs suitable for verifier replay.
  - Disjoint bucketing guarantees that unverified plain submissions can never pollute or displace step-verified standings.

## 2. Endpoint & Protocol Contract

`id.leaderboard/v1` is the canonical trust-provenance standings protocol for ROC Arcade (`#28437`) and `id-launchpad` (`#27664`, `#27700`). Rather than treating all submitted scores as equally trustworthy, the protocol explicitly partitions standings by **verification provenance** (live attested vs. offline plain vs. offline step-verified), enforces fail-closed persistence semantics on Cloudflare D1, and provides deterministic multi-shard top-K merging (`mergeShardStandings`). Live endpoint verification confirms HTTP 200 responses at `/try/league/api?scope=<app>` (e.g., `scope=midway`), with the primary open scaling item being composite D1 indexing (`#27962`) to pull warm `N=2000` p95 latency down from `50–158 ms`.

## 1. Executive Summary

- **Catalog Category**: Protocols & Standards (Lane 1 — Games & Engines)
- **Status**: Deep Research Complete
- **Last Verified**: 2026-12-20
- **Related Issues**: #20785, #27664, #27700, #27962, #28437, #28438
- **Design Record**: [M2b Leaderboards Design](../../../2026-12-19T01-09-31Z_design_m2b_leaderboards/README.md)
- **Cross-References**: [WebHID & WebUSB for Arcade Controllers](webhid-webusb-arcade-controllers.md), [ECS Storage Architectures for 60/120 Hz Loops](../topics-concepts/ecs-archetype-vs-sparse-set-game-loops.md)
- Design record: `doc/2026-12-19T01-09-31Z_design_m2b_leaderboards/README.md`.
- Implementation: `pkgs/id-explorer/src/league.mjs`, `pkgs/id-explorer/src/pool-id.mjs`, `pkgs/id-explorer/src/runs.mjs`, and `pkgs/id-explorer/player/club/app-services.mjs`.
- Live endpoint verified HTTP 200 at `https://id-launchpad.developing-today.workers.dev/try/league/api?scope=midway`.
- Directly backs ROC Arcade Catalog (`#28437`) standings across web and mobile hosts.

# `id.leaderboard/v1` — Trust-Provenance Standings Protocol

- `mergeShardStandings` combines per-shard top-K results deterministically so regional or per-tenant shards converge on an identical ranking order.
- **Provenance Separation**: Verified deterministic replays (`id.run/v1` validated against pinned WASM/Roc validators) remain strictly partitioned from self-reported and `*`-flagged offline submissions.

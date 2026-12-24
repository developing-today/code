---
created: 2026-12-20
last-modified: 2026-12-20
revision: 1
---

# Games, Platforms & Systems

To avoid duplicating documentation trees, **all canonical per-game, console, handheld, and platform-target docs live under `doc/roc-arcade-program/games/`** (landed in Wave 2 from `feat/roc-arcade-census-and-platform-upgrade` and expanded per `#28437`).

## Authoritative Catalog Hierarchy

- **Master Catalog Epic:** `#28437` — **1,413 unique entries** (1,627 raw deduplicated: **1,214** games/platforms/systems + **199** mechanics/genres/tags; 0 dropped)
  - Spec 1/3 (`#28438`): Quality bar, replay overlay, launcher benchmarks, shared libs, and all 199 tags
  - Spec 2/3 (`#28443`): Super World, warehouse, tube transport, persistent mini-games, physics, audio, social/UX
  - Spec 3/3 (`#28444`): ID Graph, Iroh/DHT, scale/latency targets, signed validators, namespaces, Fleet/Nix deploy
  - Sets 1–10 (`#28445`, `#28446`, `#28448`–`#28455`): Exhaustive title-by-title catalog
- **Implementation Program Epic:** `#28315` (children `#28316`–`#28324`)

## Cross-Links

- [`../../program-status-tracker/README.md`](../../program-status-tracker/README.md)
- [`../topics-concepts/deterministic-replay-overlays.md`](../topics-concepts/deterministic-replay-overlays.md)
- [`../protocols-standards/id-run-v1.md`](../protocols-standards/id-run-v1.md)
- [`../protocols-standards/id-leaderboard-v1.md`](../protocols-standards/id-leaderboard-v1.md)

## Change log

- r1 (2026-12-20): Created games category index pointing to canonical `doc/roc-arcade-program/games/` and `#28437` hierarchy.

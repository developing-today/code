---
slug: retroachievements-and-rcheevos-2025-2026-declarative-memory-triggers-array-vm-hardcore-mode-and-custom-hosts-2026
title: "RetroAchievements & rcheevos (2025–2026): Declarative Memory-Trigger DSL, Contiguous Array Evaluator, Hardcore Mode, Custom Hosts & Zero-Mod Arcade Leaderboards"
category: games-and-engines
lane: games-and-engines
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - rcheevos-style-declarative-achievements-and-leaderboards-for-roc-arcade.md
  - love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md
---

# `RetroAchievements` & `rcheevos` (2025–2026): Declarative Memory-Trigger DSL, Contiguous Array Evaluator, Hardcore Mode, Custom Hosts & Zero-Mod Arcade Leaderboards

## Summary

**`RetroAchievements`** (`RetroAchievements/rcheevos`) demonstrates how an arcade host can layer **achievements, live measured-progress challenges, Rich Presence, and ranked leaderboards** onto any game **without modifying game source code**. By exposing a game's deterministic memory map and content hash (`rhash`) to an embeddable C evaluator (`rc_client`), the host runs declarative memory-trigger rules every frame—and `rcheevos`'s recent architecture rewrite moved triggers and `memrefs` from linked lists to **contiguous sorted arrays** with custom-host (`_hosted`) API support.

## Architecture & Key Capabilities

- **Zero-Modification Runtime (`rc_client`, `rapi`, `rhash`)**:
  - **`rhash`**: Generates deterministic per-game hashes from either file paths or in-memory ROM buffers; now modularized so hosts can strip unused hashers (`RC_HASH_NO_DISC`, `RC_HASH_NO_ROM`, `RC_HASH_NO_ZIP`, `RC_HASH_NO_ENCRYPTED`).
  - **`rapi` & Custom Hosts**: Builds server request URLs without dictating an HTTP stack, adding **`_hosted`** API variants (`rc_api_init_*_hosted`) for self-hosted/custom achievement servers alongside `rc_api_fetch_game_sets` and `rc_api_fetch_hash_library`.
  - **Cache-Friendly Trigger Evaluator**: Preprocesses trigger conditions and `memrefs` into **sorted contiguous arrays** (grouping `PauseIf`/`ResetIf`/`HitTarget` handlers to cut branch mispredictions and share `AddAddress`/`AddSource` chains across triggers), and suppresses session pings when emulation is paused.
- **Hardcore vs. Softcore & Overlay UX (`RePlayOS` Reference)**:
  - **Hardcore Mode**: Disables save-state loading, rewind, and cheats to protect leaderboard integrity, while **Softcore** pairs save-states with matching achievement progress.
  - **Resilient Overlay**: Queues pending unlocks/scores when offline (`RA OFFLINE` -> `RA RECONNECTED`), tracks up to `4` active challenges, `4` leaderboard trackers, `4` measured-progress bars, and `5` queued notices, and pages top-`100` leaderboards cleanly.

## Design Trade-Offs & Failure Modes

- **Memory-Map Fragility Across Builds**: Memory-offset triggers break if a game's RAM layout shifts across revisions—which is why `rcheevos` binds sets strictly to content hashes (`rhash`), and why **`ROC Arcade`** (#28437) can do even better by having cartridges export **named telemetry/state fields** alongside deterministic hashes!
- **Online Latency on Leaderboard Browsing**: Fetching rank headers on demand introduces UI pauses unless cached asynchronously in the background.

## Concrete Relevance to `developing-today/code`

- **`ROC Arcade` Achievements & Leaderboards (#28437)**: Design **[a `rcheevos`-inspired declarative achievement/leaderboard evaluator with Hardcore/Softcore rules and self-hosted `Fleet` sync for `ROC Arcade`](rcheevos-style-declarative-achievements-and-leaderboards-for-roc-arcade.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `rcheevos` `rc_client`/`rapi`/`rhash` separation, modular `RC_HASH_NO_*` flags, `_hosted` custom-host APIs, contiguous sorted-array trigger and `memref` allocation replacing linked lists, shared `AddAddress`/`AddSource` chains, pause-aware ping suppression, and `RePlayOS` overlay/Hardcore/Softcore/top-100 leaderboard behaviors are verified directly from `github.com/RetroAchievements/rcheevos`, `rcheevos/releases` (Dec 21, 2025), and `replayos.com/rcheevos/`.

## Primary Citations

- [GitHub — `RetroAchievements/rcheevos` (Embeddable C Library: `rc_client`, `rapi`, `rhash`)](https://github.com/RetroAchievements/rcheevos)
- [GitHub — `RetroAchievements/rcheevos` Releases (Sorted-Array Triggers, `_hosted` APIs, Modular `rhash`, Dec 21, 2025)](https://github.com/RetroAchievements/rcheevos/releases)
- [RePlayOS Docs — `RetroAchievements` Integration (`Hardcore`, `Softcore`, Offline Queue, Overlay Specs)](https://www.replayos.com/rcheevos/)

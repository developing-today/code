---
slug: mame-lua-plugin-and-chd-catalog-patterns-for-roc-arcade
title: "Applying MAME's Lua Plugin Hooks & CHD Hash-Pinned Packaging to ROC Arcade (#28437)"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md
---

# Applying `MAME`'s Lua Plugin Hooks & `CHD` Hash-Pinned Packaging to `ROC Arcade` (#28437)

## Starter Summary

Applies [`MAME 0.285`–`0.289`'s Lua plugin architecture (`Hiscore`, `Input Macro`, `Game Play Timer`) and `FBNeo`/`Fightcade` save-state discipline](mame-0285-to-0289-and-fbneo-fightcade-2026-cpp20-lua-plugins-chd-preservation-and-ggpo-arcade-netplay-2026.md) to `ROC Arcade` (#28437).

## Key Questions for `r2` Promotion

1. **Host Plugin Hooks**: Define lightweight host-side hooks for high-score persistence, input-macro replay, and play-time tracking without bloating cartridge ABIs.
2. **Hash-Pinned Catalog Metadata**: Model `ROC Arcade` cartridge manifests with strict `BLAKE3` content hashes so rollback peers never launch mismatched builds.

## Primary Citations

- [MAME Docs (`0.289`) — Plugins Reference](https://docs.mamedev.org/plugins/index.html)

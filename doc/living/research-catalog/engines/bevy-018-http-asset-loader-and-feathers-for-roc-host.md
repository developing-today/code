---
slug: bevy-018-http-asset-loader-and-feathers-for-roc-host
title: "Evaluating Bevy 0.18 (HTTP/Wasm Asset Loader & Feathers UI) as a Reference Host Shell"
category: engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - bevy-016-to-018-gpu-driven-feathers-solari-http-assets-2026.md
---

# Evaluating `Bevy 0.18` (HTTP/Wasm Asset Loader & `Feathers` UI) as a Reference Host Shell

## Starter Summary

Evaluates [`Bevy 0.16`–`0.18`'s native/Wasm HTTP asset streaming and `Feathers` editor widgets](bevy-016-to-018-gpu-driven-feathers-solari-http-assets-2026.md) as an optional host/tooling shell for `#28437` ROC Arcade.

## Key Questions for `r2` Promotion

1. **Binary & Wasm Size**: Measure Wasm bundle footprint of minimal `Bevy 0.18` (`2D` + `http` + `Feathers`) vs. thin `wgpu`/`macroquad` shells.
2. **BSN Migration Risk**: Track `Feathers` API stability post-`0.18` before adopting it for long-lived editors.

## Primary Citations

- [Bevy Official — `Bevy 0.18` Release Announcement](https://bevy.org/news/bevy-0-18/)

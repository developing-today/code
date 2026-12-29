---
slug: picotron-userland-workstation-lessons-for-roc-arcade-and-id
title: "Picotron Userland-Workstation & Cartridge-Packaging Lessons for ROC Arcade (#28437) and id"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - picotron-beta-v030-mar-2026-lexaloffle-fantasy-workstation-480x270-userland-os-and-p64-png-carts-2026.md
---

# `Picotron` Userland-Workstation & Cartridge-Packaging Lessons for `ROC Arcade` (`#28437`) and `id`

## Starter Summary

Extracts [`Picotron v0.3.0`'s userland-editable tools, `256 KB` `.p64.png` BBS cartridges, and headless `-x` mode](picotron-beta-v030-mar-2026-lexaloffle-fantasy-workstation-480x270-userland-os-and-p64-png-carts-2026.md) into a two-tier design (cozy arcade console + programmable workstation) for `ROC Arcade` and `id`.

## Key Questions for `r2` Promotion

1. **Cartridge Packaging**: Should `ROC Arcade` support shareable PNG-embedded cartridges (`<= 256 KB`) alongside content-addressed `BLAKE3` bundles?
2. **Headless CLI Runner**: Define a `roc-arcade -x cart.wasm` headless mode for automated replay verification and CI determinism tests.

## Primary Citations

- [Lexaloffle — `Picotron` Official FAQ](https://www.lexaloffle.com/picotron.php?page=faq)

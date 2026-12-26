---
title: "Soluna Sokol-Host & MEG-4 Asset-Importer Lessons for ROC Arcade (Starter)"
lane: "games-and-engines"
batch: "lane1-b064"
status: "r1"
date: "2026-12-24"
refs:
  - "#20785"
  - "#28437"
tags:
  - "starter"
  - "soluna"
  - "meg-4"
  - "sokol"
  - "roc-arcade"
---

# Soluna Sokol-Host & MEG-4 Asset-Importer Lessons for ROC Arcade (Starter)

> **Status**: `r1` starter draft seeded from [MEG-4 Fantasy Console & Soluna (Sokol + Lua): Minimal 2D/Retro Game Runtimes (2026)](./meg-4-fantasy-console-and-soluna-sokol-lua-2d-runtimes-2026.md).

## Starter Checklist

- Study [cloudwu/soluna](https://github.com/cloudwu/soluna)'s minimal `Sokol + Lua` draw-batch boundary as a reference for a thin `Sokol + Roc` ROC Arcade host.
- Adopt MEG-4's open asset-import ergonomics (Tiled TMX, BDF bitmap fonts, tracker audio) and dependency-free `/dev/gpiochipX` cabinet button I/O concepts without incorporating GPLv3+ MEG-4 code ([MEG-4 User Manual](https://bztsrc.gitlab.io/meg4/manual_en.html)).

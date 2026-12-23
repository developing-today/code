---
slug: arcade-input-to-photon-latency-budget-for-roc-arcade
title: "Targeting <= 1–2 Frame Input-to-Photon Latency in #28437 ROC Arcade Software Hosts"
category: games-and-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md
---

# Targeting `<= 1–2` Frame Input-to-Photon Latency in `#28437` ROC Arcade Software Hosts

## Starter Summary

Translates [`MiSTer FPGA` vs. software emulation latency findings](mister-fpga-vs-software-emulation-arcade-latency-and-cycle-accuracy-2026.md) into a concrete input-polling, swapchain, and audio latency budget for `#28437` ROC Arcade hosts.

## Key Questions for `r2` Promotion

1. **Swapchain Depth**: Enforce `MaxFramesInFlight <= 2` (or `1` where supported) and measure total input-to-photon latency on Linux Wayland `fifo_v1`, Windows, and Android.
2. **Audio Buffer Floor**: Benchmark lowest glitch-free audio buffer (`<= 5–10 ms`) across desktop and mobile.

## Primary Citations

- [A Certain Kind of Gamer — `MiSTer FPGA` vs. Software Emulation in 2026 (Oct 6, 2026)](https://acertainkindofgamer.com/2026/10/06/mister-fpga-vs-software-emulation-2026-which-is-closer-to-original/)

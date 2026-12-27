---
slug: gp2040-ce-rp2040-low-latency-arcade-controller-stack
title: "GP2040-CE (RP2040) Open-Source Arcade Stick Firmware & Sub-Millisecond USB Polling"
category: games-engines
lane: games-and-engines
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - mister-fpga-superstation-one-snac-vs-software-runahead-2026.md
---

# `GP2040-CE` (`RP2040`) Open-Source Arcade Stick Firmware & Sub-Millisecond USB Polling

## Starter Summary

Follows up on [MiSTer FPGA vs. software latency findings](mister-fpga-superstation-one-snac-vs-software-runahead-2026.md) to evaluate **`GP2040-CE`** on Raspberry Pi `RP2040` microcontrollers as our open-source hardware reference controller for testing `#28437` ROC Arcade input latency.

## Key Questions for `r2` Promotion

1. **Browser Gamepad API Polling**: Measure end-to-end latency from a `1000 Hz` `GP2040-CE` USB stick through Linux `evdev` vs. browser `navigator.getGamepads()` (`requestAnimationFrame` lock).
2. **SOCD Cleaning Standards**: Document tournament-standard SOCD (Simultaneous Opposite Cardinal Directions) handling in hardware vs. game code.

## Primary Citations

- [r/MiSTerFPGA — `SNAC` & `GP2040-CE` Latency Discussion](https://www.reddit.com/r/MiSTerFPGA/comments/1ioctsh/thinking_of_getting_a_mister_have_some_questions/)

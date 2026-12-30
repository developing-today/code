# Permacomputing & Minimal Virtual Machines (Uxn, CHIP-8/XO-CHIP, BytePusher) for Game Preservation

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `topic-concept`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`uxn-varvara-16bit-fantasy-computer.md`](../software-tools/uxn-varvara-16bit-fantasy-computer.md), [`deterministic-replay-overlays.md`](deterministic-replay-overlays.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**Permacomputing** applies long-horizon sustainability and radical simplicity to software: targeting tiny, stable virtual machines (such as **Uxn/Varvara**, **CHIP-8 / XO-CHIP**, and **BytePusher**) whose entire specification fits in a few pages so games and tools remain playable and re-implementable decades from now without dependency rot ([Varvara Specification](https://wiki.xxiivv.com/site/varvara.html), [Uxn Implementation Guide](https://github.com/DeltaF1/uxn-impl-guide)).

## 2. Architecture / Mechanics (Starter Summary)

- **Tiny trusted computing base**: Re-implementing a 32-instruction VM (`64 KiB` RAM + fixed device ports) in a future language takes days, not years, compared to maintaining megabyte-scale engine runtimes.
- **Pending deep research**: Quantitative comparison of VM complexity (CHIP-8 vs. XO-CHIP vs. Uxn vs. Wasm MVP), cartridge self-containment, and how ROC Arcade's pure-functional game core can stay host-agnostic across decades.

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs with [`uxn-varvara-16bit-fantasy-computer.md`](../software-tools/uxn-varvara-16bit-fantasy-computer.md) to inform ROC Arcade (`#28437`) archival stability and minimal host ABI design.

## 4. Primary Citations & Links

- [XXIIVV — Varvara Specification](https://wiki.xxiivv.com/site/varvara.html)
- [Uxn Implementation Guide — DeltaF1 (GitHub)](https://github.com/DeltaF1/uxn-impl-guide)

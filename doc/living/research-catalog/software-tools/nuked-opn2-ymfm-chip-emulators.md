# `ymfm` & `Nuked-OPN2`: Yamaha FM Sound Chip Emulation Cores

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md`](../topics-concepts/retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md), [`mml-webaudio-chiptune.md`](mml-webaudio-chiptune.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**`ymfm`** (Aaron Giles, BSD-3-Clause, C++14) and **`Nuked-OPN2`** (Nuke.YKT, LGPL-2.1+) represent the two leading open-source emulation philosophies for Yamaha FM arcade/console sound chips (OPM YM2151, OPN/OPN2 YM2203/YM2610/YM2612, OPL2/OPL3) ([ymfm GitHub](https://github.com/aaronsgiles/ymfm), [tetorica-soundchip-native](https://github.com/kyorohiro/tetorica-soundchip-native)).

## 2. Architecture / Mechanics (Starter Summary)

- **`ymfm`**: Clock-independent unified C++14 engine prioritizing clean readability, permissive BSD-3-Clause licensing, and audibly indistinguishable accuracy across 20+ Yamaha chip variants ([ymfm GitHub](https://github.com/aaronsgiles/ymfm)).
- **`Nuked-OPN2`**: Die-shot-derived cycle-accurate YM2612/YM3438 core reproducing exact internal pipeline delays and DAC ladder artifacts at higher CPU cost.
- **Pending deep research**: Wasm bundle size & CPU benchmarks inside WebAudio `AudioWorklet`, Rust FFI/port options, and CSM speech-synthesis mode support.

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs with [`retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md`](../topics-concepts/retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md) as a permissive BSD-3-Clause candidate for optional FM synth channels in ROC Arcade (`#28437`).

## 4. Primary Citations & Links

- [ymfm — BSD-Licensed Yamaha FM Sound Cores (GitHub)](https://github.com/aaronsgiles/ymfm)
- [Yamaha FM Emulators History — Kasser Synths](https://kassersynths.com/yamaha-fm-emulators-history/)

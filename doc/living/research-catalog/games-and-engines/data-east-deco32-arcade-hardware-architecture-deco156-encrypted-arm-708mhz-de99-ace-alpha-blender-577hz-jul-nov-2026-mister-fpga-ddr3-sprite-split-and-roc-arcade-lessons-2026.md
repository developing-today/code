# Data East `DECO 32` Arcade Hardware Architecture (`DECO 156` Encrypted ARM `7.08 MHz`, `DE99` "Ace" Alpha Blender, `57.7 Hz`, Jul–Nov 2026 MiSTer FPGA DDR3 Sprite Split) and ROC Arcade Lessons

- **Category**: Games & Engines (`games-and-engines`, Research Library Lane 1)
- **Status**: `completed` (r2 deep-dive; strictly additive)
- **Last Researched**: `2026-12-31`
- **Next Refresh**: `2027-03-31`
- **Batch**: `research-library-lane1-b211-v1`
- **Refs**: `#28437`, `#20785`

---

## Executive Summary

**Data East's `DECO 32`** (1991–1994; `Captain America and the Avengers`, `Fighter's History`, `Night Slashers`, `Dragon Gun`, `Tattoo Assassins`) was one of the earliest 32-bit RISC arcade platforms—replacing Motorola 68000s with the **`DECO 156`**, a custom-packaged **encrypted ARM (`ARMv2a`/ARM6-family) CPU clocked at `7.0805 MHz`** paired with **four tilemap playfields** (two `DECO16IC` chips), **dual sprite generators** (`DECO 52`/`153`, 5bpp + 4bpp with per-pixel priority), and the **`DE99` "Ace" color-blending ASIC** for hardware variable-alpha fog, shadows, and scene fades ([Arcade-NightSlashers_MiSTer](https://github.com/derpyder/Arcade-NightSlashers_MiSTer), [rm-TattooAssassins_MiSTer](https://github.com/rmonic79/rm-TattooAssassins_MiSTer)).

After decades of being MAME-only (`deco32.cpp`, later split across `captaven.cpp`, `dragngun.cpp`, and `fghthist.cpp`), **2026 delivered the first hardware-verified MiSTer FPGA implementations of `DECO 32`**: **`Arcade-NightSlashers_MiSTer`** (`v1.0`–`v1.3`, July 2026, GPLv3) and **`rmonic79/rm-TattooAssassins_MiSTer`** (`v1.0`, November 2026, adding Data East's `68B09E` + `BSMT2000` pinball sound board, `DECO104` protection, and 16-slot savestates) ([GenerationAmiga](https://www.generationamiga.com/2026/07/21/data-easts-night-slashers-gets-a-dedicated-mister-fpga-implementation/), [rm-TattooAssassins_MiSTer](https://github.com/rmonic79/rm-TattooAssassins_MiSTer)). Crucially, `Night Slashers v1.3` solved Cyclone V SDRAM starvation during 256-sprite bursts by copying sprite ROMs into **DDR3** at boot while dedicating 4-bank SDRAM exclusively to the four playfields—a textbook memory-bus partitioning lesson for FPGA and ROC Arcade hardware designs.

---

## 1. Hardware Architecture & Board Variants

| Subsystem         | `Night Slashers` (1994)                                                                       | `Tattoo Assassins` (1994)                                                           | Architectural Notes                                                                                |
| :---------------- | :-------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- |
| **Main CPU**      | `DECO 156` encrypted ARM (`7.0805 MHz`)                                                       | `DECO 156` encrypted ARM (`7.0805 MHz`)                                             | On-the-fly opcode decryption (modeled on OpenCores `Amber ARMv2a` core in 2026 MiSTer FPGA builds) |
| **Playfields**    | 4 playfields (2x `DECO16IC`: 16x16 & 8x8 tiles, per-row/col scroll, joint-8bpp portrait mode) | 4 playfields (2x `DECO16IC`, `DECO56` encrypted tiles decrypted on download)        | Joint-8bpp mode drives full-color character bio & story-art screens                                |
| **Sprites**       | Dual `DECO 52`/`153` sprite chips (`5bpp` + `4bpp`, per-pixel priority mixing)                | Dual sprite generators backed by DDR3 on MiSTer                                     | Peak bursts hit ~256 simultaneous sprites (e.g., Hong Hua's jump/special in `Night Slashers`)      |
| **Color / Alpha** | `DE99` "Ace" palette & alpha-blending ASIC                                                    | `DE99` / Ace color mixing + `93C46` EEPROM                                          | Hardware variable-alpha fog/mist, translucent carriages, character shadows, and scene fades        |
| **Audio**         | `Z80` + Yamaha `YM2151` (OPM) + 2x OKI `MSM6295` ADPCM                                        | Data East pinball sound board: `68B09E` (`mc6809i`) + `BSMT2000`                    | Modular sound-board swap across the same `DECO 156` + `DECO16IC` core                              |
| **Timing / I/O**  | `57.7 Hz` original refresh (3-player controls, `93C46` EEPROM)                                | `57.7 Hz` original (or `60 Hz` OSD toggle), 6-button fighter + `DECO104` protection | Non-60 Hz `57.7 Hz` timing requires careful VBlank-aligned pacing on 60 Hz displays                |

_Verification note_: All chip designations (`DECO 156`, `DECO 52`/`153`, `DECO16IC`, `DECO56`, `DE99` Ace, `DECO104`, `68B09E`, `BSMT2000`, `YM2151`, `MSM6295`), `7.0805 MHz` clock, `57.7 Hz` refresh rate, and 2026 MiSTer FPGA details are verified directly from `Arcade-NightSlashers_MiSTer` and `rm-TattooAssassins_MiSTer` ([Arcade-NightSlashers_MiSTer](https://github.com/derpyder/Arcade-NightSlashers_MiSTer), [rm-TattooAssassins_MiSTer](https://github.com/rmonic79/rm-TattooAssassins_MiSTer)).

---

## 2. 2026 MiSTer FPGA Engineering Breakthroughs & Failure Modes

### 2.1 Solving SDRAM Bandwidth Starvation via DDR3 Sprite Offload (`v1.3`, July 7, 2026)

- **Failure mode**: On Terasic DE10-Nano (Cyclone V), sharing a single SDRAM bus across four scrolling playfields _and_ dual 5bpp/4bpp sprite generators caused per-scanline "combing" / tearing artifacts on CRT and V-Integer HDMI output. Adding per-scanline render-lead (`v1.2`) fixed attract mode and normal gameplay, but **Hong Hua's ~256-sprite special** still saturated SDRAM and starved the ground playfield ([Arcade-NightSlashers_MiSTer](https://github.com/derpyder/Arcade-NightSlashers_MiSTer)).
- **Fix (`v1.3`)**: At core boot (~1-second black gap), the core copies both sprite ROM sets into the otherwise-idle **HPS DDR3** memory, reserving the entire 4-bank SDRAM bandwidth for the four `DECO16IC` playfields. `rm-TattooAssassins_MiSTer` (Nov 2026) adopted the same split—4-bank `JTFRAME SDRAM64` for tile ROMs and **DDR3** for sprite + sound ROMs—while adding 16-slot savestates and VBlank-synchronized clean pause ([rm-TattooAssassins_MiSTer](https://github.com/rmonic79/rm-TattooAssassins_MiSTer)).

### 2.2 On-the-Fly Decryption & Blank-EEPROM Self-Init

- **No pre-decrypted ROMs**: Both 2026 cores decrypt the `DECO 156` ARM opcodes on-the-fly (`rm-TattooAssassins_MiSTer` also decrypts `DECO56` tiles during ROM download), preserving strict compatibility with canonical MAME romsets (`0.284+`).
- **Region-EEPROM pitfall**: Shipping a preloaded EEPROM image forced Overseas defaults onto Japanese/Korean `Night Slashers` sets (`nslasherj`/`nslashers`); shipping a blank `93C46` EEPROM lets each region ROM self-initialize cleanly on first boot.
- **Residual hardware quirks**: `Night Slashers` still tracks two minor open quirks—a hardware-only palette-write timing issue on the title-screen starfield twinkle and an occasional right-edge sprite column wrap.

---

## 3. Cross-Platform, Wasm, Android & ROC Arcade Lessons (`#28437`)

1. **Deterministic Bandwidth Partitioning**: `DECO 32`'s SDRAM-vs-DDR3 split is a reminder for **ROC Arcade (`doc/roc-arcade-program/`)** software and FPGA targets alike: separate high-burst dynamic sprite fetches from steady-state tilemap streaming (e.g., separate texture atlases / uniform buffers on WebGPU/Vulkan/Android) so worst-case 256-sprite particle bursts never stall background scanline/pass rendering.
2. **First-Class Variable-Alpha & Joint-8bpp Cutscene Modes**: The `DE99` "Ace" chip shows how a minimal fixed-function blending pass (variable-alpha mist/shadows + full-screen fade) plus an optional 8bpp full-color portrait/story mode elevates 16/32-bit arcade presentation without requiring general-purpose fragment shaders.
3. **Non-60 Hz Refresh Pacing (`57.7 Hz`) & VBlank-Aligned Pause**: Supporting exact `57.7 Hz` simulation ticks decoupled from 60/120 Hz host displays (or exposing an explicit `57.7 Hz` / `60 Hz` toggle with VBlank-aligned pause, as in `rm-TattooAssassins_MiSTer`) prevents judder and audio pitch drift on Wasm, Android, and desktop hosts.
4. **Blank-NVRAM First-Boot Discipline**: Never bake region-specific NVRAM/EEPROM blobs into ROC Arcade cartridge bundles; ship deterministic blank state and let cartridge init routines populate region/operator defaults cleanly.

---

## 4. Related Catalog Articles (Verified Siblings)

- [Irem M72 & M92 Arcade Hardware (`NEC V30`/`V33`/`V35`, `GA20`/`GA23`, `55.017 Hz` vs. `60.012 Hz`, MiSTer FPGA)](./irem-m72-and-m92-arcade-hardware-architecture-nec-v30-v33-v35-ga20-ga23-55017hz-vs-60012hz-timing-mister-fpga-and-roc-arcade-lessons-2026.md)
- [Konami System GX Arcade Hardware (`68EC020`, `K056832`, `K055555`, `K054338`, `TMS57002`)](./konami-system-gx-arcade-hardware-architecture-68ec020-k056832-k055555-k054338-tms57002-59185hz-oct-2026-mister-fpga-and-roc-arcade-lessons-2026.md)
- [Namco System 2 Arcade Hardware (Dual `68000`, `C102`/`C169` ROZ, `C140` PCM, `60.606 Hz`, Nov 2026 MiSTer FPGA)](./namco-system-2-arcade-hardware-architecture-dual-68000-c102-c169-roz-c140-pcm-60606hz-nov-2026-mister-fpga-savestates-mame-decaps-and-roc-arcade-lessons-2026.md)
- [Taito F3 Package System Arcade Hardware (`68EC020`, `TC0630FDP`, Ensoniq `ES5505`/`ES5510`)](./taito-f3-package-system-arcade-hardware-68ec020-tc0630fdp-line-zoom-alpha-ensoniq-es5505-es5510-2026-mister-fpga-and-lessons-for-roc-arcade-2026.md)
- [Sega System 32 & Multi 32 Arcade Hardware (`NEC V60`, `YM3438`, `RF5C68`, Sprite Scaling)](./sega-system-32-and-multi-32-arcade-hardware-architecture-nec-v60-32bit-cpu-ym3438-rf5c68-audio-sprite-scaling-and-roc-arcade-lessons-2026.md)
- [MiSTer PICO-8 Hybrid FPGA Core (2026): `zepto8` ARM HPS, 256x224 CRT, and CI Manifest Guardrails](./mister-pico-8-hybrid-fpga-core-2026-zepto8-arm-hps-native-256x224-crt-ddr3-dcfifo-audio-inp-replay-and-ci-manifest-guardrails-for-roc-arcade-2026.md)

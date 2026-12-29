# GB Studio & GBDK-2020: Game Boy / GBC Homebrew & ROM Constraint Engineering

- **Status:** `Researched / Deep Dive (r2)`
- **Category:** `software-tool`
- **Lane:** `lane-1 (games-and-engines)`
- **Tracking Issue(s):** `#20785`, `#28437`
- **Related Entries:** [`retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md`](../topics-concepts/retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md), [`uxn-varvara-16bit-fantasy-computer.md`](uxn-varvara-16bit-fantasy-computer.md), [`gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md`](../games-and-engines/gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md), [`gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md`](../games-and-engines/gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md), [`gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md`](../games-and-engines/gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md)
- **Last Updated:** `2026-12-26`
- **Next Refresh:** `2027-06-26`

## 1. Executive Summary

**GB Studio** is a visual and scriptable 2D game creator built atop **GBDK-2020** (Game Boy Development Kit 2020) and the **SDCC** C compiler that compiles a single `.gbsproj` project directly into authentic `.gb` / `.gbc` ROM binaries runnable on original Game Boy / Game Boy Color / ModRetro Chromatic hardware, desktop emulators, and embedded browser players ([GB Studio Docs](https://gbstudio.dev/docs/), [OpenAI ModRetro Chromatic Guide](https://developers.openai.com/blog/build-a-game-with-modretro-chromatic)). Unlike modern engines that emulate retro aesthetics on unconstrained GPUs, GB Studio and GBDK-2020 enforce the real Sharp SM83 hardware contract at compile time: `160 × 144` resolution, strict 8×8 / 8×16 VRAM tile budgets, 10 sprites per scanline, 16 KB ROM bank switching via Memory Bank Controllers (MBCs), and 4-channel Game Boy APU audio ([GB Studio Scene Limits](https://gbstudio.dev/docs/project-editor/scenes/limits), [GBDK-2020 ROM/SRAM Banking](http://gbdk.org/docs/api/docs_rombanking_mbcs.html)).

This article complements the Lane 1 toolchain and release notes ([GBDK-2020 4.4 Toolchain Comparison](../games-and-engines/gbdk-2020-44-sdcc-rgbds-and-gb-studio-homebrew-toolchains-2026.md); [GB Studio 4.2–4.3.2](../games-and-engines/gb-studio-42-to-432-2025-2026-gbvm-bytecode-web-midi-music-editor-plugin-manager-and-cartridge-authoring-2026.md)) by dissecting the **constraint-engineering mechanics**—GBVM bytecode execution, GBDK-2020 MBC bank switching, VRAM tile partitioning, and single-source web + handheld export—that directly inform **ROC Arcade (`#28437`)** cartridge contracts.

## 2. History & Evolution

1. **Original GBDK → GBDK-2020 (`4.4` → `4.6.0`)**: The original 1990s/early-2000s GBDK stalled on an aging SDCC fork. **GBDK-2020** modernized the toolchain around current SDCC, added auto-banking (`bankpack`), expanded target support to Game Boy, Game Boy Color, Analogue Pocket, Sega Master System / Game Gear, and NES (`makebin` `-Z`/`-S`/`-N`), and shipped Linux ARM support in `4.4.0` ([GBDK-2020 Toolchain Settings](https://gbdk.org/docs/api/docs_toolchain_settings.html), [GBDK-2020 API Docs 4.6.0](http://gbdk.org/docs/api/gb_8h.html)).
2. **GB Studio 1.x/2.x → 3.x/4.x (GBVM Transition)**: Early GB Studio compiled visual events into rigid C templates. Introducing **GBVM** (a stack-based bytecode virtual machine inside the GBDK-2020 C engine) unlocked scriptable scenes, custom `VM_*` inline scripts, engine ejection (`Export Project Data`), and plugin extensibility without forcing authors into raw SM83 assembly ([GB Studio GBVM Docs](https://gbstudio.dev/docs/scripting/gbvm/), [GB Studio Central — Learning GBVM](https://gbstudiocentral.com/tips/learning-gbvm/)).

## 3. Architecture & Hardware Constraint Mechanics

### 3.1 GBVM Stack-Based Virtual Machine & Lowering Pipeline

GB Studio's runtime executes game logic on **GBVM**, a stack-based virtual machine written in C/assembly and compiled by GBDK-2020/SDCC ([GB Studio GBVM Docs](https://gbstudio.dev/docs/scripting/gbvm/)). Visual event graphs lower to `VM_*` instructions (e.g., `VM_PUSH_CONST`, `VM_SET_CONST`, `VM_LOAD_TILESET`, `VM_OVERLAY_SET_MAP`, `VM_POP`) that manipulate a lightweight VM stack and bank-referenced asset symbols (`___bank_bg_*`, `_bg_*`). Authors can inspect the exact generated C headers and GBVM assembly via **Game → Advanced → Export Project Data** or inject raw `VM_*` sequences through a `GBVM Script` event ([GB Studio Central — Learning GBVM](https://gbstudiocentral.com/tips/learning-gbvm/)).

### 3.2 VRAM Tile Partitioning & Scene Budget Limits

GB Studio surfaces hard PPU/VRAM constraints directly in the editor status bar (`A: 0/20 S: 0/96 T: 0/30` for Actors, Sprite tiles, Triggers) and VRAM debugger ([GB Studio Scene Limits](https://gbstudio.dev/docs/project-editor/scenes/limits)):

| Resource / Constraint         | Monochrome & Color + Monochrome        | Color Only (GBC Double VRAM)           | Hardware / Engine Notes                                                                |
| :---------------------------- | :------------------------------------- | :------------------------------------- | :------------------------------------------------------------------------------------- |
| **Reserved Sprite Tiles**     | 64 tiles                               | 128 tiles                              | Sprites use `8×16` tiles; shared pool halves when counted as `8×16` pairs              |
| **Reserved Background Tiles** | 128 tiles                              | 256 tiles                              | Minimum background `160×144` px; scrolling maps reuse unique `8×8` tiles               |
| **Reserved UI Tiles**         | 64 tiles                               | 128 tiles                              | Dedicated to dialog frames, fonts, and HUD overlays                                    |
| **Shared Sprite / BG Pool**   | 64 tiles (`32` sprite tiles)           | 128 tiles (`64` sprite tiles)          | Complex backgrounds (`192` / `384` tiles) reduce sprite budget to `64` / `128`         |
| **Max Sprite Tiles (Min BG)** | 96 tiles (`64 + 32`)                   | 192 tiles (`128 + 64`)                 | Achieved when background stays at `<= 128` (DMG) or `<= 256` (GBC) unique tiles        |
| **Actors & Viewport Cap**     | 20 per scene / 10 in `20×18` tile view | 20 per scene / 10 in `20×18` tile view | Actors beyond 10 in viewport become invisible; hardware drops sprites past 10/scanline |
| **Triggers per Scene**        | 30 max                                 | 30 max                                 | Hard scene-table limit enforced by the editor                                          |

### 3.3 GBDK-2020 ROM/SRAM Banking & MBC Matrix

An unbanked Game Boy cartridge provides only **32 KB** of ROM (`0x0000`–`0x7FFF`). Larger projects rely on **Memory Bank Controllers (MBCs)** that map fixed **Bank 0** (`0x0000`–`0x3FFF`, 16 KB) alongside switchable 16 KB banks at `0x4000`–`0x7FFF` ([GBDK-2020 ROM/SRAM Banking](http://gbdk.org/docs/api/docs_rombanking_mbcs.html)):

| MBC Type                 | Hex Code(s)   | Max ROM | Max SRAM                    | `SWITCH_ROM()` Default Cap | Extra Hardware / Notes                                                 |
| :----------------------- | :------------ | :------ | :-------------------------- | :------------------------- | :--------------------------------------------------------------------- |
| **ROM ONLY**             | `0x00`        | 32 KB   | 0                           | N/A                        | Two contiguous 16 KB banks; no bank switching                          |
| **MBC1**                 | `0x01`–`0x03` | 2 MB    | 32 KB (for ROM `<= 512 KB`) | Bank 31 (512 KB)           | Excludes banks `{0x20, 0x40, 0x60}`; upper bits need second write      |
| **MBC3**                 | `0x0F`–`0x13` | 2 MB    | 32 KB (64 KB on MBC30)      | Bank 127                   | Optional battery-backed Real-Time Clock (RTC)                          |
| **MBC5** _(Recommended)_ | `0x19`–`0x1E` | 8 MB    | 128 KB                      | Bank 255 (4 MB)            | Use `SWITCH_ROM_MBC5_8M()` for 4–8 MB; optional Rumble (`0x1C`–`0x1E`) |

Functions marked `BANKED` use SDCC banked (far) calls that automatically save, switch, and restore the active ROM bank, whereas `NONBANKED` functions reside in fixed Bank 0. Because fixed Bank 0 is strictly capped at **16 KB**, any Bank 0 overflow spills into Bank 1 and corrupts execution as soon as a bank switch occurs ([GBDK-2020 ROM/SRAM Banking](http://gbdk.org/docs/api/docs_rombanking_mbcs.html)).

### 3.4 Audio Pipeline (`hUGEDriver` / `hUGETracker`)

GB Studio and GBDK-2020 commonly pair with **hUGEDriver** (paired with `hUGETracker`), driving the Game Boy's 4-channel APU (two pulse/duty channels, one 4-bit programmable wave channel, and one LFSR noise channel) inside tight VBlank CPU budgets—avoiding PCM bloat while keeping song payloads in single-digit kilobytes (see [`retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md`](../topics-concepts/retro-arcade-sound-chips-ym2612-ym2151-nes-apu-synthesis.md)).

## 4. Trade-Offs, Failure Modes & Performance Characteristics

| Dimension                           | GB Studio (GBVM)                                                                        | Raw GBDK-2020 (C / SDCC)                                                                                       | RGBDS (SM83 Assembly)                                                   |
| :---------------------------------- | :-------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------- |
| **Authoring Velocity**              | Highest; visual scenes + instant web/ROM export                                         | High; standard C with hardware headers                                                                         | Lowest; manual register & cycle management                              |
| **Runtime Overhead**                | GBVM interpreter dispatch + `BANKED` trampolines                                        | SDCC C ABI + stack-frame overhead on SM83                                                                      | Zero runtime overhead; cycle-exact raster tricks                        |
| **Failure Modes**                   | Actor invisibility (>10 in `20×18` view), shared VRAM exhaustion, script-VM frame drops | Bank 0 `> 16 KB` overflow into Bank 1, `SWITCH_ROM()` >255 wrap without `_8M` macro, glibc build-host coupling | Manual bank-switch bugs, pointer/stack corruption, slow refactor cycles |
| **Cross-Platform / Wasm / Android** | Exports `.gb`/`.gbc` ROM + HTML5/Wasm web player from one `.gbsproj`                    | Compiles `.gb`/`.gbc` ROM runnable in any Wasm/Android GB emulator (`SameBoy`, `mGBA`, `Binjgb`)               | Same ROM portability; zero engine dependency                            |

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - GB Studio runs on the stack-based **GBVM** virtual machine with `VM_*` opcodes and supports `Export Project Data` to inspect generated C/GBVM code ([GB Studio GBVM Docs](https://gbstudio.dev/docs/scripting/gbvm/), [GB Studio Central](https://gbstudiocentral.com/tips/learning-gbvm/)).
  - Exact GB Studio scene tile/actor/trigger budgets (`64/128/64/64` DMG vs `128/256/128/128` Color Only; 20 actors/scene, 10 in `20×18` tile boundary, 30 triggers) are documented in [GB Studio Scene Limits](https://gbstudio.dev/docs/project-editor/scenes/limits).
  - GBDK-2020 `4.6.0` MBC table, 16 KB Bank 0 cap, `MBC5` recommendation, `SWITCH_ROM()` 255-bank (4 MB) default vs `SWITCH_ROM_MBC5_8M()` 8 MB support, and `makebin` flags (`-Z`, `-S`, `-N`) are documented in [GBDK-2020 ROM/SRAM Banking](http://gbdk.org/docs/api/docs_rombanking_mbcs.html) and [Toolchain Settings](https://gbdk.org/docs/api/docs_toolchain_settings.html).
- **Vendor / Ecosystem Claims**:
  - GB Studio's positioning that single-source `.gbsproj` projects target real cartridges (including ModRetro Chromatic) and browser builds seamlessly is reported in [GB Studio Docs](https://gbstudio.dev/docs/) and [OpenAI's ModRetro Chromatic Guide](https://developers.openai.com/blog/build-a-game-with-modretro-chromatic).
- **Speculation / Open Engineering Questions**:
  - Exact frame-time overhead percentage of GBVM bytecode dispatch vs. equivalent hand-written GBDK-2020 C varies heavily by scene actor count and per-frame script density and has not been benchmarked on a controlled ROC Arcade reference workload yet.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **ROC Arcade (`#28437`) & Roc**: GB Studio's explicit editor-enforced resource bar (`Actors / Sprite Tiles / Triggers` + shared BG/Sprite VRAM pool) is a strong blueprint for **ROC Arcade cartridge manifests**—giving pure-Roc games compile-time budget checks (tile count, sprite-per-frame cap, audio voice cap, and Wasm bundle size) so every catalog game stays instant-boot and visually readable across desktop, Android, and browser hosts.
- **Single-Source Cartridge + Web Export (`Launchpad` / `Super`)**: Exporting one canonical cartridge artifact that runs identically in a browser player (`Super` / `Launchpad` web showcase) and native/handheld hosts mirrors GB Studio's `.gbsproj` → `.gbc` + web-build duality.
- **Content-Addressed Cartridge Immutability (`id` / `Fleet`)**: Treating compiled ROM/cartridge bundles as tiny, deterministic, content-addressed blobs (tens to hundreds of KB, like `.gb`/`.gbc` ROMs) fits `id`'s BLAKE3 blob store and enables zero-latency `Fleet` edge distribution and offline caching.

## 7. Primary Citations & Links

- [GB Studio Documentation](https://gbstudio.dev/docs/)
- [GB Studio Documentation — Scene Limits](https://gbstudio.dev/docs/project-editor/scenes/limits)
- [GB Studio Documentation — GBVM Scripting](https://gbstudio.dev/docs/scripting/gbvm/)
- [GB Studio Central — Learning GBVM](https://gbstudiocentral.com/tips/learning-gbvm/)
- [GBDK-2020 Documentation — ROM/SRAM Banking and MBCs](http://gbdk.org/docs/api/docs_rombanking_mbcs.html)
- [GBDK-2020 Documentation — Toolchain Settings (`lcc`, `bankpack`, `makebin`)](https://gbdk.org/docs/api/docs_toolchain_settings.html)
- [GBDK-2020 4.6.0 API Reference (`gb.h`)](http://gbdk.org/docs/api/gb_8h.html)
- [Building a Retro Handheld Game with ModRetro Chromatic — OpenAI](https://developers.openai.com/blog/build-a-game-with-modretro-chromatic)

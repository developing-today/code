# 32blit SDK (STM32H750, PicoSystem RP2040, RP2350 Catapult & Emscripten/Wasm): Multi-HAL Embedded Game Engine Contract & ROC Arcade Lessons (2026)

- **Category**: Games & Engines — Embedded Game SDKs, Open Handhelds & Portable Retro Runtimes
- **Lane**: Research Library Lane 1 — Games & Engines
- **Primary Targets**: [`32blit/32blit-sdk`](https://github.com/32blit/32blit-sdk) (MIT), [`32blit/32blit-examples`](https://github.com/32blit/32blit-examples), [`32blit/picosystem-boilerplate`](https://github.com/32blit/picosystem-boilerplate), [`32blit/32blit-lua`](https://github.com/32blit/32blit-lua), [32blit.com](https://32blit.com/)
- **Related Catalog Articles**:
  - [Arduboy FX & Thumby Color (RP2350) Ultra-Constrained Contracts](./arduboy-fx-and-thumby-color-rp2350-ultra-constrained-flash-cartridge-and-micro-handheld-contracts-2026.md)
  - [Playdate SDK 3.0–3.1.2 & 1-Bit Crank Contract](./playdate-sdk-30-to-312-season-three-and-1bit-crank-contract-refresh-2026.md)
  - [WASM-4 & Firefly Zero WebAssembly Fantasy Consoles](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [MicroW8 WebAssembly Size-Coding Fantasy Console](./microw8-webassembly-size-coding-fantasy-console-2025-2026-320x240-256kb-uw8-base-module-compression-curlywas-libretro-unlicense-and-vs-wasm-4-firefly-zero-and-vircon32-for-roc-arcade-2026.md)
  - [TIC-80 1.2–1.4.1 Multi-Backend & MIT Pro Model](./tic-80-12-to-141-multi-backend-metal-tanmatsu-libretro-save-state-gap-and-mit-pro-model-for-roc-arcade-2026.md)
  - [Bitsy 8.x, microStudio & LowRes NX Browser-First Fantasy Consoles](./bitsy-8x-microstudio-and-lowres-nx-2025-2026-browser-first-fantasy-consoles-tile-sprite-basic-microscript-single-file-html-and-vs-pico-8-tic-80-decker-for-roc-arcade-2026.md)
  - [Linux Handheld CFW 2026 (muOS, KNULLI, ROCKNIX & PortMaster)](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)
  - [Zaparoo Core v2.2.5 Stateful NFC Tokens & Handhelds](./zaparoo-core-v225-stateful-nfc-tokens-zapscript-and-handhelds-2026.md)
- **Program Refs**: `Refs #20785`, `Refs #28437`
- **Last Researched**: 2027-01-01

---

## 1. Executive Summary

**32blit** began as a 2019 Kickstarter open-source handheld console by Pimoroni built around STMicroelectronics' **STM32H750VB** (480 MHz ARM Cortex-M7, 1 MB SRAM, 32 MB XiP QSPI flash) and evolved into a clean, MIT-licensed **multi-HAL C++ game engine SDK** targeting bare-metal microcontrollers (STM32H750, RP2040 PicoSystem/PicoVision/VGA Board, and community RP2350 handhelds), desktop OSes (Linux/macOS/Windows via SDL2), and the browser via **Emscripten/WebAssembly** ([32blit.com](https://32blit.com/), [docs/pico.md](https://github.com/32blit/32blit-sdk/blob/master/docs/pico.md)).

While Pimoroni retired the original STM32H750 handheld citing STM32 silicon availability uncertainty ([Pimoroni 32blit Dev Kit](https://shop.pimoroni.com/en-us/products/32blit-dev-kit)), the SDK's architectural pattern—a strict **`init()` / 100 Hz `update()` / 50 FPS `render()`** contract sitting above swappable hardware abstraction layers (`32blit-stm32`, `32blit-pico`, `32blit-sdl`), paired with a declarative Python asset pipeline (`metadata.yml`, Tiled `.tmx`, fonts, spritesheets) and launcher file associations (`.lua` via `32blit-lua`, extended in March 2026 by Charlie Birks' **32blit "Catapult"** launcher on RP2350)—offers concrete lessons for **ROC Arcade (`#28437`)**, **Roc platform host boundaries**, and **`id`/Launchpad** multi-target distribution ([daft.games/other-projects](https://daft.games/other-projects)).

---

## 2. History & Evolution (2019–2026)

- **Kickstarter & Beta (2019–2020)**: Funded on Kickstarter by Pimoroni in May 2019 at £90 GBP with beta units shipping December 23, 2019 ([Wikibooks](https://en.wikibooks.org/wiki/History_of_video_games/Print_version/Ninth_Generation_of_Video_Game_Consoles)). Early specs targeted a 400 MHz Cortex-M7; production units shipped with the 480 MHz STM32H750VB and retained a microSD slot for expandable storage.
- **Hardware EOL & SDK Pivot (2021–2024)**: Pimoroni discontinued the 32blit hardware dev kit amid STM32 supply constraints ([Pimoroni](https://shop.pimoroni.com/en-us/products/32blit-dev-kit)) and shifted to the RP2040-based **PicoSystem** and **PicoVision**. Core maintainers (notably Charlie Birks / `Daft_Freak`) ported `32blit-sdk` to Raspberry Pi Pico (`32blit-pico`), preserving source portability across desktop, Wasm, STM32, and RP2040.
- **Scope Reset & Community Feedback**: Verified buyer reviews on Pimoroni's product page highlight an important product lesson: Pimoroni's original Kickstarter pitch promised 24 tutorials, bundled sprite/map/audio editors, and full C++ + Lua parity, much of which was quietly scaled back ([Pimoroni reviews](https://shop.pimoroni.com/en-us/products/32blit-dev-kit)). In practice, `32blit` succeeded as a **C++ + external tools (Tiled/Aseprite)** SDK rather than an all-in-one fantasy console like PICO-8 or TIC-80.
- **2025–2026 Living Ecosystem**:
  - **Browser Preservation via Emscripten**: Curated open-source game portals such as [FredyGames](https://fredygames.com/platforms/) compile MIT/free-licensed 32blit C++ games from source into browser WebAssembly via the 32blit Emscripten target with browser-local saves.
  - **RP2350 & "Catapult" Launcher (Mar 2026)**: On March 5, 2026, Charlie Birks published **32blit "Catapult"** (successor to "Slingshot"), an expanded 32blit launcher for larger-screen custom RP2350 handhelds supporting file handlers and Lua scripting ([daft.games/other-projects](https://daft.games/other-projects)).
  - **Cross-Console Portability**: Community developers have ported a native **WASM-4 runtime** onto `32blit-sdk` ([GitHub `wasm4` topic](https://github.com/topics/wasm4)) and maintain multi-target puzzle/arcade titles compiling across Playdate, Vircon32, WASM-4, PicoSystem, and 32blit ([Willems Soft](https://www.willemssoft.be/)).

---

## 3. Architecture & Core Engine Contract

### 3.1 Strict Three-Layer Separation

The repository isolates game logic from platform drivers via three distinct directories ([Pigweed mirror of `32blit-sdk`](https://pigweed.googlesource.com/third_party/github/32blit/32blit-sdk/)):

1. **`32blit/` (Portable Engine Core)**: Software renderer (`Surface`, `SpriteSheet`, `TileMap` with `mat3` affine transforms and per-scanline callbacks), primitive shapes (pixels, lines, filled rectangles/circles/polygons, bitmap fonts), `Timer`/`Tween` helpers, 8-channel audio synthesizer + `22,050 Hz` raw PCM `wave_buffer_callback`, file I/O abstraction, and an in-engine `Profiler` overlay ([32blit-examples](https://github.com/32blit/32blit-examples), [0-tilemaps tutorial](https://github.com/32blit/32blit-tutorials/blob/main/general/0-tilemaps/README.md)).
2. **`32blit-stm32/` & `32blit-pico/` (Bare-Metal HALs)**: Hardware-specific display, QSPI XiP flash, SD/FAT storage, USB CDC/MSC, input polling, and audio output drivers.
3. **`32blit-sdl/` (Desktop & WebAssembly HAL)**: SDL2 backend targeting Linux, Windows, macOS, and **Emscripten (WebAssembly)**, plus any platform with SDL2 support (including ARM Linux handhelds and Android via SDL2 cross-compilation).

### 3.2 Dual-Rate Loop (`update` vs. `render`)

Games implement three entry points ([`32blox.cpp`](https://github.com/ahnlak-blit32/32blox/blob/main/32blox.cpp), [`lua-00-getting-started`](https://32blit.github.io/32blit-tutorials/lua-00-getting-started.html)):

- `init()`: Selects screen mode (`screen_mode::lores` or `screen_mode::hires`), loads spritesheets/tilemaps, and configures audio channels.
- `update(uint32_t time_ms)`: Invoked on a fixed **~10 ms (100 Hz)** logic tick to advance physics, input state, timers, and tweens.
- `render(uint32_t time_ms)`: Invoked at **50 FPS** to draw the current frame into the active framebuffer.

Decoupling a 100 Hz simulation tick from a 50 FPS render cadence gives crisp input responsiveness and deterministic integer-stepped motion on microcontrollers without coupling gameplay speed to LCD refresh or dropped frames.

### 3.3 Hardware Target Matrix (Verified Specs)

| Attribute               | 32blit (STM32H750VB, EOL)                             | PicoSystem (RP2040)            | PicoVision (RP2040)       | VGA Board (RP2040)        |
| :---------------------- | :---------------------------------------------------- | :----------------------------- | :------------------------ | :------------------------ |
| **CPU & Clock**         | 480 MHz Cortex-M7 (FPU)                               | 250 MHz Dual M0+ (No FPU)      | 250 MHz Dual M0+ (No FPU) | 250 MHz Dual M0+ (No FPU) |
| **Usable Game RAM**     | 583 KB (of 1 MB SRAM)                                 | 151–207 KB (lores only)        | ~250 KB                   | ~189 KB                   |
| **Display Modes**       | 320×240 / 160×120 (RGB888)                            | 240×240 / 120×120 (RGB565)     | 320×240 / 160×120         | 160×120 only              |
| **Audio**               | 8-ch mini speaker (0.5 W)                             | 1-ch piezo buzzer              | 8-ch I2S DAC (3.5 mm)     | 8-ch I2S DAC (3.5 mm)     |
| **Code / Data Storage** | 32 MB XiP QSPI + 128 KB Flash; microSD                | 12 MB XiP QSPI; 4 MB FAT QSPI  | 2 MB XiP QSPI; microSD    | 2 MB XiP QSPI; microSD    |
| **Inputs & Sensors**    | D-pad, ABXY, Stick, Home/Menu, LIS3DHTR accel, Rumble | D-pad, ABXY, Power             | USB HID Gamepad (up to 6) | USB HID Gamepad (up to 6) |
| **Firmware Launcher**   | Built-in (`FLASH:` / `ROOT`)                          | None (`.uf2` single-app flash) | None                      | None                      |

_Source_: [`32blit-sdk/docs/pico.md`](https://github.com/32blit/32blit-sdk/blob/master/docs/pico.md), [Pimoroni 32blit Dev Kit](https://shop.pimoroni.com/en-us/products/32blit-dev-kit).

### 3.4 Packaging, Asset Pipeline & Launcher File Associations

- **Declarative Asset Compilation**: The Python CLI (`pip3 install 32blit`) converts PNG spritesheets, bitmap fonts, and Tiled `.tmx` maps into C++ headers/arrays at CMake build time, and embeds `metadata.yml` (title, author, version, category, `icon.png`, `logo.png`) directly into the `.blit` binary header ([picosystem-boilerplate](https://github.com/32blit/picosystem-boilerplate), [ninja-thief tutorial](https://32blit.com/community-tutorials/tutorials/ninja-thief/episode-1.html)).
- **File-Association Launcher Extensibility**: On STM32 (and now RP2350 Catapult), the firmware launcher supports **handler apps**. Installing `32blit_lua.blit` registers `.lua` files so users can drop plain `.lua` scripts onto the SD card (`ROOT`) and launch them straight from the main menu—an unusually clean micro-OS extension pattern without baking every scripting VM into base firmware ([`lua-00-getting-started`](https://32blit.github.io/32blit-tutorials/lua-00-getting-started.html)).

---

## 4. Design Trade-Offs, Failure Modes & Limitations

1. **`32blit-sdl` Is a HAL, Not an Emulator (Silent Budget Drift)**: Upstream explicitly warns that because `32blit-sdl` compiles natively to host x86_64/ARM64/Wasm with gigabytes of RAM and fast FPUs, games developed on desktop routinely blow past STM32H750's 583 KB RAM or RP2040's 151–207 KB RAM and lack of hardware FPU ([Pigweed mirror](https://pigweed.googlesource.com/third_party/github/32blit/32blit-sdk/)). Unlike [WASM-4](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md) (hard 64 KB linear memory cap enforced everywhere), `32blit` does not enforce target budgets in desktop builds.
2. **Tiered HAL Feature Degradation on RP2040**: Moving from STM32H750 to PicoSystem drops accelerometer, vibration, paletted screen mode, JPEG decoding, and `OpenMode::cached`; switches the framebuffer from RGB888 to RGB565; disables double-buffering in `hires` mode (degrading frame pacing); and makes MP3 decoding impractical ([docs/pico.md](https://github.com/32blit/32blit-sdk/blob/master/docs/pico.md)).
3. **No Built-In Rollback or Deterministic Save-State Snapshot**: Because games are arbitrary C++ binaries with heap/stack allocations rather than a fixed-RAM VM, `32blit` cannot offer automatic save states or GGPO-style rollback netplay. Its multiplayer API relies on direct USB OTG serial messaging between two handhelds with fixed host/device roles on Pico ([32blit-examples](https://github.com/32blit/32blit-examples), [docs/pico.md](https://github.com/32blit/32blit-sdk/blob/master/docs/pico.md)).
4. **Hardware Continuity Risk**: Tying an SDK's brand and initial tutorials to a single custom STM32 handheld exposed the community to silicon shortages; Pimoroni's pivot to PicoSystem (`draw()` vs. `render()`, 0–15 vs. 0–255 color pen range in PicoSystem's own separate SDK) fragmented beginner docs ([ninja-thief tutorial](https://32blit.com/community-tutorials/tutorials/ninja-thief/episode-1.html)).

---

## 5. Cross-Platform, WebAssembly & Android Implications

- **Zero-Runtime-Overhead WebAssembly Exports**: Because `32blit-sdl` compiles C++ directly to Wasm via Emscripten, 32blit titles run at full speed in browsers without emulating an ARM Cortex-M7 CPU—contrasting sharply with cycle-accurate retro cores. For web catalogs (like [FredyGames](https://fredygames.com/platforms/)), this enables instant browser play with IndexedDB/localStorage save persistence.
- **Android & Linux Handheld Portability**: Because the engine's only desktop dependency is SDL2, any `32blit` C++ game can be cross-compiled to Android (SDL2 Android NDK activity) or ARM Linux handhelds ([muOS/KNULLI/ROCKNIX/PortMaster](./linux-handheld-cfw-2026-muos-andromeda-knulli-scarab-rocknix-and-portmaster-packaging.md)) without touching game logic—matching the portability strategy praised by multi-handheld developers ([r/PlaydateDeveloper](https://www.reddit.com/r/PlaydateDeveloper/comments/1p4l49g/other_handheld_dev_consoles/)).
- **Capability Negotiation Gap**: `32blit` exposes hardware differences via compile-time `#ifdef` / missing-feature stubs rather than a formal runtime capability manifest, which complicates single-binary distribution across heterogeneous screens (320×240 vs. 240×240 vs. 160×120) and audio backends (8-ch vs. 1-ch piezo).

---

## 6. Concrete Relevance to Our Projects

### 6.1 ROC Arcade Catalog (`#28437`) & Roc Platform Host ABI

- **Adopt Dual-Rate `update(100 Hz)` / `render(50–60 FPS)` + Pure Asset Packing**: ROC Arcade's Roc platform host should expose a fixed-step `update` tick decoupled from `render`, plus a declarative build-time asset packer (`metadata.yml` + spritesheets/tilemaps/fonts) modeled on `32blit`'s Python CLI—eliminating runtime PNG/TMX parsing overhead on constrained targets.
- **Avoid the "HAL-Only Budget Drift" Trap**: Unlike `32blit-sdl`, ROC Arcade's desktop/Wasm host should enforce **opt-in strict budget profiles** (memory arena ceiling, software-only FPU warning, fixed-aspect framebuffer clamp) in CI and local dev so games don't silently break on low-end Android or microcontroller targets.
- **Adopt Launcher File-Association Handlers**: The `32blit-lua` / **Catapult** pattern—where a launcher delegates file extensions to registered runtime binaries rather than bloating core firmware—maps cleanly onto a modular ROC Arcade launcher (e.g., native Roc carts, `.wasm` carts, and scripting/story carts dispatched by MIME/extension).

### 6.2 `id`, Launchpad, Super & Cloudflare/Nix

- **Single-Source Multi-Target CI Matrix**: `32blit-boilerplate`'s GitHub Actions workflow builds Linux, Windows, macOS, Wasm, STM32, and RP2040 artifacts from one repo. Mirroring this with **Nix flakes** and **Cloudflare Pages/R2** lets Launchpad publish instant browser-playable Wasm previews alongside desktop/Android builds on every commit.
- **Explicit Capability Negotiation**: Rather than `32blit-pico`'s silent feature drops (e.g., RGB565 fallback, single-buffered hires), `id` and ROC Arcade manifests should declare required vs. optional capabilities (`audio_channels`, `min_resolution`, `haptics`, `accel`) so Launchpad can filter or warn before install.

---

## 7. Fact / Claim / Speculation Separation

- **Verified Facts**: STM32H750VB 480 MHz / 1 MB SRAM (`583 KB` usable) / 32 MB XiP QSPI / 320×240 specs, RP2040 PicoSystem/PicoVision/VGA Board table and API limitations, MIT license, `init`/`update` (~10 ms)/`render` (50 FPS) contract, `32blit-sdl` Emscripten/Wasm non-emulator warning, Pimoroni hardware EOL, `32blit-lua` file associations, and Charlie Birks' March 5, 2026 **32blit "Catapult"** RP2350 launcher ([docs/pico.md](https://github.com/32blit/32blit-sdk/blob/master/docs/pico.md), [Pimoroni](https://shop.pimoroni.com/en-us/products/32blit-dev-kit), [daft.games](https://daft.games/other-projects)).
- **Vendor / Community Claims**: 4+ hours battery life on 1200 mAh cell (Pimoroni store listing); ease-of-portability comparisons vs. Playdate and Godot on ARM Linux handhelds (community developer reports on Reddit).
- **Architectural Extrapolation**: Applying `32blit`'s launcher file-association model and enforcing strict desktop budget guards in ROC Arcade's Roc/Wasm host ABI.

---

## 8. Primary Citations & Links

1. [32blit Official Portal (`32blit.com`)](https://32blit.com/)
2. [`32blit/32blit-sdk` — Pico/RP2040 Port & Hardware Matrix (`docs/pico.md`)](https://github.com/32blit/32blit-sdk/blob/master/docs/pico.md)
3. [`32blit/picosystem-boilerplate` — Build, Asset Pipeline & API Limitations](https://github.com/32blit/picosystem-boilerplate)
4. [`32blit/32blit-examples` — Engine Demos (Audio, Tilemap, Profiler, Multiplayer)](https://github.com/32blit/32blit-examples)
5. [`32blit/32blit-tutorials` — Tilemaps & `mat3` Transforms](https://github.com/32blit/32blit-tutorials/blob/main/general/0-tilemaps/README.md)
6. [`32blit` Lua Getting Started & Launcher File Associations](https://32blit.github.io/32blit-tutorials/lua-00-getting-started.html)
7. [Pigweed Mirror of `32blit/32blit-sdk` README (`32blit-sdl` Non-Emulator Caveat)](https://pigweed.googlesource.com/third_party/github/32blit/32blit-sdk/)
8. [Pimoroni 32blit Dev Kit Product Page (Specs, EOL Notice & Reviews)](https://shop.pimoroni.com/en-us/products/32blit-dev-kit)
9. [Daft Games (`Daft_Freak`) — Other Projects (32blit "Catapult" Mar 2026 & RP2350 Handhelds)](https://daft.games/other-projects)
10. [FredyGames Platforms — Browser WebAssembly 32blit Archive (2026)](https://fredygames.com/platforms/)

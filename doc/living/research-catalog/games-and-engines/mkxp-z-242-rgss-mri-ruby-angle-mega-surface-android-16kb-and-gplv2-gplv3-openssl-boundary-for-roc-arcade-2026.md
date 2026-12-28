# `mkxp-z` (`2.4.2`): RGSS1/2/3 C++ + MRI Ruby Runtime, ANGLE Metal Path, Mega-Surface VRAM Fallback, Android 16 KB Ports, and GPLv2+/GPLv3 Boundary for ROC Arcade (2026)

- **Lane**: Research Library Lane 1 — Games & Engines (`lane1-b078`)
- **Last verified**: 2026-12-25
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Primary targets**: ROC Arcade Catalog (`#28437`), `doc/roc-arcade-program/`, Android (`id` / `Super`), Nix packaging
- **Related catalog notes**:
  - [EasyRPG Player 0.8.2 "Haste" (Dec 2026): `liblcf`, SDL3, Maniac Patch, OpenRTP, and GPLv3/MIT Boundary](./easyrpg-player-082-haste-dec-2026-liblcf-sdl3-maniac-patch-openrtp-and-gplv3-mit-boundary-2026.md)
  - [Solarus 2.0–2.1.4 (2025–2026): C++/Lua 2D ARPG Engine, Quest Archives, Launcher, and GPLv3 Boundary for ROC Arcade](./solarus-20-to-214-2025-2026-cpp-lua-2d-arpg-engine-quest-archives-launcher-and-gplv3-boundary-for-roc-arcade-2026.md)
  - [WASM-4 & Firefly Zero (2025–2026): WebAssembly Fantasy Consoles, 64 KB ROMs, `wasmi` Handhelds, and Built-In Rollback Netplay](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md)
  - [Macroquad 0.4.16 & Miniquad 0.4.11 (2025–2026): Minimalist Rust Wasm/Android Host and Soundness Trade-Offs](./macroquad-0416-and-miniquad-0411-2025-2026-minimalist-rust-wasm-android-host-and-soundness-tradeoffs-2026.md)
  - [Wasm-First PWA Cartridge Delivery from Repsiman for ROC Arcade (Starter)](./wasm-first-pwa-cartridge-delivery-from-repsiman-for-roc-arcade-starter.md)

## Executive Summary

**`mkxp-z`** ([`mkxp-z/mkxp-z`](https://github.com/mkxp-z/mkxp-z), latest `2.4.2` per [Emulation General Wiki](https://emulation.gametechwiki.com/index.php/MKXP-Z)) is the primary open-source, cross-platform C++ reimplementation of Enterbrain's **RGSS1 / RGSS2 / RGSS3** runtimes for **RPG Maker XP, VX, and VX Ace** games — filling the exact generational gap right above EasyRPG Player (which targets RPG Maker 2000/2003). Heavily forked from Ancurio's original `mkxp`, `mkxp-z` was created to run Win32-heavy fangames like _Pokémon Essentials_ and also powers native cross-platform ports of commercial indie games such as _OneShot_.

For **ROC Arcade Catalog (`#28437`)**, comparing `mkxp-z` against EasyRPG Player and Solarus exposes four concrete architectural lessons:

1. **Full CRuby (MRI) embedding vs. Wasm portability**: `mkxp-z` intentionally dropped `mruby` and `null` bindings to focus strictly on **MRI Ruby** ([`mkxp-z/mkxp-z`](https://github.com/mkxp-z/mkxp-z)), enabling real C-extension compatibility and Win32 shims at the cost of heavy native build chains and no clean Emscripten/Wasm browser runtime.
2. **GPU texture-limit fallback (`mega surface`)**: When a tileset `Bitmap` exceeds hardware maximum texture dimensions (32 Ki px on AMD/NVIDIA, 16 Ki px on Mali/Intel/Apple/LLVMpipe, 8 Ki px on PowerVR), `mkxp-z` stores it in **system RAM** as a read-only blitting source rather than crashing ([`mkxp-z/mkxp-z`](https://github.com/mkxp-z/mkxp-z)).
3. **macOS Apple Silicon ANGLE migration & Cocoa rewrite**: To avoid crashes on Apple Silicon and move off deprecated native OpenGL toward Metal, `mkxp-z` switched macOS rendering to **ANGLE**, which broke its original OpenGL keybinding overlay and forced a native Cocoa rewrite ([`mkxp-z/mkxp-z`](https://github.com/mkxp-z/mkxp-z)).
4. **GPLv2+ -> GPLv3 OpenSSL binary upgrade trap**: `mkxp-z` is licensed **GPLv2+**, but enabling its default `openssl` build option brings in OpenSSL's Apache-2.0 license — effectively licensing resulting binaries under **GPLv3** ([`mkxp-z/mkxp-z`](https://github.com/mkxp-z/mkxp-z)).

## 1. Architecture, Asset Handling, and Platform Trade-Offs

| Subsystem                     | `mkxp-z` Implementation                                                                                                                                                                                                         | Failure Modes & Trade-Offs                                                                                                                                                           |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Scripting VM**              | Embeds **MRI (CRuby)** exclusively; `mruby` and `null` bindings removed.                                                                                                                                                        | High compatibility with RPG Maker XP/VX/Ace Ruby scripts & native extensions, but makes browser/Wasm delivery impractical compared to pure-C++ EasyRPG or sandboxed Wasm cartridges. |
| **Graphics & GPU Limits**     | SDL2 + OpenGL (and **ANGLE -> Metal** on macOS Apple Silicon). Oversized tilesets fall back to RAM-backed **`mega surface`**.                                                                                                   | Any non-blit operation on a `mega surface` raises an error; mobile GPUs (Mali 16 Ki px, PowerVR 8 Ki px) hit the fallback far earlier than desktop GPUs (32 Ki px).                  |
| **Audio & Fonts**             | MIDI requires a user-supplied SoundFont (e.g., public-domain `GMGSx.sf2`); `.wma` audio is unsupported. Fonts search `Fonts/` across game/RTP paths with compiled-in **Liberation Sans** silent fallback.                       | Missing system fonts never crash boot (eliminating Windows RMXP's font-install fragility), but unlicensed/missing SoundFonts leave MIDI games silent unless bundled.                 |
| **Extensible Hooks & Config** | Per-game `mkxp.json` plus `Scripts/Preload/` (before game scripts) and `Scripts/Postload/` (after game scripts, RGSS3 only; [RetroBIOS `mkxp-z` profile citing PR #255](https://abdess.github.io/retrobios/emulators/mkxp_z/)). | Cleanly separates compatibility shims from unmodified game archives without binary patching.                                                                                         |

## 2. Android, 16 KB Page Alignment, and Mobile Touch Overlays (2025–2026)

While upstream `mkxp-z` focuses on Windows, Linux, and macOS, active community mobile forks demonstrate how legacy desktop engines adapt to modern Android:

- **[`BookerRues9/mkxp-z-android-reworked`](https://github.com/BookerRues9/mkxp-z-android-reworked)** (building on [`thehatkid/mkxp-z-android`](https://github.com/thehatkid/mkxp-z-android)): Shares one C++ engine tree across Android, Linux, Linux phones (Phosh), and iOS; CI builds all 4 Android ABIs in parallel with **16 KB page-size alignment checks**, stores per-game compatibility overrides in `mkxpz-compat.json`, and uses a portable JSON touch-control schema (`mkxpz-touch.json`) reusable across Android, Linux touchscreens, and iOS.
- **Scoped storage friction**: Both `mkxp-z-android` and `mkxp-z-android-reworked` rely on Android 11+ "All files access" (`/storage/emulated/0/mkxp-z`) to read unmodified PC game folders — a Play Store policy friction point avoided by sandboxed SAF/cartridge-bundle loaders (see also GPLv3 Play Store wrapper [Retrodex, Dec 23, 2026](https://play.google.com/store/apps/details?id=io.github.nelloascioneweb.retrodex&referrer=utm_source%3Dapkpure.com)).

## 3. Concrete Relevance to ROC Arcade Catalog (`#28437`) & `developing-today/code`

1. **Adopt `mkxpz-touch.json`-style portable touch-overlay schemas**: Defining virtual gamepad/touch layouts as a single declarative JSON spec shared across Android, Linux handhelds/tablets, and PWA/Wasm touchscreens avoids reimplementing per-platform overlay editors for ROC Arcade.
2. **Enforce mobile GPU texture-limit budgets & fallback rules**: Test ROC Arcade sprite atlases and tilesets against an explicit **8 Ki px / 16 Ki px** mobile GPU ceiling (PowerVR/Mali/Apple) rather than assuming desktop 32 Ki px limits.
3. **Never rely on OS-installed fonts or unbundled MIDI SoundFonts**: Follow `mkxp-z`'s compiled-in fallback font pattern (e.g., Liberation Sans / embedded bitmap font) and bundle permissive SoundFonts or pre-rendered Ogg/Opus audio inside cartridge manifests.
4. **Audit transitive license upgrades in Nix/CI**: `mkxp-z`'s GPLv2+ + OpenSSL (Apache-2.0) -> **GPLv3** binary shift is a textbook reminder to run automated license-compatibility checks (`cargo-deny` / Nix `meta.license` audits) and keep copyleft runtimes strictly isolated from our MIT/Apache-2.0 Roc host.

## References

1. [`mkxp-z/mkxp-z` — Official GitHub Repository (Architecture, MRI Bindings, ANGLE, Mega Surface, Fonts, MIDI, GPLv2+/OpenSSL->GPLv3 Notice)](https://github.com/mkxp-z/mkxp-z)
2. [Emulation General Wiki — _MKXP-Z_ (`v2.4.2`, Jan 28, 2026)](https://emulation.gametechwiki.com/index.php/MKXP-Z)
3. [`BookerRues9/mkxp-z-android-reworked` — Android 4-ABI 16 KB Alignment, `mkxpz-touch.json`, and `mkxpz-compat.json`](https://github.com/BookerRues9/mkxp-z-android-reworked)
4. [`thehatkid/mkxp-z-android` — Original Native Android Port & Android 10/11+ Storage Notes](https://github.com/thehatkid/mkxp-z-android)
5. [RetroBIOS — `mkxp-z` Core Profile (`Fonts/`, `Scripts/Preload/`, `Scripts/Postload/`, PR #255)](https://abdess.github.io/retrobios/emulators/mkxp_z/)
6. [Google Play — _Retrodex: Retro RPG Player_ (`mkxp-z`-based GPLv3 Android Player, Dec 23, 2026)](https://play.google.com/store/apps/details?id=io.github.nelloascioneweb.retrodex&referrer=utm_source%3Dapkpure.com)

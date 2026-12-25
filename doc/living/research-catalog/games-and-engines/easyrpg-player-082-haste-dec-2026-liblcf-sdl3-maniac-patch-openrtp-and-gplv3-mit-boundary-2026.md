# EasyRPG Player 0.8.2 "Haste" (Dec 2026) & `liblcf`: SDL3 Web/Desktop Runtime, Maniac Patch Emulation, OpenRTP, and Licensing Boundaries for ROC Arcade

- **Catalog Lane**: Research Library Lane 1 — Games & Engines
- **Batch / Series**: `lane1-b073` (`research-library-lane1-b073-v1`)
- **Last Verified**: 2026-12-24
- **Tracking**: `Refs #20785` (ROC Arcade Catalog `#28437`)
- **Primary Sources**:
  - [EasyRPG Player 0.8.2 "Haste" Downloads (released Dec 23, 2026)](https://easyrpg.org/player/downloads/)
  - [EasyRPG Development Blog — 0.8.2 "Haste" Release Notes](https://blog.easyrpg.org/)
  - [EasyRPG Player 0.8.1.1 "Stun – Patch 1" Release Notes (Jun 2, 2025)](https://blog.easyrpg.org/2025/06/easyrpg-player-0-8-1-1-stun-patch-1/)
  - [EasyRPG Player 0.8 "Paralyze" Release Notes (OpenRTP CC-BY 4.0 & Android APK/ZIP launch)](https://blog.easyrpg.org/2023/04/easyrpg-player-0-8-paralyze/)
  - [EasyRPG/Player GitHub Releases (C++17, CMake, SDL3, `nlohmann_json`, `lhasa`)](https://github.com/EasyRPG/Player/releases)
  - [F-Droid `org.easyrpg.player` Metadata (`GPL-3.0-or-later`)](https://gitlab.com/fdroid/fdroiddata/tree/master/metadata/org.easyrpg.player.yml)
  - [YNOproject `ynoengine` (Emscripten-only multiplayer fork of EasyRPG Player)](https://github.com/ynoproject/ynoengine)

## Executive Summary

**EasyRPG Player** is a free, open-source (`GPL-3.0-or-later`), cross-platform C++17 interpreter for **RPG Maker 2000 and 2003** (`RPG_RT`) games backed by the standalone **`liblcf`** format parser library. Released on **December 23, 2026**, **EasyRPG Player `0.8.2` "Haste"** (paired with `liblcf 0.8.2`) completes the transition to **SDL3 by default** across desktop and WebAssembly (Emscripten) builds, ships a reworked **web player with a built-in save manager and Screen Wake Lock**, introduces an official Linux **AppImage**, adds audio panning, expands **OpenRTP (`CC-BY 4.0`)** with RPG Maker 2003 battle animations and condition charsets, and broadens compatibility with binary-patched `RPG_RT` games (**Maniac Patch**, **Power Mode 2003** via `warp.dll`, and **DynRPG** plugins).

For **ROC Arcade (`#28437`)** and `developing-today/code`, EasyRPG offers a rich architectural case study in **long-lived deterministic game-VM preservation, Emscripten/Android packaging, and clean-room runtime-package separation**, while its **`GPL-3.0-or-later`** player license establishes a hard boundary against direct static embedding inside non-GPL proprietary or permissively licensed hosts (paralleling the same packaging boundary evaluated for [Ren'Py](./renpy-84-to-862-2025-2026-python-312-web-live2d-automated-testing-traceback-autosave-and-android-16-hardening-2026.md) and [GB Studio](./gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md)).

## 1. Architecture & Core Components

EasyRPG cleanly decouples **file-format parsing**, **runtime interpretation**, and **default runtime assets**:

| Layer | Component | Role & Technical Stack |
| --- | --- | --- |
| **Format Parser** | **`liblcf` (`0.8.2`)** | Standalone C++17 library reading/writing RPG Maker LCF binary formats (databases, maps, map trees, savegames); decoupled so editors, tools, and converters reuse parsing without linking the player runtime. |
| **Game Runtime** | **`EasyRPG/Player` (`0.8.2`, `GPL-3.0-or-later`)** | Event/battle interpreter, tilemap/picture renderer (`Pixman` + `libpng` + `zlib`), FreeType2 + HarfBuzz text shaping, multi-backend audio (`mpg123`, `WildMIDI`, `Ogg/Vorbis`, `libxmp`, `SpeexDSP`, `dr_wav`), and archive VFS (ZIP, LZH via `lhasa`). |
| **Platform Shell** | **SDL3 (default) / Emscripten / Android / libretro / Homebrew** | Desktop and Emscripten web builds default to **SDL3** in `0.8.2` (`-DPLAYER_TARGET_PLATFORM=SDL2` fallback); also builds as a **libretro** core, standalone Android APK, Linux AppImage, and console homebrew (Wii, 3DS, Switch, PS Vita; Nintendo DS in progress). |
| **Open Runtime Assets** | **OpenRTP (`CC-BY 4.0`)** | Clean-room replacement for proprietary RPG Maker Runtime Packages (sprites, tilesets, battle animations, condition poses) usable outside EasyRPG with attribution. |

## 2. `0.8.1.1` → `0.8.2` "Haste" (2025–2026) Highlights

Per the [EasyRPG Blog](https://blog.easyrpg.org/), [0.8.1.1 release notes](https://blog.easyrpg.org/2025/06/easyrpg-player-0-8-1-1-stun-patch-1/), and [GitHub releases](https://github.com/EasyRPG/Player/releases):

- **SDL3 Default & High-DPI Sharpness (`#2764`, `#3543`, `#3532`)**: Desktop and WebAssembly (Emscripten) targets now default to SDL3, eliminating blurry scaling on high-DPI Windows and browser displays while retiring deprecated Autotools in favor of CMake + CMake presets.
- **Reworked Emscripten Web Player (`#3556`, `#3643`)**: Ships a redesigned browser shell with a **save manager**, **Wake Lock API** integration to prevent screen sleep mid-session, and capability-aware fullscreen controls (automatically hidden on iOS Safari where unsupported).
- **Binary-Patch & Plugin Emulation Without Native x86 Execution**:
  - **Maniac Patch**: Reads the patch version embedded in the game's original `.exe` (e.g., `230831`), tracks interpreter execution state (`Get Game Info` common-event checks), and supports `Set Game Option` controls (focus-loss pause, Test Play toggle, custom frame rates—resetting cleanly on title return—text fast-forward, forced frame skipping, and mouse-in-message toggles).
  - **Power Mode 2003 & DynRPG**: Auto-detects `warp.dll` to emulate savegame checks, mouse/keyboard reads, and trigonometry (feature-complete except AAC audio), alongside DynRPG plugins (`Particle Effects`, `DynParams`, `GameClock`).
- **OpenRTP Expansion & Audio Panning**: Integrates VictorSena's RPG Maker 2003 battle animations and multi-pose condition charsets into OpenRTP (`CC-BY 4.0`) and adds stereo audio panning.
- **Android 15+ (`SDK 35`) & Cross-Platform Reliability**:
  - Manually computes insets for Android 15 edge-to-edge mode (`#3373`) and opts out of Predictive Back on affected scenes (`#3408`).
  - Supports launching games embedded directly inside an APK (standalone Play Store packaging without extract-and-double-storage overhead) as well as directly from `.zip` archives.
  - After a `0.8.1` regression where non-portable `isascii` replacement broke legacy ZIP filename encoding detection exclusively on Android and homebrew platforms (`#3401`), the team added **GitHub Actions ARM Ubuntu runners** (`#3404`) to catch architecture- and signed-`char`-dependent bugs in CI.
- **Web Multiplayer Ecosystem (`ynoengine`)**: [`ynoproject/ynoengine`](https://github.com/ynoproject/ynoengine) demonstrates an Emscripten-only fork of EasyRPG Player adding synchronized multiplayer over a companion server (`ynoserver`), proving the web runtime can be extended into shared-world browser lobbies.

## 3. Design Trade-Offs & Failure Modes

1. **Bug-for-Bug Compatibility vs. Clean VM Semantics**: Because legacy RPG Maker games depend on undocumented `RPG_RT` quirks (such as event-tile ID `0` passability overrides, invalid hand-edited tile IDs, and battle-targeting order before event removal), EasyRPG maintains compatibility hacks and explicit `.exe`-version heuristics. ROC Arcade should avoid this trap by publishing a strict, versioned cartridge ABI from day one (similar to [PICO-8](./pico-8-026-to-027-2024-2026-z8lua-preprocessor-removal-untrusted-cart-security-patch-p8scii-outlines-and-splore-prefetch-2026.md) and [Picotron](./picotron-02-to-03-beta-2026-fantasy-workstation-pod-filesystem-pfx6416-synth-8mips-lua-54-and-256k-png-cartridges-2026.md)).
2. **Legacy Encoding & Signed-`char` Portability**: Games distributed in ZIP/LZH archives rarely use UTF-8; heuristic encoding detection across Shift-JIS/CP1252/UTF-8 broke on ARM/Android when `char` signedness differed from x86_64. Any ROC Arcade archive loader should mandate UTF-8 in its native cartridge format and run ARM CI runners for native/Android ports.
3. **GPL-3.0-or-Later Copyleft Boundary**: `EasyRPG/Player` is `GPL-3.0-or-later`. While standalone invocation (e.g., launching EasyRPG as an external player binary or libretro core) keeps host code separate, statically linking EasyRPG Player into a non-GPL host triggers GPLv3 obligations. By contrast, **OpenRTP** (`CC-BY 4.0`) assets can be reused with attribution in non-GPL test cartridges.

## 4. Concrete Relevance to ROC Arcade (`#28437`) & `developing-today/code`

| Pattern from EasyRPG `0.8.2` | How to Apply in ROC Arcade / `developing-today/code` |
| --- | --- |
| **Reworked Emscripten Web Shell (Save Manager + Wake Lock + iOS Fullscreen Guard)** | Adopt the exact same browser-shell UX baseline for ROC Arcade's WebAssembly player (IndexedDB save import/export UI, Screen Wake Lock during active play, and graceful fullscreen hiding on iOS Safari), complementing [GB Studio's eject web template](./gb-studio-433-dec-2026-tilemap-debugger-eject-web-template-and-music-tracker-2026.md) and [GDevelop / Construct 3 web exports](./gdevelop-and-construct-3-visual-event-sheet-arcade-authoring-2026.md). |
| **SDL3 Default for High-DPI Desktop & Web** | Standardize native/web showcase shells on SDL3 rather than legacy SDL2 to get crisp high-DPI scaling on Windows and browser canvases out of the box. |
| **Zero-Extract APK & Archive VFS** | Design ROC Arcade's Android shell to mount compressed cartridge bundles directly from APK assets or user-selected `.zip` archives without unpacking a duplicate copy to internal storage, while explicitly handling Android 15+ edge-to-edge insets and Predictive Back opt-outs. |
| **Clean-Room OpenRTP (`CC-BY 4.0`) Starter Pack** | Ship a small, permissively/CC-BY-licensed "ROC Open Starter Pack" (tiles, sprites, UI chrome, audio cues) decoupled from the engine binary so prototype games and automated visual tests never depend on proprietary asset packs. |
| **ARM CI Gate for Portable C/C++/Rust/Zig Parsers** | Include Linux ARM64 CI runs alongside x86_64 whenever shipping binary archive/format parsers to catch `char`-signedness and stack-limit regressions before Android or handheld builds. |

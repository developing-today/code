# HaxeFlixel `6.0`–`6.2.1` & OpenFL `9.5.3` / Lime `8.3.2` (2025–2026): Cross-Target 2D Arcade Architecture (`hxcpp`, HashLink, HTML5, Android), `FlxDebugger`, `FlxReplay` & Music Streaming for ROC Arcade

- **Status**: Living Research Reference (Lane 1 — Games & Engines)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Batch**: `research-library-lane1-b107-v1`
- **Scope**: `HaxeFlixel/flixel` (`5.9.0` → `6.2.1`, Nov 3, 2026, MIT), `flixel-addons` (`4.0.2`, Aug 16, 2026), OpenFL (`9.5.0` → `9.5.3`, Dec 24, 2026) and Lime (`8.2.3` → `8.3.2`, May 2026 / `8.4` compatibility), cross-target compilation (`hxcpp`, HashLink, HTML5/JS, Android), `FlxDebugger` & `FlxReplay` VCR architecture, coordinate-space conversion contracts, streaming audio, and actionable lessons for the **ROC Arcade Catalog (`#28437`)**.

## 1. Executive Summary & 2025–2026 Inflection Point

[HaxeFlixel](https://github.com/HaxeFlixel/flixel) (`MIT`, 100% Haxe, 2.2k stars, 190 contributors) is one of the longest-running open-source 2D arcade engines, descending from Adam "Atomic" Saltsman's ActionScript 3 Flixel (ported to Haxe in 2011) and powering modern rhythm and indie arcade hits such as _Friday Night Funkin'_ and Psych Engine. Built on top of [OpenFL](https://github.com/openfl/openfl/releases) and [Lime](https://github.com/openfl/lime/releases), a single Haxe codebase compiles to native C++ (`hxcpp`), HashLink bytecode/C (`hl`/`hlc`), HTML5/JavaScript, Android, iOS, and even community console ports (e.g., [Slushi-Github/lime-nx](https://github.com/Slushi-Github/lime-nx) for Nintendo Switch).

Across 2025–2026, HaxeFlixel `6.0.0` through `6.2.1` and the underlying OpenFL `9.5.x` / Lime `8.3.x` stack shed Flash-era technical debt while adding high-value 2D arcade primitives ([HaxeFlixel CHANGELOG](https://github.com/HaxeFlixel/flixel/blob/dev/CHANGELOG.md); [Haxelib `flixel` versions](https://lib.haxe.org/p/flixel/versions/)):

1. **`6.0.0` (Jan 31, 2025)**: Removed long-deprecated Flash-era APIs (`FlxVector`, `FlxCamera.defaultCameras`, legacy `FlxPath`/`FlxTween` constants), tightened `FlxDirectionFlags` (deprecating implicit `Int` casts), improved camera lerping under non-fixed timesteps (`#2922`), added `FlxMath.getElapsedLerp` (`#3340`) and `FlxVirtualStick`.
2. **`6.1.0`–`6.1.2` (Apr–Dec 2025)**: Overhauled `FlxDebugger` with `LogBitmap`, `TrackObject`, HiDPI `-DFLX_DEBUGGER_SCALE=2`, and cross-target `FlxG.watch` float/int/hex parsing (`#3328`, `#3374`, `#3375`, `#3399`); removed Flash compiler conditionals from `FlxSound` (`#3406`) and added customizable `applySoundCurve` / `reverseSoundCurve` (`#3248`); updated `FlxGame` to poll inputs _before_ dispatching `FlxG.signals.preUpdate` (`#3442`); and added PS5 gamepad mappings (`#3380`).
3. **`6.2.0` (Jul 20, 2026) & `6.2.1` (Nov 3, 2026)**: Landed a major `FlxSound` initialization refactor + native **music streaming** (`#3518`, `#3558`, `#3586`, `#3636`) and `loopCount`/`loopUntil` (`#3546`); introduced `FlxMatrixSprite` (`#3427`), unified four-space coordinate converters (`frame`, `world`, `view`, `game`, `#3419`), `FlxBaseTilemap.rayAdvanced` / `forEachInRay` (`#3335`), `FlxTween` framerate throttling (`#3372`), `FlxBitmapText` clip-rect character culling (`#3655`), `FlxGamepadManager` model lookup (`#3653`) & Xbox Wireless Controller support (`#3664`), and `pixelPerfectRender` rounding instead of flooring (`#3638`).
4. **OpenFL `9.5.3` (Dec 24, 2026) & Lime `8.3.1`–`8.3.2` (Feb–May 2026)**: Fixed GCC 15 and ARM64 Linux `lime.ndll` builds, Android NDK/SDK/JAVA_HOME validation, Android DCE stripping of orientation listeners, OpenFL window-scale rendering bugs, and Lime `8.4` compatibility warnings ([OpenFL 9.5.3 changelog](https://lib.haxe.org/p/openfl/9.5.3/changelog); [Lime 8.3.1 changelog](https://lib.haxe.org/p/lime/8.3.1/changelog); [OpenFL releases](https://github.com/openfl/openfl/releases)).

## 2. Architecture & Design Contracts

### 2.1 Layered Runtime Stack: Haxe → Lime → OpenFL → HaxeFlixel

| Layer                    | Responsibility                                                                                                                                                     | Target Backends & Notes                                                                              |
| :----------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------- |
| **Haxe 4.3+ Compiler**   | Static typing, abstracts (`FlxPoint`, `FlxColor`, `FlxDirectionFlags`), build macros (`FlxAssetPaths`, `FlxVersionMacro`), DCE.                                    | Compiles to JS (HTML5), C++ (`hxcpp`), HashLink (`hl`/`hlc`), JVM, etc. Neko CI dropped in mid-2026. |
| **Lime (`8.3.2`)**       | Native windowing, SDL2/GL/OpenAL/Cairo bindings, input events, asset packaging, CLI build orchestration (`lime build`).                                            | Native `lime.ndll` on desktop/mobile; HTML5 Canvas/WebGL/WebAudio in browser.                        |
| **OpenFL (`9.5.3`)**     | Flash-inspired display list, `BitmapData`, `Shader`, `drawQuads`/`drawTriangles`, sound channels, `EventDispatcher`.                                               | Provides software (`renderBlit`) and hardware (`renderTile` / `drawQuads`) rendering abstractions.   |
| **HaxeFlixel (`6.2.1`)** | 2D game loop (`FlxGame`), `FlxState`/`FlxSubState`, pooled `FlxGroup`/`FlxContainer`, `FlxTilemap`, `FlxQuadTree`, `FlxDebugger`, `FlxReplay`, `FlxAsepriteUtils`. | Batteries-included 2D arcade toolkit; Aseprite JSON + tag/duration support built in (`5.3`–`5.4`).   |

### 2.2 Rendering Paths, Coordinate Spaces & Memory Pooling

- **Dual Render Paths (`renderTile` vs. `renderBlit`)**: Hardware-accelerated targets batch sprites via OpenFL's `drawQuads` (`FlxDrawQuadsItem`), while software/blitting targets composite into camera `BitmapData`. `6.2.0` formalized explicit converters between four coordinate spaces (`frame`, `world`, `view`, and `game`, `#3419`) on `FlxSprite`, `FlxObject`, and `FlxCamera` — eliminating a classic source of camera-zoom and HiDPI pointer bugs.
- **Explicit Object & Math Pooling (`FlxPool`, `FlxPoint.weak()`, `FlxGroup.recycle()`)**: Because Haxe targets garbage-collected runtimes (JS, `hxcpp` Immix GC, HashLink GC), HaxeFlixel relies heavily on weak-pooled `FlxPoint`/`FlxRect` structs (`putWeak()`) and `FlxGroup.recycle()` to avoid per-frame GC pauses. In `6.2.0`–`6.2.1`, multiple pool and frame-lookup leaks (`#3618`, `#3637`, `#3649`) were still being patched — highlighting the maintenance burden of manual weak-pooling in GC languages.
- **Tilemaps & Raycasting**: `5.9.0` overhauled `FlxTile` custom collision shapes (`overlapsObject`, `onCollide`, `forEachOverlappingTile`), and `6.2.0` added `rayAdvanced` and `forEachInRay` (`#3335`) for crisp 2D arcade line-of-sight and projectile queries.

### 2.3 Built-In `FlxDebugger` & `FlxReplay` VCR

Two standout arcade-authoring primitives distinguish HaxeFlixel from minimal 2D frameworks:

- **`FlxDebugger` (`6.1.0` Overhaul)**: Ships an in-game overlay toggled via hotkey with an `hscript`-powered live REPL console (with autocomplete and `step()` frame-stepping), live watch expressions (`FlxG.watch` with float/int/hex editing), visual hitbox/tilemap debug draw, `LogBitmap` texture inspection, `TrackObject` inspectors, and `-DFLX_DEBUGGER_SCALE=2` HiDPI support (`#3375`, `#3399`).
- **`FlxReplay` (`FlxG.vcr`)**: Records per-frame keyboard/mouse inputs plus `FlxRandom.currentSeed` for lightweight input replays and regression playback (`FlxReplay.getDuration` added in `5.9.0`). However, unlike [BizHawk](./bizhawk-210-to-2111-and-dec-2026-dreamcast-waterbox-determinism-bk2-tastudio-greenzone-and-lua-automation-for-roc-arcade-2026.md) or [WASM-4](./wasm-4-and-firefly-zero-2025-2026-webassembly-fantasy-consoles-64kb-roms-wasmi-handhelds-and-built-in-rollback-netplay-2026.md), `FlxReplay` is **not** bit-exact across platforms or non-fixed timesteps because HaxeFlixel's default loop uses `Float` `elapsed` deltas and platform-dependent math.

## 3. Trade-Offs, Failure Modes & Platform Gaps

1. **HashLink ARM64 Gap**: Lime `8.3.1` (Feb 2026) explicitly added an error when attempting to rebuild HashLink for ARM64 ([Lime 8.3.1 changelog](https://lib.haxe.org/p/lime/8.3.1/changelog)). On Apple Silicon and ARM64 Linux, developers must rely on `hxcpp` (slower compile times) or x86_64 Rosetta/emulation rather than native ARM64 HashLink JIT.
2. **Browser Fingerprinting ("Farbling") Breaks Pixel-Read Pipelines**: Privacy browsers like Brave randomize canvas pixel readbacks ("farbling"), which broke `FlxBitmapFont` (`4.9.0`) and `FlxStringUtil.bitmapToCSV` (patched in `6.2.0`, `#3542`). Any HTML5/Wasm arcade host that reads back canvas pixels for collision or font metrics hits the same hazard.
3. **GC & Manual `weak()` Pooling Footguns**: Forgetting `putWeak()` or mutating a recycled `FlxPoint` causes subtle aliasing bugs or silent leaks (`#3637`, `#3649`), whereas value-typed languages (Roc, Rust, Zig) pass small 2D vectors by value on the stack with zero GC pressure.
4. **OpenGL-Era Rendering Ceiling**: OpenFL/Lime still centers on OpenGL/WebGL and Cairo rather than modern Vulkan/Metal/WebGPU compute pipelines (unlike [LÖVE 12](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md) or [Defold 1.12+](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)).
5. **Android DCE & Build Toolchain Fragility**: Lime `8.3.1` had to fix Dead Code Elimination (DCE) stripping Android orientation-change listeners and add explicit path validation for `ANDROID_SDK` / `ANDROID_NDK_ROOT` / `JAVA_HOME` ([Lime 8.3.1 changelog](https://lib.haxe.org/p/lime/8.3.1/changelog)).

## 4. Benchmarks, Performance & Cross-Platform Posture

- **Verified State (No Standardized 2026 Public Benchmark Suite)**: HaxeFlixel does not publish cross-engine frame-time benchmarks against Heaps.io, LÖVE 12, or Defold. Community experience (e.g., _Friday Night Funkin'_ / Psych Engine modding) shows `hxcpp` and HashLink easily sustain 60–120+ FPS for sprite-heavy 2D rhythm/arcade games when textures are atlas-packed and `FlxBitmapText` clip-culling (`#3655`) is used, while HTML5/JS builds trade higher GC sensitivity and larger audio decode overhead (mitigated by `6.2.0` music streaming `#3518`).
- **WebAssembly vs. JS**: Haxe's primary web target for HaxeFlixel is **JavaScript (HTML5/WebGL)**, not WebAssembly — giving fast browser startup and wide compatibility, but lacking Wasm's deterministic linear-memory snapshot semantics for rollback netplay.
- **Android**: Supported via Lime + `hxcpp` + NDK (`FlxG.android`, `FlxVirtualStick`, `appCategory="game"`), though mobile packaging remains heavier and more sensitive to NDK/DCE flags than pure-Wasm or Rust/SDL3 hosts.

## 5. Comparative Positioning for 2D Arcade Development

| Dimension                  | **HaxeFlixel `6.2.1` (OpenFL/Lime)**                              | **Heaps.io (Haxe)**             | **LÖVE `12.0`**                   | **Defold `1.12+`**                             |
| :------------------------- | :---------------------------------------------------------------- | :------------------------------ | :-------------------------------- | :--------------------------------------------- |
| **License**                | MIT                                                               | MIT                             | zlib                              | Defold License (source-available)              |
| **Primary Targets**        | `hxcpp`, HashLink, HTML5/JS, Android/iOS                          | HashLink (`hl`/`hlc`), JS/WebGL | Desktop, Android/iOS (SDL3)       | HTML5/Wasm (1.06 MB), WebGPU, Mobile, Consoles |
| **Graphics Backend**       | OpenGL / WebGL / Cairo (`drawQuads`)                              | DirectX / OpenGL / WebGL        | Vulkan / Metal / OpenGL + Compute | WebGPU / Vulkan / OpenGL                       |
| **Built-In Arcade DX**     | `FlxDebugger` REPL, `FlxReplay` VCR, `FlxTilemap`, Aseprite utils | Low-level 2D/3D scene graph     | Minimal Lua API (bring your own)  | Full editor + hot reload + profiler            |
| **Determinism & Rollback** | Non-deterministic `Float` elapsed; `FlxReplay` input-only         | Manual                          | Manual                            | Manual                                         |

## 6. Concrete Relevance & Lessons for ROC Arcade (`#28437`)

1. **Adopt the Four-Space Coordinate Contract (`frame`, `world`, `view`, `game`)**: HaxeFlixel `6.2.0` (`#3419`) proved how many subtle 2D arcade bugs stem from mixing screen, camera-view, world, and sprite-frame coordinates. ROC Arcade's host-guest ABI should define explicit typed coordinate wrappers (`FramePos`, `WorldPos`, `ViewPos`, `GamePos`) with pure Roc conversion helpers from day one.
2. **Input Polling Before `preUpdate` & Mapped `ACCEPT`/`CANCEL` Verbs**: Borrow HaxeFlixel `6.1.1` (`#3442`) — always poll and latch controller/keyboard state _before_ invoking any cartridge `preUpdate` hook — and `5.9.0` (`#3276`) `ACCEPT`/`CANCEL` logical button mapping so Japanese vs. Western A/B conventions work cleanly across arcade cabinets, Steam Deck, and Android gamepads.
3. **Built-In Frame-Stepping Debugger + VCR Overlay**: HaxeFlixel's `FlxDebugger` (toggleable in-window hitbox draw, live variable watch, `LogBitmap`, and `step()` frame-stepping) is a gold-standard DX pattern for 2D arcade iteration. Pairing a lightweight ROC Arcade host overlay with deterministic fixed-point input recording (upgrading `FlxReplay` to bit-exact [ROC Arcade fixed-point determinism](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)) gives both rapid authoring and verifiable replay CI.
4. **Music Streaming & Loop Points (`loopCount` / `loopUntil`)**: HaxeFlixel `6.2.0` (`#3518`, `#3546`) underscores that 2D arcade hosts should separate short RAM-resident SFX buffers from streamed music tracks with explicit intro-to-loop timestamps (`loopTime` / `loopUntil`) rather than decoding full OGG/WAV soundtracks into heap memory on HTML5/Wasm.
5. **Avoid Canvas Pixel-Read Dependencies**: Take heed of Brave's canvas farbling breakages (`#3542`) — never rely on browser canvas readbacks for deterministic collision masks or bitmap-font layout in ROC Arcade's Wasm host.

## 7. Cross-Links & Related Catalog Entries

- [DragonRuby GTK & Heaps.io 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)
- [DragonRuby Hotload & HashLink `hlc` Patterns for ROC Arcade](./dragonruby-hotload-and-hashlink-hlc-patterns-for-roc-arcade-starter.md)
- [LÖVE `12.0` Milestone (2025–2026): Vulkan/Metal, Compute Shaders & HiDPI](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
- [Defold `1.12` (2026): 1.06 MB Wasm Builds, WebGPU & Engine Throttling](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
- [Phaser `v4.0`–`v4.2.1` (2026): Beam WebGL RenderNodes vs. Excalibur & LittleJS](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md)
- [Aseprite `1.3.18`–`1.3.18.7`: Decoder Hardening, POT Atlas CLI & Lua API v42](./aseprite-1318-to-13187-dio-decoder-hardening-pot-atlas-cli-and-lua-api-v42-2026.md)
- [ROC Arcade Fixed-Point Determinism & Audio Rewind Contract](./roc-arcade-fixed-point-determinism-and-audio-rewind-contract.md)

## 8. Primary Sources & Citations

- [HaxeFlixel/flixel GitHub Repository (`MIT`)](https://github.com/HaxeFlixel/flixel)
- [HaxeFlixel `CHANGELOG.md` (`5.9.0`–`6.2.1`, Nov 3, 2026)](https://github.com/HaxeFlixel/flixel/blob/dev/CHANGELOG.md)
- [Haxelib `flixel` Version History (`6.0.0`–`6.2.1`)](https://lib.haxe.org/p/flixel/versions/)
- [HaxeFlixel `flixel-addons` `CHANGELOG.md` (`4.0.2`, Aug 16, 2026)](https://github.com/HaxeFlixel/flixel-addons/blob/dev/CHANGELOG.md)
- [OpenFL GitHub Releases (`9.5.0`–`9.5.2`)](https://github.com/openfl/openfl/releases)
- [OpenFL `9.5.3` Changelog (Dec 24, 2026)](https://lib.haxe.org/p/openfl/9.5.3/changelog)
- [Lime GitHub Releases (`8.2.3`–`8.3.2`)](https://github.com/openfl/lime/releases)
- [Lime `8.3.1` Changelog (Feb 16, 2026)](https://lib.haxe.org/p/lime/8.3.1/changelog)
- [Slushi-Github/lime-nx (Experimental Nintendo Switch Lime Fork, Jul 2026)](https://github.com/Slushi-Github/lime-nx)

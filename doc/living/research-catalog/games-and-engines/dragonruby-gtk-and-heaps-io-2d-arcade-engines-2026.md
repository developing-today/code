# DragonRuby GTK & Heaps.io (Haxe / HashLink) — 2D Arcade Engines (2026)

- **Slug**: `dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026`
- **Category**: 2D Game Engines & Toolkits
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [DragonRuby Hot-Reload & HashLink HL/C Patterns Starter](./dragonruby-hotload-and-hashlink-hlc-patterns-for-roc-arcade-starter.md)
  - [Defold 1.13–1.14 & LÖVE 12 Late-2026 Refresh](./defold-113-to-114-and-love-12-late-2026-refresh.md)
  - [Sega Model 1/2/3 & NAOMI 3D Arcade Hardware (2026)](./sega-model-2-model-3-and-naomi-3d-arcade-hardware-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Two battle-tested, code-first 2D/2.5D engines illustrate opposite ends of the fast-iteration vs. native-compilation spectrum for arcade development: **DragonRuby Game Toolkit (GTK)**—a minimalist, hot-reloading mRuby + SDL engine (v6.x, 260 total releases as of October 8, 2026) that introduced a **100% free, commercial, royalty-free Jam License** on August 8, 2026 with full Standard API parity and Web export ([DragonRuby itch.io](https://dragonruby.itch.io/dragonruby-gtk), [DragonRuby Community](https://dragonruby.itch.io/dragonruby-gtk/community))—and **Heaps.io**, the Haxe-powered GPU graphics framework behind _Dead Cells_, _Northgard_, _Wartales_, and _Dune: Spice Wars_, which targets **WebGL** alongside the **HashLink** VM (`hl/jit` with `hl --hot-reload` and `hl/c` ahead-of-time C codegen over SDL or DirectX 12) ([HeapsIO/heaps](https://github.com/HeapsIO/heaps), [Heaps HashLink Wiki](https://github.com/HeapsIO/heaps/wiki/HashLink)).

## 2. Architecture & Design

### 2.1 DragonRuby GTK (`v6.x`, 2026)

- **Core Loop & Data-Oriented Primitives**: Built on mRuby and SDL (co-authored with SDL maintainer Ryan C. Gordon), DragonRuby exposes a single `tick(args)` entry point where developers push plain hashes/arrays into `args.outputs.sprites`, `solids`, `labels`, `lines`, and `sounds`—no heavyweight scene tree or GUI editor overhead.
- **Instant Live Hot-Reloading**: Saving any `.rb` file reloads code live into the running 60 FPS loop while preserving `args.state`, making gameplay feel tuning (hitstop, coyote time, bullet patterns) nearly instantaneous.
- **Cross-OS Single-Command Packaging**: The Standard License cross-compiles Windows, macOS, x86 Linux, arm64 Linux, Raspberry Pi, and Web binaries from any host OS without needing a Mac for macOS builds; the August 8, 2026 **Jam License** (~58–61 MB download) unlocks full Standard APIs for free commercial Web releases (mirroring fantasy-console ergonomics) ([DragonRuby itch.io](https://dragonruby.itch.io/dragonruby-gtk)).

### 2.2 Heaps.io + Haxe (`4.3.7` / `5.0.0-preview.1`) & HashLink

- **Dual Execution Strategy (`hl/jit` vs. `hl/c`)**: During development, Haxe compiles rapidly to HashLink bytecode (`-hl bin/game.hl`) and runs with `hl --hot-reload` ([System.hl.hx](https://github.com/HeapsIO/heaps/blob/master/hxd/System.hl.hx)). For shipping native builds (desktop, mobile, consoles), Haxe compiles to **HashLink/C** (`-hl bin/hlout/game.c`), which GCC/Clang/MSVC compiles at `-O3` against `libhl`, `heaps.hdll`, and either `-lib hlsdl` (SDL/OpenGL) or `-lib hldx` (`-D dx12` for DirectX 12) ([HashLink Wiki](https://github.com/HeapsIO/heaps/wiki/HashLink)).
- **WebGL Target**: The same Haxe codebase compiles directly to JS + WebGL (`haxe [sample]_js.hxml`), enabling browser demos alongside native console/PC releases ([Heaps README](https://github.com/HeapsIO/heaps/blob/master/README.md)).
- **Haxe 5 Evolution**: Haxe `4.3.7` remains the stable baseline while `5.0.0-preview.1` (July 2025, active through late 2026 CI) trims legacy targets (dropping 32-bit Windows, Java, and C#), migrates `hl.Format` into `format/heaps`, and tightens macro/null-coalescing typing ([Haxe Releases](https://github.com/HaxeFoundation/haxe/releases), [Haxe 5 Preview](https://haxe.org/download/version/5.0.0-preview.1/)).

## 3. Trade-Offs, Failure Modes & Limitations

- **DragonRuby Licensing & Closed Runtime**: Unlike MIT-licensed Heaps/LÖVE/Godot, DragonRuby's C runtime is proprietary (Indie/Pro tiers required for iOS/Android/console exports; Jam License is Web-only), and arbitrary polygon drawing is not a first-class primitive compared to sprites/rectangles/lines ([DragonRuby Community](https://dragonruby.itch.io/dragonruby-gtk/community)).
- **Heaps Documentation & Minimal Batteries**: Heaps intentionally omits a Unity/Godot-style scene editor; teams build bespoke editors (such as Deepnight's LDtk + GameBase workflow) ([Deepnight Games](https://deepnight.net/author/deepnight/)). High-DPI windowing on SDL/macOS historically required explicit `NSHighResolutionCapable` and `-D highdpi` plumbing ([Heaps #589](https://github.com/HeapsIO/heaps/issues/589)).

## 4. Cross-Platform, Wasm & Android Implications

- **Wasm / Web**: DragonRuby's Jam License Web export proves that a ~60 MB self-contained SDK with single-command Web output lowers contributor friction dramatically; Heaps targets JS/WebGL directly without Emscripten overhead.
- **Android / Handhelds**: Heaps compiles to native Android/iOS via HashLink/C + SDL; DragonRuby targets Android/iOS/Switch on Indie/Pro tiers and Steam Deck/Raspberry Pi on Standard.

## 5. Concrete Relevance to `developing-today/code` (ROC Arcade `#28437`)

- **Roc Pure-Data `tick` Contract**: DragonRuby's `args.state` + declarative `args.outputs` primitive list maps almost 1-to-1 onto a pure functional **Roc Arcade** platform where `step : State, Input -> (State, List DrawCmd)` enables deterministic replay, hot-reload state preservation, and zero hidden global mutation.
- **Dual Dev/Release Pipeline**: Heaps' split between fast dev iteration (`hl/jit` + `--hot-reload`) and AOT native/C release (`hl/c` -> `-O3`) mirrors how ROC Arcade can pair fast Wasm/interpreted dev reload with AOT native/Wasm32 release cartridges.

## 6. Verification & Epistemic Notes

- **Verified Facts**: DragonRuby v6.x, 260 total releases (Oct 8, 2026), Aug 8, 2026 Jam License terms/sizes, Heaps.io SDL/DX12/WebGL/HashLink `hl/jit` & `hl/c` flags, and Haxe `4.3.7` / `5.0.0-preview.1` changes are verified from official itch.io pages and GitHub repositories.

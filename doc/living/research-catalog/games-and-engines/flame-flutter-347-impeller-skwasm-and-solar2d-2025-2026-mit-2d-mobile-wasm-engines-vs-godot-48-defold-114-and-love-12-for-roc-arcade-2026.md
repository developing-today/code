# Flame (Flutter 3.47 Impeller / `skwasm`) & Solar2D (`2025.3721`–`2026.3739`): MIT 2D Mobile & Web Engines vs. Godot 4.8, Defold 1.14 & LÖVE 12 for ROC Arcade (2025–2026)

- **Catalog Lane**: Research Library Lane 1 — Games & Engines (`games-and-engines`)
- **Series Slug**: `research-library-lane1-b138-v1`
- **Status**: Completed (`2026-12-28`)
- **Next Refresh**: `2027-04-01` (Flame `2.0` release milestone, Flutter Web WasmGC-by-default / Graphite-vs-Impeller WebGPU decision, and Solar2D `2027` HTML5 stabilization)
- **Tracking Refs**: `Refs #20785`, `Refs #28437`

## Executive Summary

**Flame** (MIT, Dart/Flutter) and **Solar2D** (MIT, Lua/Box2D, ex-Corona SDK) represent two distinct lineages of **permissively licensed, mobile-first 2D game frameworks** that remain actively shipped in late 2026—offering sharp lessons for ROC Arcade (`#28437`) on **Android 16 KB page alignment**, **app-shell + canvas composition**, and **WebAssembly renderer trade-offs**:

- **Flame + Flutter `3.47` / Dart `3.13` (Aug–Oct 2026)**:
  - **Impeller Unifies Mobile & Desktop**: Flutter `3.47` (August 2026; patched to `3.47.6` Oct 1, 2026) made **Impeller** the default renderer across **macOS, Windows, and Linux desktop** in addition to **iOS (Metal)** and **Android API 29+ (Vulkan)**, eliminating Skia shader-compilation jank via precompiled PSOs and tile-based rasterization ([Monterail Flutter 2026](https://www.monterail.com/blog/flutter-development-trends), [Flutter Frame Pipeline Deep Dive](https://medium.com/@m.m.shahmeh/flutter-performance-deep-dive-skia-impeller-and-the-frame-pipeline-e1b82fd1d3a5)).
  - **Web Still Runs Skia (`canvaskit` / `skwasm` WasmGC)**: Flutter removed its legacy HTML renderer in `3.29`, so Flutter/Flame Web always renders to a canvas—either `canvaskit` or the slimmer `skwasm` via `flutter build web --wasm` (requiring **WasmGC**, with automatic JS fallback on browsers lacking WasmGC such as older iOS Safari). Impeller does **not** target Web yet (WebGPU / Skia Graphite remains undecided).
  - **Flame Ecosystem**: Code-first component system (`FlameGame`, overlays seamlessly mixing Flutter UI widgets with the game loop), MIT-licensed, `flame_3d` (`0.3.2`) for lightweight 3D experiments, and **Flame `2.0`** actively in development ([Futigo 2026](https://futigo.io/insights/open-source-game-engines-compared-2026), [Codigee Flutter 3D](https://codigee.com/blog/flutter-3d)).
- **Solar2D (`2025.3721` → `2025.3726` → `2026.3739`, Nov 26, 2026)**:
  - **MIT Lua + Box2D Mobile Veteran**: Continues shipping frequent public builds (`2026.3739` on Nov 26, 2026) with zero royalties and a fast Lua 2D API ([Solar2D Releases](https://github.com/coronalabs/corona/releases)).
  - **Android 16 KB Page-Size Friction**: Solar2D added Android API 35 and 16 KB staging in `2025.3721` and `2025.3726` (`#860`) and rebuilt core plugins (`openssl`, `memory bitmap`, `utf8` v6, `bit`), yet third-party native `.so` plugins repeatedly broke Google Play 16 KB validation ([Solar2D 3726](https://forums.solar2d.com/t/solar2d-2025-3726-has-been-released/357621), [Solar2D 16 KB Thread](https://forums.solar2d.com/t/solved-16kb-error-with-2025-3726/357631)).
  - **HTML5 Beta Fragility**: HTML5 export remains in Solar2D's `beta-testing/html5` tier; despite custom font positioning fixes (`#862` in `2025.3726`), 2025–2026 developers continued reporting `AudioContext` startup blocks, Android 16 focus-loss freezes, JPG load errors, and `RuntimeError: memory access out of bounds` ([Solar2D HTML5 Forum](https://forums.solar2d.com/c/beta-testing/html5/96)).
- **Verdict for `developing-today/code` & ROC Arcade (`#28437`)**: Neither Flame nor Solar2D replaces our Rust/`wgpu`/SDL3 or Godot `4.8` / Defold `1.14` baselines for ROC Arcade cartridges—Flame carries the full Flutter/Dart engine & Skia-Wasm web download overhead without an editor, while Solar2D's HTML5 backend is beta-grade and tied to legacy OpenGL/Lua plugin packaging. However, Flame's **widget-overlay + game-canvas architecture** and **Impeller `saveLayer` frame-budget discipline** offer immediately useful patterns for the ROC Arcade Android/desktop shell.

---

## 1. Architecture & 2025–2026 Evolution

### 1.1 Flame on Flutter `3.47` (Dart `3.13`)

Flame is a modular, code-first 2D game engine layered directly on top of Flutter's `RenderObject` / `Canvas` pipeline:

- **Hybrid App + Game Loop**: Because a Flame game is an ordinary Flutter widget (`GameWidget`), menus, settings, accessibility overlays, purchases, and navigation reuse standard Flutter widgets without building a bespoke in-engine UI toolkit.
- **Impeller Everywhere Native (Flutter `3.47`, Aug 2026)**:
  - **Mobile**: Default on iOS (Metal) and Android API 29+ (Vulkan, default since `3.27`, OpenGL ES fallback below API 29). Flutter `3.27+` handles Android 16 KB page alignment for the engine itself, though third-party native FFI plugins still require 16 KB ELF audits.
  - **Desktop**: Became default on macOS, Windows, and Linux in Flutter `3.47` (Aug 2026).
  - **Tile-Based & Predictable**: Exposes `RenderTargetCache` and PSO variant caches explicitly, splits frame rasterization across threads, and precompiles shaders via Flutter's strict shader toolchain (requiring `pubspec.yaml` shader declarations rather than legacy Skia GLSL ES 1.00 extensions).
- **WebAssembly (`skwasm` + WasmGC)**: Flutter Web builds via `flutter build web --wasm` emit both a WasmGC binary (`skwasm` slim Skia renderer) and a JS fallback for non-WasmGC browsers, while blocking packages that still depend on legacy `dart:html` (must use `package:web` and `dart:js_interop`).

### 1.2 Solar2D (`2025.3721` → `2026.3739`)

Forked open-source (MIT) from Corona SDK in 2020 and maintained via community sponsorships:

- **Fast Lua 2D Core**: Pairs Lua scripting with an integrated Box2D physics engine (including `#858` in `2025.3726` fixing a Box2D joint use-after-free crash on world deletion), instant desktop simulator live-reload, and a directory of GitHub-hosted native plugins (`com.solar2d` / `com.coronalabs`).
- **2025–2026 Maintenance Reality**: Active builds reached `2026.3739` (Nov 26, 2026), focused primarily on keeping iOS/tvOS/macOS and Android (API 35 + 16 KB page alignment) store-compliant rather than rewriting the renderer for Vulkan/WebGPU.

---

## 2. Comparative Matrix: Flame (`3.47`) vs. Solar2D (`2026.3739`) vs. Godot `4.8`, Defold `1.14` & LÖVE `12`

| Dimension           | Flame (Flutter `3.47` / Dart `3.13`)                         | Solar2D (`2026.3739`, Nov 2026)                     | Godot `4.8` (Dec 2026)         | Defold `1.14` (2026)                   | LÖVE `12` (2025–2026)         |
| :------------------ | :----------------------------------------------------------- | :-------------------------------------------------- | :----------------------------- | :------------------------------------- | :---------------------------- |
| **License**         | **MIT** (Flame) + BSD-3 (Flutter)                            | **MIT**                                             | **MIT**                        | Defold License (source-available, \$0) | **zlib**                      |
| **Language**        | Dart (`3.13`, AOT native + WasmGC)                           | Lua                                                 | GDScript / C# / GDExtension    | Lua / Native Extensions                | Lua / LuaJIT                  |
| **Visual Editor**   | None (code-first; Tiled/Rive plugins)                        | Simulator only (no scene editor)                    | Full 2D/3D scene & tile editor | Full 2D/3D editor                      | None (code-first)             |
| **Native Renderer** | **Impeller** (Vulkan/Metal/DX on mobile & desktop)           | Legacy OpenGL / Metal                               | Vulkan, DX12, Metal, GLES3     | Vulkan, OpenGL, WebGPU                 | Vulkan, Metal, OpenGL         |
| **Web / Wasm**      | **`skwasm` (WasmGC) + JS fallback** (Skia; no HTML renderer) | **Beta HTML5/Wasm** (known focus/audio/OOB issues)  | Wasm + SIMD                    | **~1.06 MB Wasm + WebGPU**             | Web port community-maintained |
| **Android 16 KB**   | Engine aligned (`3.27+`); audit native plugins               | Core aligned (`2025.3721+`); 3P `.so` plugins break | Production aligned             | Production aligned                     | Manual NDK packaging          |
| **Best-Fit Niche**  | 2D casual/arcade games embedded inside Flutter apps          | Legacy Corona/Lua mobile 2D apps                    | General indie 2D/3D & tools    | Ultra-small Web + mobile 2D            | Rapid Lua 2D prototypes       |

---

## 3. Failure Modes & Performance Pitfalls

1. **Impeller `saveLayer` Frame-Budget Exhaustion (Flame/Flutter)**: On mid-tier Android with Impeller/Vulkan, a single full-screen `saveLayer` (implicitly triggered by `BackdropFilter`, `Opacity` on complex subtrees, or certain clipping modes) costs **~2–4 ms** of raster time; stacking three blows a `16.6 ms` 60 fps budget ([Flutter Frame Pipeline](https://medium.com/@m.m.shahmeh/flutter-performance-deep-dive-skia-impeller-and-the-frame-pipeline-e1b82fd1d3a5)). Games using Flutter UI overlays must pre-bake blurs or downsample inside an isolated `RepaintBoundary`.
2. **Flutter Web Dual-Universe Split**: Because Impeller does not target Web, Flame games must test shaders and performance separately against Skia `canvaskit`/`skwasm` on browsers, and deal with larger initial Wasm payloads than Defold (`~1.06 MB`) or custom Rust `wgpu` builds.
3. **Solar2D Native Plugin 16 KB Blind Spot**: Even when the engine itself passes Google Play's 16 KB page-size check (`2025.3721`/`2025.3726`), unpinned or outdated third-party `.so` plugins silently fail Play Console validation until each plugin is audited and bumped (e.g., `utf8` v6).
4. **Solar2D HTML5 Beta Caveats**: Unhandled `AudioContext` autoplay restrictions, Android 16 focus-loss freezes, and occasional Wasm out-of-bounds memory errors make Solar2D risky for browser-first arcade distribution compared to Defold `1.14`, Phaser `4`, or Rust `wgpu`.

---

## 4. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

1. **Shell + Canvas Composition Pattern (from Flame)**: ROC Arcade's Android and desktop launcher shells benefit from Flame's core insight—keep chrome (cartridge catalog, settings, leaderboards, accessibility) in the native/app UI layer while isolating the deterministic game loop inside a dedicated GPU surface, **avoiding full-screen translucent blur passes over the live game surface** so mid-tier Android devices keep their `16.6 ms` budget.
2. **Plugin / Native `.so` 16 KB CI Gate (from Solar2D & Flutter)**: Both ecosystems demonstrate that engine-level 16 KB alignment is insufficient—our Android CI gate (`android-16kb-alignment-ci-gate`) must inspect **every bundled `.so`** (including third-party audio, physics, or crypto libraries) inside the final APK/AAB before release.
3. **WebGPU vs. Skia-Wasm Footprint**: Flutter Web's lack of Impeller/WebGPU and Solar2D's beta HTML5 constraints reinforce why ROC Arcade's browser target should stay on a lean **Rust/`wgpu` or Defold-class WebGPU/Wasm** runtime rather than pulling in a full UI framework's Skia-Wasm bundle.
4. **Distinguishing Verified Facts vs. Community Claims**:
   - _Verified facts_: Flutter `3.47.6` / Dart `3.13` (Oct 2026), Impeller desktop default in `3.47`, Flutter `3.29` HTML renderer removal, `skwasm` WasmGC + JS fallback, `flame_3d` `0.3.2`, Solar2D `2025.3721`/`2025.3726` (`#858`, `#860`, `#862`) and `2026.3739` (Nov 26, 2026) releases, and Solar2D Play Console 16 KB third-party plugin failures.
   - _Practitioner estimates_: Mid-tier Android Impeller `saveLayer` cost (~2–4 ms) and generic "40–50% faster delivery" Flutter marketing claims.

---

## 5. Cross-Linked Catalog & Primary Sources

### Related Catalog Entries

- [Godot 4.8 (Dec 2026) — Docks, Embedded 2D Edit, Texture Streaming & Android SDK Refresh](./godot-48-dec-2026-docks-embedded-2d-edit-texture-streaming-and-android-sdk-refresh.md)
- [Defold 1.12 — 1.06 MB Wasm HTML5 Builds, WebGPU Backend & Engine Throttling](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
- [LÖVE 12.0 Milestone — Vulkan/Metal, Compute Shaders & HiDPI Mobile Gaps](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
- [Bevy 0.16–0.20 — ECS Relationships, GPU-Driven Rendering, Solari & Feature Collections](./bevy-016-to-020-ecs-relationships-gpu-driven-rendering-solari-and-feature-collections-2026.md)
- [libGDX 1.13–1.14.2 — Apache-2.0 JVM Framework, `gdx-teavm` 1.7.1 Wasm, WebGPU & Android 16 KB](./libgdx-113-to-1142-2025-2026-apache2-jvm-framework-gdx-teavm-171-wasm-c-gdx-webgpu-android-16kb-and-vs-monogame-godot-48-and-sdl3-for-roc-arcade-2026.md)
- [DragonRuby GTK & Heaps.io — 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)

### Primary References

- Open-Source Game Engines Compared (Nov 15, 2026 — Flame, Godot, Bevy, Defold): https://futigo.io/insights/open-source-game-engines-compared-2026
- Top Flutter Development Trends 2026 (Oct 4, 2026 — Flutter `3.47.6`, Dart `3.13`, Impeller Desktop, Flame `2.0`): https://www.monterail.com/blog/flutter-development-trends
- Flutter Performance Deep Dive — Skia, Impeller, `skwasm` & 16 KB Alignment (May 4, 2026): https://medium.com/@m.m.shahmeh/flutter-performance-deep-dive-skia-impeller-and-the-frame-pipeline-e1b82fd1d3a5
- Flutter 3D in 2027 (`flame_3d 0.3.2`, Nov 28, 2026): https://codigee.com/blog/flutter-3d
- Solar2D GitHub Releases (`2026.3739`, Nov 26, 2026): https://github.com/coronalabs/corona/releases
- Solar2D `2025.3726` Release Notes (`#858`, `#860`, `#862`): https://forums.solar2d.com/t/solar2d-2025-3726-has-been-released/357621
- Solar2D Android 16 KB Alignment & Plugin Audit Threads: https://forums.solar2d.com/t/recompile-your-app-with-16-kb-native-library-alignment/357351 | https://forums.solar2d.com/t/solved-16kb-error-with-2025-3726/357631
- Solar2D HTML5 Beta Forum Tracker (2025–2026): https://forums.solar2d.com/c/beta-testing/html5/96

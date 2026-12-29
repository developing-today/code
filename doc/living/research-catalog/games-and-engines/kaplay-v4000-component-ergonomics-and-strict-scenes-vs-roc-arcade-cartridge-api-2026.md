# KAPLAY `v4000` Component Ergonomics & Strict Scenes vs. ROC Arcade Cartridge API

- **Slug**: `kaplay-v4000-ergonomics-vs-roc-arcade-starter`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r2` (promoted from `r1` starter synthesis)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [KAPLAY (`v3001` → `v4000.0.0-alpha.28`, 2024–Dec 2026) Deep Dive](./kaplay-v3001-to-v4000-alpha28-2025-2026-kaboom-successor-typed-scenes-systems-ik-and-webgl-2026.md)
  - [FamiStudio `4.5.5` NES Sound Engine vs. Furnace Tracker & Kira](./famistudio-455-nes-sound-engine-vs-furnace-tracker-and-kira-for-roc-arcade-chiptune-2026.md)
  - [WASM-4 & TIC-80 Fantasy Console Architectures](../software-tools/wasm4-tic80-fantasy-console-architectures.md)
  - [UX Mobile & Accessibility](../crosscutting/ux-mobile-accessibility.md)

## 1. Executive Summary

Between 2024 and December 2026, **KAPLAY** (`kaplayjs/kaplay`) evolved from a drop-in Kaboom.js successor (`v3001`) into **`v4000`** (`4000.0.0-alpha.22` → `alpha.28` on Dec 8, 2026), introducing compile-time typed scenes (`kaplayTypes<Opt<{ scenes, strictScenes: true }>>()`), explicit `system()` phases (`SystemPhase.AfterFixedUpdate`), GJK narrowphase collision replacing SAT, prefabs with built-in serialization, lifetime-scoped event handlers (`app`/`scene`/`obj`), `Picture` framebuffer batching, `fakeMouse()` virtual cursors, and an automatic on-canvas blue crash screen ([KAPLAY v4000 Overview](https://kaplayjs.com/next/), [KAPLAY v4000 Alpha 22 Release](https://kaplayjs.com/blog/release-v4000-alpha-22/), [`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)). Contrasting KAPLAY `v4000`'s ergonomic upgrades with the **ROC Arcade Cartridge API** (`#28437`) shows which high-leverage developer-experience (DX) patterns ROC Arcade can adopt natively without inheriting JavaScript GC pauses or mutable-scene-graph nondeterminism.

## 2. History & Evolution (`Kaboom.js` → `KAPLAY v3001` → `v4000`)

1. **Kaboom.js Compatibility (`v3001`)**: Forked in mid-2024 as an MIT-licensed drop-in continuation of Replit's Kaboom.js, prioritizing instant jam ergonomics (`add([pos(), sprite(), area()])`) with untyped string scene names and SAT collision ([KAPLAY v4000 Overview](https://kaplayjs.com/next/)).
2. **Structural Refactor (`v4000` Alpha Line, 2025–Dec 2026)**: Rather than breaking `v3001` users, KAPLAY branched `v4000` to introduce an internal ECS, separate component IDs from tags (`obj.has("sprite")` vs. `obj.is(...)`), remove `make()` in favor of serializable **Prefabs**, switch default narrowphase collision from SAT to **GJK** (supporting `Circle` and `Ellipse` shapes), add **TypeScript Advanced Features (TAF)** (`KAPLAYCtxT` + `strictScenes: true`), split transform computation from rendering, and add `repack: false` pre-packed sprite atlases plus `loadShader()` link/compile error reporting ([KAPLAY v4000 Alpha 22](https://kaplayjs.com/blog/release-v4000-alpha-22/), [KAPLAY v4000 Overview](https://kaplayjs.com/next/)).

## 3. Architectural & API Comparison (`KAPLAY v4000` vs. ROC Arcade `#28437`)

| Architectural Dimension   | KAPLAY `v4000` (`alpha.22`–`alpha.28`)                                                                                                                                                               | ROC Arcade Cartridge API (`#28437`)                                               | Engineering Implication                                                                           |
| :------------------------ | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------ |
| **Scene Transitions**     | `kaplayTypes<Opt<{ scenes, strictScenes: true }>>()` checks `scene()`, `go()`, `onSceneLeave()`, `getSceneName()` at TS compile time ([Alpha 22](https://kaplayjs.com/blog/release-v4000-alpha-22/)) | Roc tagged union `Scene` state machine with exhaustive `when` matching by default | Roc gets strict scene safety for free without generic context wrappers (`KAPLAYCtxT`)             |
| **Loop & Determinism**    | `system(..., [SystemPhase.AfterFixedUpdate])` on single-threaded JS event loop ([CHANGELOG](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md))                                            | Pure fixed-timestep `step : State, Input -> State` host contract                  | Pure Roc transitions guarantee replay/rollback determinism; KAPLAY relies on developer discipline |
| **Event Lifetimes**       | Explicit lifetime prefixes (`app`, `scene`, `obj`) to auto-cancel handlers ([KAPLAY v4000](https://kaplayjs.com/next/))                                                                              | Declarative state-derived effects (no leaked imperative listener closures)        | Eliminates dangling scene-listener bugs structurally in Roc                                       |
| **Collision & Geometry**  | GJK default narrowphase (circles, ellipses, polygons) + `AreaCompOpt.isSensor` opt-in ([KAPLAY v4000](https://kaplayjs.com/next/))                                                                   | Fixed-point / integer AABB + circle/tile primitives in pure Roc packages          | Adopt `isSensor` / passive-collider separation so decorative tiles skip narrowphase               |
| **Asset Pipeline**        | `repack: false` pre-packed atlases, `spriteAtlasPadding: 2`, `Picture` framebuffer batching                                                                                                          | Pre-baked read-only cartridge asset table + atlas index                           | Mirror `repack: false` and static batch caching (`Picture`-style display lists)                   |
| **Input & Accessibility** | [`fakeMouse()`](https://v4000.kaplayjs.com/docs/api/ctx/fakeMouse/) virtual cursor for keyboard/gamepad UI parity                                                                                    | Shared ROC Arcade host input/cursor abstraction                                   | Directly adoptable for unified mouse, touch, and D-pad/stick menu navigation                      |
| **Crash Diagnostics**     | On-canvas blue crash screen catching object-creation faults + shader link error checks                                                                                                               | Structured host panic/trap overlay with last deterministic input seed             | Prevents silent blank-canvas hangs in web and Android shells                                      |

## 4. Mechanics, Trade-Offs & Failure Modes

### 4.1 Strengths & Bottlenecks of KAPLAY `v4000`

- **Ergonomic Velocity**: Composable arrays, built-in `RuleSystem`/`DecisionTree`/`StateMachine`, FABRIK/CCD inverse kinematics, and `fakeMouse()` compress prototype-to-playable time dramatically ([KAPLAY v4000 Alpha 22](https://kaplayjs.com/blog/release-v4000-alpha-22/), [`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)).
- **Alpha API Churn**: Across `v4000` alphas, KAPLAY shipped multiple breaking changes (removing `make()`, separating tags from component IDs, changing collision opt-in via `isSensor`, and replacing global `onClick()` with `onMousePress()`). Production projects must pin exact alpha versions or remain on `v3001` ([KAPLAY v4000 Overview](https://kaplayjs.com/next/)).
- **GC Spikes & Serialization Limits**: Even with `v4000`'s internal ECS and Prefab serialization, JavaScript heap allocations during intense bullet-hell or particle scenes trigger unpredictable GC pauses, and ambient JS closures prevent bit-exact rollback snapshots.

### 4.2 Cross-Platform, Wasm & Android Implications

- **Browser-First vs. Multi-Host**: KAPLAY targets browser WebGL/Canvas directly; shipping on Android/iOS requires WebView/Capacitor or PWA wrappers, inheriting mobile WebView memory overhead and touch-gesture quirks.
- **ROC Arcade Portability**: Compiling pure Roc cartridges to `wasm32` (web/`Launchpad`) and native ARM64/x86_64 (Android/desktop) avoids JS GC spikes and lets the host shell enforce uniform virtual-gamepad, `fakeMouse`-style cursor, and crash-overlay UX across all 298 arcade titles.

## 5. Epistemic Classification

- **Verified Facts**: KAPLAY `v4000` introduced `kaplayTypes` / `strictScenes: true`, `KAPLAYCtxT`, `loadShader()` link/compile error reporting, `spriteAtlasPadding: 2`, `RuleSystem`/`DecisionTree`/`StateMachine`, `Mat23` skew, texture uniforms, `fakeMouse()`, GJK default collision replacing SAT, `Circle`/`Ellipse` area shapes, `Picture` API, Prefabs & serialization (removing `make()`), lifetime scopes (`app`/`scene`/`obj`), and tag/component separation (`is()` vs `has()`) ([KAPLAY v4000 Overview](https://kaplayjs.com/next/), [KAPLAY v4000 Alpha 22](https://kaplayjs.com/blog/release-v4000-alpha-22/), [KAPLAY Docs `fakeMouse`](https://v4000.kaplayjs.com/docs/api/ctx/fakeMouse/)).
- **Vendor / Maintainer Claims**: KAPLAY's `v4000` FAQ asserts that `v4000` bug-count stability is "on a par with v3001" and performance is "already more optimized and performant" in object/area-heavy games, while remaining in alpha solely for API finalization ([KAPLAY v4000 Overview](https://kaplayjs.com/next/)).
- **Speculation / Forward Design**: Translating KAPLAY's `fakeMouse()` virtual cursor, `Picture`-style static draw-list caching, and on-canvas blue crash screen into the ROC Arcade host shell should yield comparable jam-level UX polish across all 298 cartridges while preserving Roc's deterministic fixed-step guarantees.

## 6. Concrete Relevance to `id`, Roc, Launchpad, Super, and Fleet

- **ROC Arcade (`#28437`) & Roc**: Standardize three host-level DX primitives inspired by KAPLAY `v4000`: (1) a shared virtual cursor (`fakeMouse` equivalent) binding mouse, touch, and gamepad D-pad/stick to UI hit-testing; (2) an on-canvas structured trap/panic overlay printing cartridge slug, tick counter, and RNG seed; and (3) a static display-list / `Picture` cache for tilemaps and HUD chrome.
- **`id` & `Launchpad`**: Enforce strict typed scene/route transitions and explicit lifetime scopes (`app`/`scene`/`obj`) in `Launchpad`'s browser shell so embedded arcade cartridges clean up audio, timers, and input listeners deterministically on unload.
- **`Super` & `Fleet`**: Use KAPLAY `v4000` only as an optional rapid-prototyping scratchpad for web/Discord Activity spikes, while keeping canonical 298-game catalog implementations on the deterministic Roc/Wasm host contract verified in `Fleet` CI.

## 7. Primary Citations

- [KAPLAY `v4000` Next Overview & FAQ](https://kaplayjs.com/next/)
- [KAPLAY `v4000` Alpha 22 Release Notes (`kaplayTypes`, `strictScenes`, AI, Shaders)](https://kaplayjs.com/blog/release-v4000-alpha-22/)
- [KAPLAY `v4000` API Docs — `fakeMouse()`](https://v4000.kaplayjs.com/docs/api/ctx/fakeMouse/)
- [`kaplayjs/kaplay` — GitHub Repository](https://github.com/kaplayjs/kaplay)
- [`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)

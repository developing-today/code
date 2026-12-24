# KAPLAY (`v3001` → `v4000.0.0-alpha.28`, 2024–Dec 2026): Kaboom.js Successor, Strict Typed Scenes, `system()` Phases, IK & WebGL 2D Architecture

- **Slug**: `kaplay-v3001-to-v4000-2025-2026`
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Batch**: `lane1-b047` (`research-library-lane1-b047-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`, `Refs #28437`
- **Related Catalog Items**:
  - [KAPLAY `v4000` Component Ergonomics & Strict Scenes vs. ROC Arcade Cartridge API](./kaplay-v4000-component-ergonomics-and-strict-scenes-vs-roc-arcade-cartridge-api-2026.md)
  - [FamiStudio (`4.4.x`–`4.5.5`, 2025–2026)](./famistudio-44-to-455-2025-2026-nes-chiptune-daw-sound-engine-dpcm-bank-switching-vgm-and-android-16kb-2026.md)

## 1. Executive Summary & Evolution (2024–Dec 2026)

**KAPLAY** (`kaplayjs/kaplay`) is the community-maintained, MIT-licensed TypeScript/JavaScript 2D game library forked as the direct successor to Replit's **Kaboom.js** in mid-2024 ([`kaplayjs/kaplay`](https://github.com/kaplayjs/kaplay), [KAPLAY Blog](https://kaplayjs.com/blog/)). Across 2025 and 2026, KAPLAY evolved rapidly along the **`v4000` alpha** line (`alpha.22` Oct 2025 → `alpha.26` Jan 20, 2026 → `alpha.27` May 15, 2026 → **`4000.0.0-alpha.28` on December 8, 2026**), transforming Kaboom's jam-friendly prototype API into a strongly typed, ECS-adjacent WebGL 2D engine with built-in AI, inverse kinematics, and custom loop phases ([`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)).

## 2. Architecture & `v4000` Technical Highlights

### 2.1 Composable Game Objects, `system()` Phases & TypeScript Advanced Features

- **Component Composition**: Entities are declared via compact component arrays (`add([pos(), sprite(), area(), body()])`) with scene-graph parenting (`obj.setParent()`), tag watchers (`onTag()`/`onUntag()`), and **Singleton Tags** (`v4000-alpha.28`).
- **Explicit Loop Phases (`system()` + `SystemPhase`)**: Developers can replace internal subsystems or register custom systems anchored to `SystemPhase.AfterFixedUpdate` and `SystemPhase.AfterUpdate` — bridging Kaboom's callback style toward deterministic ECS scheduling ([`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)).
- **TypeScript Advanced Features (TAF)**: `kaplayTypes<Opt<{ scenes: { ... }, strictScenes: true }>>()` enforces compile-time scene name and parameter checking across `scene()`, `go()`, `onSceneLeave()`, and `getSceneName()` — catching broken scene transitions at type-check time.

### 2.2 Rendering, Collision Broadphase & Asset Loading

- **WebGL 2D Pipeline**: Supports custom shaders with **multi-texture uniforms**, selectable sprite **blend modes**, `Mat23` skew transforms, a **`Picture` API** for caching static draw batches, `drawCanvas()`, `video()` playback, and per-character text shaders / sprite-atlas bitmap fonts.
- **Broadphase & Physics (`alpha.24`–`alpha.26`)**: Added new broadphase algorithms, circle and rotated-ellipse collision shapes, polygon helpers, restitution/friction, global spatial `retrieve()`, and a key performance breaking change (`AreaCompOpt.isSensor`): areas without `body()` or `isSensor: true` are no longer evaluated for collisions.
- **Build-Time Atlas Fast Path (`#1063`)**: `loadSprite()` / `loadSpriteAtlas()` gained `repack: false` so pre-packed build-time texture atlases skip runtime repacking overhead.

### 2.3 Built-In AI, Inverse Kinematics, Input & Tooling

- **Gameplay Primitives**: Ships `RuleSystem`, `DecisionTree`, and `StateMachine` for enemy AI, plus **FABRIK and CCD inverse kinematics** constraint components with bone angle limits (`v4000`) ([`kaplay/CHANGELOG.md`](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)).
- **Virtual Cursor & Debug UX**: `fakeMouse()` lets gamepads/keyboards drive `onClick` UI interactions seamlessly, and an automatic **blue crash screen** catches runtime errors during object creation directly on canvas.
- **Ecosystem**: Official KAPLAYground web IDE (Monaco-based), Colyseus multiplayer integration guide (Mar 2025), and community editors such as Kaplayer ([KAPLAY Blog](https://kaplayjs.com/blog/), [`kaboomjs` GitHub Topic](https://github.com/topics/kaboomjs)).

## 3. Trade-Offs & Failure Modes

1. **Prolonged `v4000` Alpha Churn**: Reaching `4000.0.0-alpha.28` across 2025–2026 means APIs still ship breaking changes (e.g., removing global `onClick(() => {})` in favor of `onMousePress()`, and `isSensor` collision eligibility changes). Production games must pin exact alpha tags or stay on `v3001`.
2. **JS GC & Single-Threaded Main Loop**: Like all pure JS/TS browser engines, heavy per-frame object allocation triggers garbage-collection frame-time spikes compared to Rust/Roc/Wasm linear-memory engines.
3. **Not a Native Desktop/Mobile Runtime**: Targets browser WebGL/Canvas (wrapping for Android/iOS requires WebView/Capacitor or PWA).

## 4. Concrete Relevance to `developing-today/code` & ROC Arcade (`#28437`)

- **Ergonomics Benchmark for ROC Arcade**: KAPLAY's `strictScenes` typed transition contracts, `SystemPhase` fixed-step hooks, `fakeMouse()` gamepad-to-UI unification, and on-canvas blue crash screen are standout DX patterns worth adapting directly into `doc/roc-arcade-program/` and `id`'s browser arcade shell.
- **Rapid Prototyping Companion**: For quick web/Discord Activity prototypes or game-jam spikes before porting core simulation logic to Roc/Rust, KAPLAY + TypeScript offers near-zero friction under MIT licensing.

## 5. Primary Citations

- [`kaplayjs/kaplay` GitHub Repository](https://github.com/kaplayjs/kaplay)
- [`kaplay/CHANGELOG.md` (`v4000-alpha.25`–`alpha.28`)](https://github.com/kaplayjs/kaplay/blob/master/CHANGELOG.md)
- [KAPLAY Blog (`v4000 Alpha 22`–`Alpha 28`, Dec 8, 2026)](https://kaplayjs.com/blog/)
- [GitHub `kaboomjs` / KAPLAY Ecosystem Topic](https://github.com/topics/kaboomjs)

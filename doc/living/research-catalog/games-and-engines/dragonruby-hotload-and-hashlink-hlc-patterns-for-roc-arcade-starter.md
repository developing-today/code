# DragonRuby Hot-Reload & HashLink `hl/c` Patterns for ROC Arcade

- **Slug**: `dragonruby-hotload-and-hashlink-hlc-patterns-for-roc-arcade-starter`
- **Category**: 2D Game Engines & Toolkits
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (promoted primary-source research article)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-06-27`
- **Parent Article**: [DragonRuby GTK & Heaps.io 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Fast inner-loop iteration and zero-compromise release performance are usually treated as opposing forces in game engine architecture. Two battle-tested 2D ecosystems show how to get both without duplicating game logic: **DragonRuby Game Toolkit (GTK)** pairs a single 60 FPS `tick(args)` entry point with an externalized, hot-reload-safe `args.state` tree so saving a file immediately updates gameplay math and rendering while preserving live game state ([DragonRuby Sample: Moving a Sprite](https://samples.dragonruby.org/samples/02_input_basics/01_moving_a_sprite/index.html), [Thomas Cannon — DragonRuby Engine Overview](https://thomascannon.me/dragon-ruby/engine-overview-2019-12-28)); **HashLink** (the Haxe VM powering **Heaps.io**) pairs fast-compile **`HL/JIT`** bytecode for daily development with **`HL/C`** native C ahead-of-time compilation for final releases while preserving identical runtime semantics ([HashLink Official Site](https://hashlink.haxe.org/), [Heaps.io HashLink Docs](https://heaps.io/documentation/hashlink.html)).

For the 298-game **ROC Arcade** program (`doc/roc-arcade-program/`), synthesizing these two patterns yields a clean platform contract: every cartridge exports a pure `init` + `tick : State, Input -> (State, List DrawCmd)` boundary, hot-swapping compiled Wasm/dynamic-library dev modules while keeping serialized `State` in host memory—backed by a minimal **versioned-record default-hydration rule** so adding a field to `State` mid-playtest never resets the level—and shipping AOT-compiled native and Wasm32 release bundles from a single CLI command.

## 2. Architecture, History & Evolution

### 2.1 DragonRuby GTK's Pure `tick` + Hot-Reload Loop

DragonRuby GTK (`v6.45` as of 2026, shipping across desktop and Emscripten/WebAssembly) centers every game around two minimalist hooks ([DragonRuby Sample: Moving a Sprite](https://samples.dragonruby.org/samples/02_input_basics/01_moving_a_sprite/index.html), [DragonRuby Sample: Managing Scenes](https://samples.dragonruby.org/samples/02_input_basics/07_managing_scenes/index.html)):

- **`boot(args)` and `tick(args)`**: The engine invokes `tick(args)` 60 times per second. All mutable simulation data lives inside `args.state` (an open hash initialized lazily via `||=` guards), inputs arrive read-only in `args.inputs`, and rendering is declarative via `args.outputs.sprites`, `labels`, and `solids`.
- **Save-triggered hot-reload**: Saving a `.rb` source file reloads the code in place without destroying `args.state`. Because fields use `args.state.player ||= { ... }`, newly added fields initialize seamlessly on the very next frame while existing coordinates, velocity, and score remain intact ([Thomas Cannon — DragonRuby Engine Overview](https://thomascannon.me/dragon-ruby/engine-overview-2019-12-28)).
- **Deferred scene transitions**: DragonRuby's canonical scene pattern captures `current_scene` at the start of `tick`, forbids mutating `args.state.current_scene` mid-tick, and applies `args.state.next_scene` only at the end of the frame—preventing half-updated state corruption during transitions or hot-reloads ([DragonRuby Sample: Managing Scenes](https://samples.dragonruby.org/samples/02_input_basics/07_managing_scenes/index.html)).

### 2.2 HashLink Dual Compilation (`HL/JIT` vs. `HL/C`)

HashLink (developed for Haxe 3.4+ and used in production titles like Shiro Games' _Northgard_ on Heaps.io) decouples **development build speed** from **release execution speed** ([HashLink Official Site](https://hashlink.haxe.org/), [Heaps.io HashLink Docs](https://heaps.io/documentation/hashlink.html), [Josh Tynjala — OpenFL HashLink/C Devlog](https://joshblog.net/2024/openfl-devlog-hashlink-c-compilation/)):

- **`HL/JIT` (Dev)**: `haxe -hl bin/game.hl -main Main` emits strictly typed bytecode executed by the `hl` JIT VM for fast incremental rebuilds.
- **`HL/C` (Release)**: Changing only the output extension (`haxe -hl bin/hlout/game.c -main Main`) emits portable C11 source compiled with `gcc -O3 -std=c11 -lhl` for desktop, mobile, and consoles—sharing the exact same runtime semantics and garbage collector (`mark-and-not-sweep`) as `HL/JIT`.
- **Measured real-world scale**: In the official _Northgard_ case study (~1,200 classes, ~11,000 methods, benchmarked on an Intel Q6600 @ 2.4 GHz), HashLink reported `18.2 s` full project recompilation, `5.8 s` partial recompilation, and `2.4 s` no-change recompilation using the Haxe compilation server, while cutting memory usage from `900 MB` (Adobe AIR) to `700 MB` ([HashLink Official Site](https://hashlink.haxe.org/)).

## 3. Mechanics, State-Schema Migration & ROC Arcade Design

### 3.1 Answering the Open Question: Minimum State-Schema Rule for Hot-Reload

Unlike Ruby's dynamic `args.state` hash, Roc uses **statically typed, unboxed records and tag unions**. If a developer adds a field (`dashCooldown : F32`) to `State` while a game is running, raw memory blitting of the old `State` struct into the new compiled module will corrupt memory or crash.

The **minimum state-schema migration rule** that makes Roc hot-reload safe at 60 FPS without heavy migration frameworks is **Field-Keyed Canonical Encoding + Default-Overlay Hydration**:

1. **Host-owned snapshot buffer**: Before swapping the reloaded cartridge module (`.so`/`.dylib` on desktop or `.wasm` instance on web), the ROC Arcade host asks the old module to serialize `State` into a self-describing field-keyed payload (JSON or CBOR map keyed by field name, with `schema_version` optional).
2. **Default-overlay hydration on load**: The new module computes `defaults = init(seed)` and runs `hydrate(defaults, old_payload)`:
   - **Added field**: Missing from `old_payload` → inherits its fresh value from `defaults` (exact static equivalent of Ruby's `||=`).
   - **Removed field**: Present in `old_payload` → silently ignored.
   - **Compatible type change / unchanged field**: Decoded directly into the new `State`.
   - **Incompatible type change** (e.g., `score : U32` → `score : { points : U32, combo : U32 }`): Falls back to `defaults.<field>` and emits a non-fatal HUD toast warning (`"Hot-reload: reset field 'score' to default"`) instead of crashing or resetting the entire level.
3. **Frame-boundary swap**: Mirroring DragonRuby's deferred scene transition, the host performs the serialize → swap → hydrate cycle strictly **between** fixed `tick` frames (never mid-tick).

### 3.2 Dev / Release Dual-Target Matrix for ROC Arcade

| Build Profile                    | Artifact & Loader                                                                                    | Iteration Loop                                   | Performance & Size                                                         | Target Use                                       |
| -------------------------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------ | -------------------------------------------------------------------------- | ------------------------------------------------ |
| **`roc-arcade dev`**             | Fast-compile Roc dev backend (dynamic library on desktop, unoptimized `.wasm` on web) + host watcher | Sub-second rebuild + field-keyed state hydration | Slightly larger binary, debug assertions + localhost OpenAPI debug enabled | Local gameplay tuning, coding-agent playtesting  |
| **`roc-arcade build --release`** | AOT native (`--optimize`, stripped) & `wasm32` (`wasm-opt -Oz`, content-hashed)                      | Single CLI command, zero code changes            | Maximum FPS, minimal binary size, debug hooks stripped                     | `Launchpad` web hosting, desktop/Android release |

## 4. Trade-Offs, Failure Modes & Performance Considerations

- **Serialization cost on reload only**: Because field-keyed JSON/CBOR serialization runs _only_ when a file save triggers a hot-reload (not on every 60 FPS frame), runtime frame pacing stays at full native/Wasm speed with zero GC pauses.
- **Closure / function-pointer state hazard**: Just as DragonRuby warns against storing stale closures across reloads, Roc `State` must remain **pure data** (records, lists, tag unions—no closures or opaque host pointers). Any host resources (textures, audio buffers) are referenced by stable string/integer asset IDs.
- **Dev/Release semantic drift**: HashLink's biggest advantage is that `HL/JIT` and `HL/C` share identical runtime semantics. ROC Arcade must enforce the same invariant: `roc-arcade dev` and `roc-arcade build --release` must execute the exact same fixed-timestep (`1/60 s`) deterministic math and input-replay suite in CI so a bug never appears only in release builds.
- **Cross-platform / Wasm / Android implications**:
  - **Wasm/Browser**: Hot-reload swaps the WebAssembly `Instance` inside the existing `<canvas>` host page while preserving the serialized `State` buffer in JS memory—giving web developers the exact DragonRuby save-and-see loop without refreshing the browser tab.
  - **Android**: Release builds compile AOT to native ARM64 (or embedded Wasm) with the hot-reload watcher and serializer compiled out completely.

## 5. Evidence Classification

- **Verified Facts**:
  - DragonRuby GTK runs a 60 FPS `tick(args)` loop with an open `args.state` hash initialized via `||=`, hot-reloads code on file save while preserving `args.state`, and uses deferred `args.state.next_scene` transitions to avoid mid-tick scene mutation ([DragonRuby Sample: Moving a Sprite](https://samples.dragonruby.org/samples/02_input_basics/01_moving_a_sprite/index.html), [DragonRuby Sample: Managing Scenes](https://samples.dragonruby.org/samples/02_input_basics/07_managing_scenes/index.html), [Thomas Cannon — DragonRuby Engine Overview](https://thomascannon.me/dragon-ruby/engine-overview-2019-12-28)).
  - HashLink supports dual compilation from identical Haxe source to `HL/JIT` bytecode (`-hl bin/game.hl`) and `HL/C` C11 source (`-hl bin/hlout/game.c` compiled with `gcc -O3 -std=c11 -lhl`) sharing the same runtime and semantics ([HashLink Official Site](https://hashlink.haxe.org/), [Heaps.io HashLink Docs](https://heaps.io/documentation/hashlink.html), [Josh Tynjala — OpenFL HashLink/C Devlog](https://joshblog.net/2024/openfl-devlog-hashlink-c-compilation/)).
- **Vendor / Upstream Claims**:
  - HashLink's official _Northgard_ case study (~1,200 classes, ~11,000 methods on Intel Q6600 @ 2.4 GHz) reports `18.2 s` full recompile, `5.8 s` partial recompile, `2.4 s` no-change recompile with the compilation server, and a memory reduction from `900 MB` to `700 MB` ([HashLink Official Site](https://hashlink.haxe.org/)).
- **Speculation / Open Engineering Questions**:
  - Exact end-to-end hot-reload latency (Roc incremental compile + Wasm instantiation + JSON/CBOR state hydration) on a representative ROC Arcade game has not yet been measured.
  - Whether Roc's compiler can auto-derive field-keyed default-overlay decoders for `State` or whether a small codegen helper in `roc-arcade` CLI should generate them remains to be prototyped.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`Roc` / ROC Arcade (`doc/roc-arcade-program/`)**: Combines DragonRuby's 60 FPS hot-reload ergonomics with HashLink's single-CLI dev/release split across all 298 arcade games, cutting iteration time for both human developers and automated coding agents.
- **`Launchpad`**: Consumes the stripped, content-hashed `wasm32` release bundles from `roc-arcade build --release` while keeping dev hot-reload watchers completely out of production bundles.
- **`Super` & `id`**: The same pure-data `State` + default-overlay hydration pattern applies directly to live UI/plugin hot-reloading in `Super` and `id` local development shells.
- **`Fleet`**: CI runners can execute deterministic input-replay tests against both the dev and release build targets to verify zero semantic drift before publishing cartridges.

## 7. Primary Citations & Cross-Links

- [DragonRuby Sample: Moving a Sprite (`boot` / `tick` / `args.state`)](https://samples.dragonruby.org/samples/02_input_basics/01_moving_a_sprite/index.html)
- [DragonRuby Sample: Managing Scenes (Deferred `next_scene`)](https://samples.dragonruby.org/samples/02_input_basics/07_managing_scenes/index.html)
- [DragonRuby Game Engine Overview — Thomas Cannon](https://thomascannon.me/dragon-ruby/engine-overview-2019-12-28)
- [HashLink — Haxe Virtual Machine (Dual Compilation & _Northgard_ Case Study)](https://hashlink.haxe.org/)
- [HashLink Documentation — Heaps.io](https://heaps.io/documentation/hashlink.html)
- [OpenFL Devlog: HashLink/C Compilation — Josh Tynjala](https://joshblog.net/2024/openfl-devlog-hashlink-c-compilation/)
- Parent catalog entry: [DragonRuby GTK & Heaps.io 2D Arcade Engines (2026)](./dragonruby-gtk-and-heaps-io-2d-arcade-engines-2026.md)

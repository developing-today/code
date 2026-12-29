# LÖVR `0.18.0`–`0.19.1` (2025–2026): MIT C11/Vulkan/OpenXR 3D & XR Engine, Jolt Physics, Experimental Luau Value Types, `lovr.task`, Hardware Raytracing, Steam Audio, and Wasm/Mobile Gaps vs. LÖVE 12 and Godot XR for ROC Arcade

- **Catalog Lane**: `games-and-engines` (Research Library Lane 1)
- **Last Verified**: 2026-12-27
- **License**: MIT (`bjornbytes/lovr`)
- **Latest Upstream Release**: `v0.19.1` (November 10, 2026; following `v0.19.0` "Forbidden Jorts" on June 7, 2026 and `v0.18.0` "Dream Eater" on February 14, 2025)
- **Primary Sources**:
  - [LÖVR GitHub Releases (`v0.12.0` – `v0.19.1`)](https://github.com/bjornbytes/lovr/releases)
  - [LÖVR `lovr.conf` Official Documentation (`v0.19.0`)](https://lovr.org/docs/lovr.conf)
  - [LÖVR Luau Experimental Guide](https://lovr.org/docs/Luau)
  - [LÖVR `lovr.task` Cooperative Scheduler Reference](https://lovr.org/docs/lovr.task)
  - [LÖVR `vector` Module Reference](https://lovr.org/docs/vector)
  - [LÖVR FAQ (AR/XR, Desktop, Mobile, LÖVE Relationship)](https://lovr.org/docs/FAQ)
  - [LÖVR Compiling Guide (Windows/macOS/Linux/Android)](https://lovr.org/docs/Compiling)
  - [LÖVR Plugins & Android APK Packaging Guide](https://lovr.org/docs/Plugins)
  - [LÖVR Distribution Guide](https://lovr.org/docs/Distribution)
  - [NixOS Unstable Release Notes (`lovr` package addition)](https://nixos.org/manual/nixpkgs/unstable/release-notes)
  - [ALT Linux `lovr-0.19.1-alt2` Jolt 5.7 Rebuild Log](https://altlinux.pkgs.org/sisyphus/classic-aarch64/lovr-0.19.1-alt2.aarch64.rpm.html)
- **Related Catalog Notes**:
  - [LÖVE 12.0 Milestone (2025–2026): Vulkan/Metal, Compute Shaders, Nightly Commercial Use, and HiDPI/Mobile Gaps](./love-12-0-milestone-2025-2026-vulkan-metal-compute-shaders-nightly-commercial-use-and-hidpi-mobile-gaps-2026.md)
  - [Jolt Physics v5.3 to v5.7 (2025–2026): C++17 Multicore, Cross-Platform Determinism, Soft Bodies, Wasm, and `joltc` Bindings](./jolt-physics-v53-to-v57-2025-2026-cpp17-multicore-cross-platform-determinism-soft-bodies-wasm-and-joltc-zig-rust-bindings-vs-rapier-and-box3d-for-roc-arcade-2026.md)
  - [Godot 4.6–4.7 Vulkan Mobile and Android XR Reference Shell](./godot-46-47-vulkan-mobile-and-android-xr-reference-shell.md)
  - [Three.js r171 to r188 (2025–2026): `WebGPURenderer`, TSL, WebXR, Clustered Lighting, and Gaussian Splats](./threejs-r171-to-r188-2025-2026-webgpurenderer-tsl-renderpipeline-webxr-clustered-lighting-gaussian-splats-and-vs-babylonjs-playcanvas-wgpu-for-roc-arcade-2026.md)
  - [Firewheel 0.15 and `bevy_seedling` (2025–2026): Real-Time Safe Rust Audio Graph, CPAL/WebAudio Wasm, and Sample-Accurate Scheduling](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md)
  - [`wgpu` and `naga` (2025–2026): Pure Rust WebGPU/Vulkan/Metal/DX12, MSRV 1.87, and WGSL/SPIR-V Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)

---

## 1. Executive Summary

**LÖVR** (`v0.19.1`, November 10, 2026) is an MIT-licensed, C11-core 3D and XR game framework heavily inspired by LÖVE's Lua API (sharing zero code with LÖVE). Across **`v0.18.0` (Feb 2025)** and **`v0.19.0`–`v0.19.1` (June–Nov 2026)**, LÖVR consolidated one of the leanest native 3D/XR stacks in the open-source ecosystem: a **3.22 MB Win64 zip**, **4.63 MB Linux `x86_64` AppImage**, **3.6 MB Android XR APK**, and **8.12 MB macOS `.app` bundle** (with MoltenVK) that packs **Vulkan 1.1+**, **OpenXR**, **Jolt Physics (`joltc`)**, **always-on Steam Audio (`AudioMesh` + ambisonics + custom HRTF)**, **hardware raytracing (`Raytracer`)**, **cooperative async coroutines (`lovr.task`)**, and **experimental Luau compilation (`-DLOVR_USE_LUAU=ON`)** with garbage-free native `vector` and 16-bit signed-normalized `quaternion` value types.

For **ROC Arcade Catalog (#28437)** and Drew's XR/smart-glasses prototyping, LÖVR is a standout **native OpenXR/Vulkan reference architecture**—especially its `Pass`-centric command recording, zero-boilerplate `--watch` hot-reload, tiny fused-zip cartridge packaging, and `lovr.task` async asset loading. However, two structural boundaries disqualify LÖVR as a primary universal host for ROC Arcade cartridges:

1. **No WebAssembly / WebXR target**: LÖVR dropped OpenGL, WebGL, WebXR, and Emscripten WebAssembly in `v0.16.0` (Oct 2022) when pivoting to pure Vulkan 1.1; as of `v0.19.1`, no WebGPU/Wasm backend has returned.
2. **No flatscreen Android phone support**: Official Android builds target OpenXR headsets (Quest, Pico, Vive Focus, Magic Leap 2 `x86_64`), not flatscreen Android phones, and official plugin packaging docs still reference 4 KB `zipalign -f -p 4` rather than Android 15+/16's 16 KB page alignment.

---

## 2. Release Evolution Matrix (`v0.16.0` – `v0.19.1`)

| Release                                       | Date                        | Headline Architectural Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Trade-Offs / Breaking Shifts                                                                                                                                                                             |
| :-------------------------------------------- | :-------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v0.16.0`** ("Toad Rage")                   | Oct 15, 2022                | Pure **Vulkan 1.1** renderer (`Pass`, `Buffer`, SPIR-V/GLSL 4.60, reversed-Z infinite far plane, KTX2/ASTC/BC4–BC7, compute skeletal animation); **OpenXR** becomes default headset driver.                                                                                                                                                                                                                                                                                                | **Removed OpenGL, WebGL, WebXR, and WebAssembly build** (plus legacy OpenVR/Oculus/VrApi/Pico drivers).                                                                                                  |
| **`v0.17.0` / `v0.17.1`** ("Tritium Gourmet") | Oct 14, 2023 / Mar 12, 2024 | Bundled `enet` and `http` plugins; OpenXR passthrough (`get/setPassthrough`), multi-headset Android APK (Quest/Pico/Vive Focus/Magic Leap 2), `JNI_OnLoad` hook for Android plugins, GPU timing (`beginTally`/`finishTally`), RenderDoc shader debug stepping, `Pass:setViewCull`, `TerrainShape`.                                                                                                                                                                                         | Quest v62+ and Android 12+ POSIX file permission fixes landed in `v0.17.1`.                                                                                                                              |
| **`v0.18.0`** ("Dream Eater")                 | Feb 14, 2025                | Major **Jolt Physics** expansion (`World:interpolate`, `shapecast`, `overlapShape`, `ConvexShape`, `WeldJoint`, `ConeJoint`, CCD, 31 tags, `MeshShape` from `ModelData`); OpenXR **`Layer`** compositor API + **foveated rendering** (`get/setFoveation`) + stylus / Logitech MX Ink; **`--watch`** hot-reload (`lovr.filechanged`); BMFont; Lua 5.4 to-be-closed objects; `t.thread.workers` pool; fused zip nogame screen.                                                               | Dropped legacy `World:overlaps`/`getContacts` in favor of `World:setCallbacks`; `Pass:setViewport`/`Scissor` became per-draw state.                                                                      |
| **`v0.19.0`** ("Forbidden Jorts")             | June 7, 2026                | **Experimental Luau VM** (`-DLOVR_USE_LUAU=ON`) with native `vector` + custom `quaternion` value types; **`lovr.task`** coroutine scheduler + async asset/shader/readback APIs; **Vulkan hardware `Raytracer`**; experimental **HDR** (`t.graphics.hdr`, PQ/Rec.2020 helpers); **Steam Audio always-on** (`AudioMesh`, ambisonics, `setHRTF`, atomic `lovr.audio.update`); OpenXR `"foveated quad"`/`"mono"` displays, `body` full-body skeleton, `t.headset.extensions`, `lovr.simulate`. | Removed userdata vector types across all Lua VMs (replaced by `vector`/`quaternion` modules & tables); removed `lovr.audio.getSpatializer` and `Model:getData`; Luau C API breaks non-builtin C plugins. |
| **`v0.19.1`**                                 | Nov 10, 2026                | 26+ targeted stability fixes: audio thread race condition, shared-MP3 distortion, `Pass:drawPart` view culling, async hang when `t.thread.workers == 0`, graphics-from-threads crash, mounted zip missing-file bug, `MeshShape`/`ConvexShape` leaks, non-zero exit status preservation.                                                                                                                                                                                                    | Official binaries: `3.22 MB` Win64 zip, `4.63 MB` Linux AppImage, `3.6 MB` Android APK zip, `8.12 MB` macOS `.app.zip`.                                                                                  |

---

## 3. Architecture & Subsystem Deep Dive

### 3.1 Single-Binary Footprint, Fused Cartridges & `--watch` Hot-Reload

LÖVR distributes a self-contained C11 binary (`lovr`) that executes any folder containing `main.lua` (and optional `conf.lua`) or a `.lovr` zip archive fused to the binary. Since `v0.18.0`, `--watch` (`lovr.filesystem.watch` + `lovr.filechanged`) watches the project directory (including `/sdcard/Android/data/org.lovr.app/files` on Quest via `adb push --sync`) and restarts on save. NixOS unstable added a first-class `lovr` package in `nixpkgs` (tracking `0.18.0` → `0.19.0`), making reproducible Linux desktop/OpenXR (Monado or SteamVR) builds straightforward.

### 3.2 Rendering: Pure Vulkan 1.1 `Pass` Model, Hardware Raytracing & HDR

- **Unified `Pass` abstraction**: Since `v0.17.0`–`v0.18.0`, every `Pass` records both compute dispatches and draw calls (computes run before draws), with per-draw viewport/scissor state, reversed-Z infinite far plane by default, and automatic stereo/multiview rendering (up to 6 views) for OpenXR.
- **Hardware Raytracing (`v0.19.0`)**: Exposes `Raytracer` (`lovr.graphics.newRaytracer`, `Mesh:buildRaytracer`, `Model:buildRaytracer`) gated by the `raytracing` `GraphicsFeature`, enabling raytraced ambient occlusion and shadows inside a sub-5 MB framework.
- **HDR (`v0.19.0`)**: `t.graphics.hdr` (marked "super experimental" in `lovr.conf`) pairs with built-in `pqToLinear`, `linearToPQ`, `sRGBToRec2020`, and `rec2020ToSRGB` shader helpers.
- **Platform GPU floor**: Requires **Vulkan 1.1** everywhere (macOS uses **MoltenVK**, which must be bundled into `.app` builds). This rules out HoloLens (no Vulkan) and Apple Vision Pro (no OpenXR or Vulkan).

### 3.3 Experimental Luau VM (`-DLOVR_USE_LUAU=ON`) & Sandboxing Trade-Offs

`v0.19.0` lets builders swap LuaJIT/PUC Lua for a **LÖVR fork of Luau**:

- **Value-type math**: Uses Luau's built-in garbage-free `vector` type plus a custom VM-native **`quaternion`** value type stored in **16-bit signed normalized integers** (trading float32 precision for zero heap allocation and compact stack slots).
- **Sandboxed stdlib**: Omits `io` and strips dangerous `os`/`debug` functions—closely echoing the untrusted-cartridge sandboxing discipline needed for web/arcade hosts.
- **Compatibility caveats**: Requires recompiling LÖVR; Luau's C API is incompatible with standard Lua C plugins (only built-in `enet` and `http` plugins are ported so far); `luau-lsp` works only with the **V1 type solver** (the newer V2 solver currently fails on LÖVR's generated type definitions).

### 3.4 `lovr.task` Cooperative Async & Thread Pool (`v0.19.0`)

Instead of forcing users to juggle manual OS threads and `Channel` messages for asset streaming, `v0.19.0` introduces **`lovr.task`** (cooperative Lua coroutines backed by `t.thread.workers`, defaulting to `-1` = `cores - 1`). Heavy constructors (`newTexture`, `newModel`, `newSound`, `newSource`, `newShader`, `Buffer:getData`, `Texture:getPixels`, `lovr.headset.newModel`) yield seamlessly inside a task while `lovr.draw` keeps hitting 90–120 Hz OpenXR frame deadlines. (Note: `v0.19.1` fixed a hang when `t.thread.workers == 0`.)

### 3.5 Physics (`joltc` / Jolt Physics) & Always-On Steam Audio

- **Jolt Physics**: LÖVR wraps Jolt via `joltc`, exposing continuous collision detection, `World:interpolate`, `shapecast`/`overlapShape`, 31 collision tags, and non-uniform scaling on `ConvexShape`/`MeshShape` (`v0.19.0`). Downstream Linux packagers (e.g., ALT Linux `lovr-0.19.1-alt2`) have already ported `joltc` to **Jolt Physics 5.7** (`libJolt.so.5.7`), noting upstream Jolt API churn (`PhysicsSettings::mDeterministicSimulation` removal and `JobSystem::CreateJobs` changes)—a real maintenance signal if ROC Arcade binds `joltc` directly.
- **Steam Audio (`v0.19.0`)**: Always active as the spatializer (`lovr.audio.getSpatializer` removed), adding **`AudioMesh`** geometry occlusion/reverb, ambisonic playback, custom HRTFs (`lovr.audio.setHRTF`), `AudioStream` ring buffers, and atomic `lovr.audio.update`. Default `lovr.conf` configures convolution reverb (`4096` rays, `4` bounces, `2s` duration, `0.1s` update rate)—powerful for 3D/XR acoustics, but heavier than a deterministic 2D arcade mixer like [Firewheel 0.15](./firewheel-015-and-bevy-seedling-2025-2026-realtime-safe-rust-audio-graph-cpal-webaudio-wasm-sample-accurate-scheduling-and-vs-kira-miniaudio-and-sdl3-mixer-for-roc-arcade-2026.md).

---

## 4. Comparison: LÖVR `0.19.1` vs. LÖVE `12.0` vs. Godot `4.6–4.7` XR vs. Three.js `r188`

| Dimension                  | LÖVR `0.19.1` (MIT)                             | LÖVE `12.0` Nightly (zlib)            | Godot `4.6–4.7` XR (MIT)                        | Three.js `r188` (MIT)                  |
| :------------------------- | :---------------------------------------------- | :------------------------------------ | :---------------------------------------------- | :------------------------------------- |
| **Core Focus**             | Minimalist 3D & OpenXR native framework         | 2D native framework (Vulkan/Metal/GL) | Full 2D/3D/XR editor + runtime                  | Browser-first 3D/WebXR library         |
| **Binary / Payload Size**  | `3.2–4.6 MB` native (`3.6 MB` Quest APK)        | ~`10–15 MB` native                    | `30–60+ MB` APK/export                          | ~`150–250 KB` gzipped JS               |
| **Graphics Backend**       | Vulkan 1.1 only (+ MoltenVK on macOS)           | Vulkan / Metal / OpenGL               | Vulkan Mobile / Forward+ / GLES3                | WebGPU (`WebGPURenderer`) + WebGL2     |
| **WebAssembly / WebXR**    | **None** (removed in `v0.16.0`)                 | Community/Emscripten WebGL only       | Wasm SIMD (heavy; WebXR limited)                | **First-class** WebXR + WebGPU         |
| **Android Support**        | **OpenXR headsets only** (no flatscreen phones) | Flatscreen Android (HiDPI gaps)       | Flatscreen Android + Android XR (16 KB aligned) | Mobile browsers (WebGL2/WebGPU)        |
| **Scripting & Sandboxing** | LuaJIT / Lua 5.4 / **experimental Luau**        | LuaJIT                                | GDScript / C# / GDExtension                     | TypeScript / JavaScript                |
| **Physics & Audio**        | Jolt (`joltc`) + Steam Audio (convolution)      | Box2D 2D + OpenAL                     | Jolt 3D + Godot Audio                           | External (Rapier/Jolt Wasm) + WebAudio |

---

## 5. Failure Modes & Operational Risks

1. **No Browser/Wasm Cartridge Path**: Without a WebGPU backend, LÖVR projects cannot run inside `launchpad` or browser-hosted ROC Arcade catalogs—requiring either native installs or OpenXR APK sideloading.
2. **Flatscreen Mobile Exclusion & 16 KB Alignment Lag**: Official FAQ explicitly states flatscreen mobile phones are unsupported, and plugin APK instructions still document `zipalign -f -p 4` (4 KB alignment). Shipping a Google Play Android XR binary with native plugins will require updating APK packaging to 16 KB page alignment.
3. **Luau Fork & Plugin ABI Split**: Compiling with `-DLOVR_USE_LUAU=ON` unlocks safer sandboxing and garbage-free `vector`/`quaternion` math, but forks Luau's VM and breaks third-party Lua C plugins.
4. **Upstream `joltc` / Jolt 5.7 Drift**: System-library Linux packaging (like Nix/ALT Linux) faces API breaks as Jolt 5.7 evolves faster than bundled `joltc` wrappers.

---

## 6. Actionable Relevance to `developing-today/code` & ROC Arcade (#28437)

1. **Adopt LÖVR `0.19.1` for Rapid OpenXR / Smart-Glasses Prototyping (`id` / XR experiments)**:
   - On Linux with **Monado** or on Quest/Android XR headsets, LÖVR's `3.6 MB` APK + `adb push --sync` + `--watch` loop delivers sub-second iteration without Godot's export-template overhead.
   - Its `t.headset.overlay` (OpenXR overlay with numeric sort order) and `Layer:setOrigin` APIs are directly relevant to lightweight HUD/smart-glasses experiments.
2. **Borrow Three Host-ABI Patterns for ROC Arcade (`doc/roc-arcade-program/`)**:
   - **Unified `Pass` recording + `lovr.task` async asset loading**: Keep the cartridge render loop non-blocking while background workers decode textures/audio/models.
   - **Fused `.lovr` zip cartridge + `--watch` hot-reload**: Mirror LÖVR's zero-config folder-or-zip cartridge contract and file-watcher auto-restart in our `wgpu`/SDL3 ROC Arcade host.
   - **Luau's stripped stdlib + value-type `vector`/`quaternion`**: Reinforces keeping math primitives allocation-free across the Roc-to-host ABI boundary and denying ambient filesystem/`io` access by default.
3. **Do Not Use LÖVR as the Core ROC Arcade Runtime**:
   - Because ROC Arcade requires **WebAssembly + flatscreen Android + desktop** parity, stay on **Rust `wgpu`/SDL3** (or **Godot 4.6–4.7** for full Android XR + flatscreen mobile reference shells) and **Three.js `r188`** for browser WebXR.

# Rive (`2.54`–`2.58`, AnimaScript/Wasm & Rive Renderer) vs. `dotlottie-rs` (`0.1.61`) & `ThorVG` (`1.0`–`1.1.4`): Interactive Vector Runtimes for ROC Arcade & `Launchpad` (2026)

- **Status**: `r2` (Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [aseprite-1318-to-13187-dio-decoder-hardening-pot-atlas-cli-and-lua-api-v42-2026.md](./aseprite-1318-to-13187-dio-decoder-hardening-pot-atlas-cli-and-lua-api-v42-2026.md)
  - [ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026.md](./ruffle-rust-wasm-flash-preservation-runtime-2026-stable-releases-avm2-82pct-api-ruffle-scanner-and-tracy-profiling-2026.md)
  - [wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
  - [defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md](./defold-112-2026-106mb-wasm-html5-builds-webgpu-backend-engine-throttling-font-collections-and-mdns-debugging-2026.md)
  - [egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md](./egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md)
  - [phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md](./phaser-v40-caladan-to-v421-giedi-2026-beam-webgl-rendernodes-unified-filters-and-tauri-packaging-vs-excalibur-littlejs-2026.md)

## 1. Architecture & 2025–2026 Evolution

Interactive vector animation has converged around two distinct runtime ecosystems in 2026—both shipping **MIT-licensed runtimes** while diverging sharply on authoring openness, scripting, and GPU rendering:

- **Rive (`rive-wasm` `2.54`–`2.58`, Editor `0.9.952`–`0.9.1224`, CLI `1.15.0`, Dec 2026)**:
  - **AnimaScript (Wasm) Replacing Luau**: In December 2026 (`Editor 0.9.952`), Rive brought **AnimaScript**—TypeScript syntax compiled to **WebAssembly** in a few hundred milliseconds—into the editor alongside `rive port` CLI conversion from Luau ([Rive Release Notes, Dec 2026](https://releasebot.io/updates/rive), [Rive Blog, Feb 2026](https://rive.app/blog/adobe-animate-alternative-rive-is-what-flash-should-have-become)). Rive reports AnimaScript runs **up to 10x faster than Luau** (~8.7x faster on mesh decoding in vendor benchmarks) while shrinking the web runtime footprint.
  - **Rive Renderer & Data Binding**: Uses a custom open-source GPU vector renderer (WebGPU / WebGL2 / Metal / Vulkan) with **Vector Feathering** (soft glows/shadows without multi-pass blur overhead), bones/mesh deformation, N-slicing, responsive layouts, and cross-runtime **Data Binding** ([Rive vs. Lottie](https://rive.app/blog/rive-as-a-lottie-alternative), [rive-wasm CHANGELOG](https://github.com/rive-app/rive-wasm/blob/master/CHANGELOG.md)). Late-2026 releases (`2.54`–`2.58`) added storage textures for AnimaScript on Metal/WebGPU, 13% faster Metal / 28% faster WebGPU 3D-texture sampling, `TransitionChild.artboard` scripted transitions, `bounds()`/`worldBounds()`, per-ABI Android compiled scripts (`#16706`), and `Rive Realm` publishing via Editor/CLI.
  - **Compact Binary Format (`.riv`)**: Rive reports `.riv` binaries are typically **10–15x smaller than equivalent Lottie JSON** and 50x+ smaller than video ([Rive Blog](https://rive.app/blog/adobe-animate-alternative-rive-is-what-flash-should-have-become)).
- **`dotLottie` (`dotlottie-rs` `0.1.61`, Nov 27, 2026) & `ThorVG` (`1.0` Jan 31, 2026 -> `1.1.4`)**:
  - **`dotlottie-rs` `0.1.61` (MIT, Rust MSRV 1.89)**: Published directly to `crates.io` on every release, bundling **ThorVG** (`tvg-cpu` default with PNG/JPEG/WebP/TTF/expressions/threads + opt-in `tvg-gif`) and `rodio 0.23` audio ([dotlottie-rs Releases](https://github.com/LottieFiles/dotlottie-rs/releases)). Reached full C API (`cbindgen`) and Wasm (`wasm-bindgen 0.2.130`) parity for **state machines** (`dotlottie_state_machine_override_current_state`, `reset_input`, `get_inputs_count/name/type`) and **typed Bezier path slots** (`dotlottie_set_bezier_path_slot`), powering `dotlottie-web` (`0.81.0`, Oct 2026) ([Open-Source Rive Alternatives](https://www.femaleswitch.com/directories/tpost/open-source-rive-alternatives)).
  - **`ThorVG` `1.0` (Jan 31, 2026) -> `1.1.4` (MIT, C++)**: Ground-up v1.0 rebuild with **partial rendering** (dirty-region updates), **CPU + WebGPU + Vulkan** backends, W3C Compositing & Blending alignment, manual text line-breaking / character spacing / outlines, quality-vs-performance effect knobs for CPU-limited devices, and a cleaner C-compatible API ([ThorVG v1.0 Release](https://www.thorvg.org/post/thorvg-v1-0-a-new-generation-released), [Homebrew `thorvg 1.1.4`](https://formulae.brew.sh/formula/)).

## 2. Design Trade-Offs & Failure Modes

- **Proprietary Authoring Boundary (The "Half-Open" Trap)**:
  - Although Rive's runtimes are **MIT-licensed**, the **Rive Editor and Rive CLI are proprietary**, and free-tier exports embed a **Rive splash screen** until upgraded ([Open-Source Rive Alternatives](https://www.femaleswitch.com/directories/tpost/open-source-rive-alternatives)). Similarly, `.lottie` + `dotlottie-rs` + `ThorVG` are fully MIT open source, yet the smoothest state-machine editor (**Lottie Creator**) is a LottieFiles SaaS product.
- **Mobile GPU & High-DPI Fill-Rate Traps**:
  - Rive's December 2026 mobile guidance explicitly warns that **3x pixel-density phones shade 9x the pixels** unless scripts dynamically lower render quality when frame times climb. Late-2026 runtime fixes also surfaced real Android GPU driver hazards—including **Adreno 710/722 Vulkan blend-mode black frames** and **Mali GPU anti-aliasing** requiring 4x AA overrides (`2.58.0`) ([Rive Release Notes](https://releasebot.io/updates/rive)).
- **Buffer & Slot Safety in Native/C-ABI Bindings**:
  - `dotlottie-rs` `0.1.61` fixed crashes and permanent render stalls caused by undersized/overflowing software-target buffers (`set_sw_target` / `NULL` checks) and missing slot/theme IDs (which previously broke every subsequent frame) ([dotlottie-rs Releases](https://github.com/LottieFiles/dotlottie-rs/releases)).

## 3. Comparison: Rive (`2.58`) vs. `dotlottie-rs` (`0.1.61`) + `ThorVG` (`1.0`–`1.1.4`)

| Dimension                      | Rive (`2.54`–`2.58` + AnimaScript)                                                 | `dotlottie-rs` (`0.1.61`) + `ThorVG` (`1.0`–`1.1.4`)                                                      |
| :----------------------------- | :--------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- |
| **Runtime License**            | MIT (web, iOS, Android, C++, Defold, Unity, Unreal, Flutter)                       | MIT (Rust core on `crates.io`, C ABI, Wasm, Swift/Kotlin/Web)                                             |
| **Editor / Format Openness**   | Proprietary Editor & CLI; free exports include splash screen                       | Open `.lottie` container + open `ThorVG` SVG/Lottie; best state-machine GUI is SaaS (Lottie Creator)      |
| **Scripting & State Machines** | Full state machines + Data Binding + **AnimaScript (TS -> Wasm)** & Luau           | Declarative state machines + typed Bezier/color/text slots + themes (no general-purpose embedded Wasm VM) |
| **Rendering Backends**         | Custom GPU Rive Renderer (WebGPU/WebGL2/Metal/Vulkan) + Vector Feathering          | `ThorVG` 1.0+ CPU (partial rendering) + WebGPU/Vulkan backends                                            |
| **Rust / Nix Ergonomics**      | Primarily C++ / JS / mobile bindings (no first-class pure-Rust `crates.io` player) | First-class Rust crate (`dotlottie-rs` on `crates.io`, MSRV 1.89, feature-gated `tvg-cpu`/`c_api`)        |

## 4. Cross-Platform, Wasm, Android & Packaging Implications

- **Android (`pkgs/id/android` & ROC Arcade)**:
  - Rive ships per-ABI Android compiled scripts (`#16706`) and native Vulkan/GLES renderers, but inherits mobile GPU quirks (Adreno/Mali) and proprietary build-tool dependencies.
  - `dotlottie-rs` + `ThorVG` (`tvg-cpu` with partial rendering) delivers **deterministic software rasterization** with zero GPU-driver variance across Android 16KB-page devices and Linux handhelds, and exposes a clean C API (`cbindgen`) for JNI/UniFFI or Roc platforms.
- **WebAssembly & `Launchpad`**:
  - Both compile cleanly to Wasm (`rive-wasm` and `dotlottie-rs`/`dotlottie-web`), but `dotlottie-rs` avoids runtime splash-screen licensing gates and integrates directly into a Cargo/Nix workspace with zero proprietary CLI in CI.

## 5. Concrete Relevance to ROC Arcade, `id` & `Launchpad`

1. **Vector UI / HUDs Without Proprietary Lock-In (`dotlottie-rs` + `ThorVG`)**:
   - For `Launchpad` onboarding, `id` status indicators, and ROC Arcade shell menus/overlays, **`dotlottie-rs` (`0.1.61`) + `ThorVG` (`1.0`+)** is the cleaner open-source fit: MIT end-to-end, directly consumable from Rust (`crates.io`) and Wasm, deterministic `tvg-cpu` partial rendering, and C-ABI/Wasm state-machine + Bezier-slot control.
2. **AnimaScript Architectural Lesson for ROC Arcade**:
   - Rive's shift from Luau to **AnimaScript (high-level typed language -> Wasm in hundreds of milliseconds -> ~8.7–10x speedup + smaller web bundle)** validates ROC Arcade's own Wasm-targeted cartridge thesis—and highlights the value of automatic mobile resolution scaling on 3x-DPI phones.
3. **When to Consider Rive**:
   - Only consider Rive if a dedicated visual designer requires bones/mesh deformation, Vector Feathering, or complex scripted UI transitions—and budget for a paid editor plan to remove export splash screens while keeping `.riv` playback strictly behind an optional adapter.

## 6. Verification Notes & Source Provenance

- **Verified Facts**: Rive `2.54`–`2.58`, Editor `0.9.952`–`0.9.1224`, CLI `1.15.0`, AnimaScript release (Dec 2, 2026), Mali 4x AA / Adreno 710 & 722 fixes, MIT runtime vs. proprietary editor/splash-screen policy, `dotlottie-rs` `0.1.61` (Nov 27, 2026, MSRV 1.89, `crates.io`, C/Wasm state-machine & Bezier-slot APIs), and `ThorVG` `1.0` (Jan 31, 2026) -> `1.1.4` are verified from official changelogs, release notes, and Homebrew formulae.
- **Vendor Claims**: Rive's "up to 10x / ~8.7x faster than Luau", "10–15x smaller than Lottie JSON", and "+13% Metal / +28% WebGPU" figures are Rive-reported benchmarks not independently reproduced in this run.

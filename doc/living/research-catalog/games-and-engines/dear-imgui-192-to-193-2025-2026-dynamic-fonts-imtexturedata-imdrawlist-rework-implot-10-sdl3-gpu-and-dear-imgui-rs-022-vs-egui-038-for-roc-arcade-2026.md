# Dear ImGui 1.92–1.93 (2025–2026): Dynamic Fonts, `ImTextureData`, `ImDrawList` Rework, ImPlot 1.0, SDL3 `SDL_GPU` & `dear-imgui-rs` 0.22 vs. `egui` 0.38 for ROC Arcade

- **Status**: Researched (2026-12-27)
- **Lane**: Lane 1 — Games & Engines (`games-and-engines`)
- **Program Alignment**: ROC Arcade Catalog (`Refs #28437`), Research Library (`Refs #20785`), debugger/inspector overlays & native/Wasm host UI
- **Licenses**: MIT (Dear ImGui core, ImPlot 1.0), MIT OR Apache-2.0 (`dear-imgui-rs`), Commercial / Paid license (`imgui_test_engine` for corporate use)
- **Next Refresh**: 2027-06-27

## 1. Executive Summary & Verdict for ROC Arcade

**Dear ImGui** is the de facto immediate-mode C++ UI toolkit for game engine editors, retro emulator debuggers (Dolphin, PCSX2, DuckStation, Flycast, ShadPS4, Ymir), and frame-time overlays. Between **June 2025 (`1.92.0`)** and **late 2026 (`1.92.8`–`1.93.0`)**, Omar Cornut (`ocornut`) delivered the largest architectural modernization since 2015:

1. **Dynamic Fonts & Backend Texture Protocol (`1.92.0`, Jun 25, 2025)**: Introduced `ImGuiBackendFlags_RendererHasTextures`, `ImTextureData`, `ImTextureRef`, and on-demand `PushFontSize()`. Applications load a font once and render at arbitrary sizes without pre-baking CJK/icon glyph ranges or hand-coding per-backend atlas re-upload paths.
2. **`ImDrawList` Vector Rework & Pixel-Perfect AA (`1.92.8` -> `1.93.0`, 2026)**: `1.92.8` tightened trailing optional parameters on `AddRect()`, `AddPolyline()`, and `PathStroke()`, and **`1.93.0`** shipped a major `ImDrawList` vector rendering rework with pixel-perfect anti-aliased rendering documentation (`Draw-List` & `Pixel-Perfect-Rendering` wiki specs), alongside Metal4 and SDL3 `SDL_GPU` backends.
3. **ImPlot `v1.0` & Modern Rust Bindings (`dear-imgui-rs 0.22.0`, Oct 31, 2026)**: ImPlot reached official `1.0` with a unified `ImPlotSpec` struct, while `Latias94/dear-imgui-rs` (`0.22.0`, MSRV Rust `1.95`) replaced the lagging `imgui-rs` ecosystem with first-class `1.92+` docking, modern textures, WGPU/GL, ImGuizmo, ImNodes, and ImPlot bindings.

**Verdict for `developing-today/code` & ROC Arcade**: Keep **`egui 0.38`** as our primary pure-Rust UI/launcher/debugger layer for ROC Arcade hosts—`egui` avoids C++ toolchain compilation, Wasm C-ABI bridging, and non-C++ binding drift, while giving us native AccessKit accessibility and `egui-mcp` CI automation out of the box. **Do** adopt Dear ImGui's **`ImTextureData` renderer-managed texture protocol** and **`1.93.0` pixel-perfect AA geometry rules** as architectural references for our ROC Arcade debug overlay, and reach for `dear-imgui-rs` only if we embed C++-native tooling (e.g., ImPlot/ImGuizmo) in a desktop-only developer profiler.

## 2. Architecture & 2025–2026 Evolution

Dear ImGui separates core layout/widget state from platform/renderer backends:

- **Pre-`1.92` Bottleneck**: Previously, fonts were baked once into a static texture atlas at startup. Supporting HiDPI scaling, CJK/icon fonts, or runtime zoom required tearing down and re-uploading the entire atlas through backend-specific calls.
- **`1.92.0` Dynamic Texture Protocol (`ImGuiBackendFlags_RendererHasTextures`)**: Core ImGui now emits `ImTextureData` objects carrying pixel buffers and lifecycle status (`WantCreate`, `WantUpdates`, `WantDestroy`), referenced via `ImTextureRef` (which resolves to a low-level `ImTextureID` after upload). Backends process dirty texture lists each frame—making font resizing (`PushFontSize()`), partial glyph-atlas uploads, and custom rectangle packing completely backend-agnostic.
- **Backend Coverage (`1.92`–`1.93`)**: Official C++ backends span Vulkan, DX12, Metal, **Metal4**, OpenGL 2/3, Allegro5, **SDL3 + `SDL_GPU`** (`imgui_impl_sdl3` + `imgui_impl_sdlgpu3`), and community/Rust WGPU adapters.
- **Commercial Sustainability (`imgui_test_engine`)**: Core Dear ImGui remains permissive MIT; ongoing maintenance is funded through corporate sponsorships and paid licenses for `imgui_test_engine` (scripted GUI test automation).

## 3. Release Timeline & Ecosystem Milestones (2025–2026)

| Component / Release                 | Date         | Verified Highlights & Breaking Changes                                                                                                                                                                   |
| ----------------------------------- | ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dear ImGui `1.92.0`**             | Jun 25, 2025 | Largest breaking release since 2015: dynamic font atlas, `ImGuiBackendFlags_RendererHasTextures`, `ImTextureData`/`ImTextureRef`, `PushFontSize()`, no mandatory pre-built glyph ranges.                 |
| **Dear ImGui `1.92.8` & `1.92.9b`** | 2026         | Signature changes to trailing optional parameters in `ImDrawList::AddRect()`, `AddPolyline()`, `PathStroke()` (compile-time error in C++, **runtime hazard in untyped/FFI bindings**); `1.92.9b` hotfix. |
| **Dear ImGui `1.93.0`**             | 2026         | Major `ImDrawList` vector rendering rework + pixel-perfect anti-aliased rendering spec; `ImGuiTableFlags_NoHostExtendX/Y` clipping fixes; Metal4 backend in `CHANGELOG.txt`.                             |
| **ImPlot `v1.0`**                   | 2026         | Breaking `1.0` milestone: all `Plot*` functions take `ImPlotSpec` instead of trailing `(flags, offset, stride)`; removes `SetNext*Style`; adds `PlotPolygon`, `PlotBubbles`, per-index styling.          |
| **`dear-imgui-rs` `0.22.0`**        | Oct 31, 2026 | Modern Rust binding ecosystem (`Latias94/dear-imgui-rs`, MIT/Apache-2.0, MSRV Rust `1.95`) targeting Dear ImGui `1.92+` docking, modern textures, WGPU/GL, ImGuizmo, ImNodes, and ImPlot.                |
| **`imgui-java` `v1.92.0`**          | 2026         | Synced to `1.92.7-docking`, ImPlot `1.0`, C++17 native builds, Gradle `9.4.1`, and new `ImGuiImplSdl3` / `ImGuiImplSdlGpu3` backend (single-viewport; multi-viewport pending).                           |

## 4. Design Trade-offs & Failure Modes

1. **FFI & Non-C++ Binding Drift (`1.92.8` Hazard)**: Because Dear ImGui is a C++ library with heavy default-argument overloading, changes like `1.92.8`'s trailing parameter shift on `AddRect()`/`AddPolyline()`/`PathStroke()` fail loudly at compile time in C++ but can cause **silent runtime corruption** in weakly typed bindings (Lua, Python, dynamic C-API wrappers).
2. **Backend Sync & Upload Stalls**: As noted in `#8465`, early DX12 and Vulkan `1.92` texture paths used blocking waits during rare font-atlas uploads, early `SDL_GPU` backends hit macOS synchronization glitches, and WGPU support lagged behind C++ core until external crates (`dear-imgui-rs`) bridged it.
3. **Wasm & Cross-Compilation Friction**: Compiling C++ Dear ImGui + C++17 extensions (`ImGuiColorTextEdit`, `ImPlot`) into `wasm32` alongside a Rust/Zig host requires Emscripten or custom clang sysroots (`wasm32-unknown-emscripten` vs. pure-Rust `wasm32-unknown-unknown`), adding Nix/CI complexity compared to pure-Rust `egui`.
4. **Accessibility & End-User UI Limits**: Dear ImGui excels at dense developer tools, memory hex viewers, and frame-time graphs, but lacks built-in screen-reader/AccessKit trees and game-controller focus navigation needed for player-facing ROC Arcade cabinet menus.

## 5. Comparative Matrix: Dear ImGui 1.93 / `dear-imgui-rs` vs. `egui 0.38` for ROC Arcade

| Dimension                    | Dear ImGui `1.92`–`1.93` + `dear-imgui-rs 0.22`           | `egui 0.38.1` (Pure Rust)                                           |
| ---------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------- |
| **Language / Build**         | C++ core + Rust FFI (`cc`/bindgen; MSRV 1.95)             | 100% pure Rust (zero C++ toolchain)                                 |
| **Dynamic Fonts / Textures** | First-class in `1.92+` (`ImTextureData` / `PushFontSize`) | Built-in dynamic glyph atlas (`skrifa`/ab_glyph)                    |
| **Backends**                 | Vulkan, DX12, Metal/Metal4, SDL3 `SDL_GPU`, WGPU          | `wgpu`, `glow`, `egui-sdl3` / `winit`                               |
| **Wasm Portability**         | Requires C++ -> Wasm bridge (Emscripten/clang)            | Native `wasm32-unknown-unknown`                                     |
| **Accessibility & Testing**  | Commercial `imgui_test_engine`; limited a11y              | Built-in **AccessKit** + open-source **`egui-mcp`**                 |
| **Developer Ecosystem**      | Unmatched (`ImPlot 1.0`, `ImGuizmo`, `ImNodes`)           | Growing (`egui_plot`, `egui_dock`)                                  |
| **Best Fit in ROC Arcade**   | Desktop-only native C++/Rust profiler if ImPlot needed    | **Primary choice** for ROC Arcade launcher & Wasm/Android debug HUD |

## 6. Concrete Relevance to `developing-today/code` & Actionable Ideas

1. **Standardize on `egui 0.38` for ROC Arcade Host & Wasm Debuggers**: Preserves pure-Rust `wasm32-unknown-unknown` + Android builds, AccessKit support, and `egui-mcp` automated testing without C++ FFI maintenance.
2. **Adopt `ImTextureData`-Style Dirty-Rect Texture Protocol in ROC Host Renderer**: When designing the ROC Arcade host's dynamic font/sprite-sheet upload interface over SDL3 `SDL_GPU` and `wgpu`, mirror Dear ImGui `1.92`'s explicit `WantCreate` / `WantUpdates` / `WantDestroy` state machine so renderers never stall mid-frame on synchronous uploads.
3. **Guard C-ABI Optional Parameters in ROC/Rust Bindings**: Following Dear ImGui `1.92.8`'s warning for non-C++ bindings, prefer explicit versioned config structs (like ImPlot `1.0`'s `ImPlotSpec`) over positional trailing optional parameters across the ROC cartridge ABI.

## 7. Fact vs. Claim vs. Speculation Audit

- **Verified Facts**: Dear ImGui `1.92.0` release date (Jun 25, 2025), `ImGuiBackendFlags_RendererHasTextures` / `ImTextureData` / `ImTextureRef` design (`#8465`), `1.92.8` trailing parameter changes, `1.92.9b` hotfix, `1.93.0` `ImDrawList` rework and Metal4 backend, ImPlot `1.0` `ImPlotSpec` API, `dear-imgui-rs 0.22.0` (Oct 31, 2026, MIT/Apache-2.0, MSRV 1.95), and `imgui-java v1.92.0` SDL3/`SDL_GPU` integration.
- **Vendor / Maintainer Claims**: Early `1.92` dynamic-font memory/startup savings and `imgui_test_engine` productivity gains depend on application glyph-range breadth (largest wins on CJK/icon-heavy tools).
- **Speculation / Forward-Looking**: Full multi-viewport parity across `SDL_GPU` and `wgpu` bindings is still maturing and should be verified per-platform (especially Wayland and macOS) before relying on detached tool windows.

## 8. Related Research Catalog Articles

- [egui 0.35–0.38.1: AccessKit, `egui-mcp`, Skrifa & Embedded View for Launchers](./egui-035-to-0381-accesskit-egui-mcp-skrifa-and-embedded-view-for-launchers-2026.md)
- [SDL3 3.4: `SDL_GPU` API, App Callbacks & Android/Wasm Game Hosts](./sdl3-34-2026-sdl-gpu-api-app-callbacks-vulkan-d3d12-metal-and-android-wasm-game-hosts-2026.md)
- [wgpu & Naga (2025–2026): Pure-Rust WebGPU & WGSL Translation](./wgpu-and-naga-2025-2026-pure-rust-webgpu-vulkan-metal-dx12-msrv-187-and-wgsl-spirv-translation-2026.md)
- [Sokol GFX Vulkan Resource Views, `sokol-shdc` & Zig/Rust Arcade Hosts](./sokol-gfx-vulkan-resource-views-sokol-shdc-and-zig-rust-arcade-hosts-2026.md)
- [Mesen2 to MesenCE 2.1.0–2.2.1 Cycle-Accurate Multi-System Debugger](./mesen2-to-mesence-210-to-221-2025-2026-community-fork-cycle-accurate-multi-system-debugger-and-gb-link-cable-2026.md)
- [shadPS4 v0.8–v0.21 PS4 Direct Exec, Vulkan & Launcher Split](./shadps4-v08-to-v021-2025-2026-ps4-x86-direct-exec-gcn-vulkan-scenet-p2p-and-rosetta2-2026.md)

## 9. Primary Sources

- [ocornut/imgui GitHub Releases (`1.92.0`–`1.93.0`)](https://github.com/ocornut/imgui/releases)
- [ocornut/imgui Issue #8465: Dynamic Fonts & Texture Updates (`v1.92`)](https://github.com/ocornut/imgui/issues/8465)
- [ocornut/imgui `docs/CHANGELOG.txt` (`1.92.9` / Metal4 backends)](https://github.com/ocornut/imgui/blob/master/docs/CHANGELOG.txt)
- [Latias94/dear-imgui-rs GitHub Releases (`1.92+` docking & WGPU)](https://github.com/latias94/dear-imgui-rs/releases)
- [dear-imgui-rs `0.22.0` Documentation on Docs.rs (Oct 31, 2026)](https://docs.rs/dear-imgui-rs/latest/dear_imgui_rs/?search=rs)
- [ocornut/imgui Issue #8964: `dear-imgui-rs` Crate Announcement & Rename](https://github.com/ocornut/imgui/issues/8964)
- [ImGui-Java `v1.92.0` Release Notes (`1.92.7-docking`, ImPlot `1.0`, SDL3/`SDL_GPU`)](https://sourceforge.net/projects/imgui-java.mirror/files/v1.92.0/)

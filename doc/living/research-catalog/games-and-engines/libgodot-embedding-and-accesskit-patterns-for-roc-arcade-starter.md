# LibGodot Embedding & AccessKit Patterns for `ROC Arcade`

- **Slug**: `libgodot-embedding-and-accesskit-patterns-for-roc-arcade`
- **Category**: ROC Arcade Host & Accessibility Patterns
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Architecture & Host Pattern Specification)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Related Items**:
  - [Godot 4.5–4.6 Production Milestones: Jolt, LibGodot, AccessKit & Android GABE (2026 Refresh)](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)
  - [Comparing `Godot 4.6` vs. `Bevy 0.18` for `ROC Arcade` Hosts](./godot-46-wasm-simd-and-jolt-comparison-against-bevy-018.md)
  - [ROC Arcade Requirements Ledger](../../../roc-arcade-program/REQUIREMENTS.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary

Godot `4.5` (September 15, 2025) and `4.6` (January 26, 2026) validated two host-architecture patterns directly applicable to **`ROC Arcade` (`#28437`)** and **`id` / `Super`**: (1) **AccessKit** native screen-reader accessibility across desktop and mobile shells, and (2) **LibGodot** host-embeddable library lifecycles (`init` / `step` / `render` / `shutdown`) that let a game engine render inside a parent application without hijacking `main()` ([Godot 4.5 Release](https://godotengine.org/releases/4.5/), [Godot 4.6 Release](https://godotengine.org/releases/4.6/), [Godot 4.5–4.6 Companion Deep Dive](./godot-45-to-46-jolt-libgodot-accesskit-and-android-gabe-2026.md)).

This article answers both `r1` open questions: how to throttle **AccessKit** updates at `60 FPS` with **zero per-frame heap allocations** when no screen reader is active, and how to run **AOT WGSL → target-IR shader baking** as a reproducible Nix build step alongside a **multi-instance-safe** embeddable cartridge lifecycle.

## 2. Pattern 1: Zero-Allocation `AccessKit` Integration for `ROC Arcade` Shells

### 2.1 Architecture & Mechanics (`accesskit_winit` `0.29`–`0.34.3`)

In Rust hosts built on `winit` (or `egui-winit` / custom `wgpu` shells), **`accesskit_winit`** exposes an `Adapter` that bridges a semantic accessibility tree (`TreeUpdate`, `Node`, `Role`, `NodeId`) directly to platform-native accessibility APIs (AT-SPI2 on Linux, UI Automation on Windows, NSAccessibility on macOS, Android `AccessibilityNodeProvider`) while compiling cleanly as a no-op on unsupported targets ([`accesskit_winit` on crates.io](https://crates.io/crates/accesskit_winit/0.29.1), [Debian `rust-accesskit-winit 0.34.3` Review, Dec 18, 2026](https://dfsg-new-queue.debian.org/reviews/rust-accesskit-winit)).

- **Lazy Activation (`update_if_active`)**: `Adapter::update_if_active(|| build_tree_update())` evaluates its closure **only after an assistive technology has requested the initial tree** via `ActivationHandler::request_initial_tree` ([`accesskit_winit::Adapter` Docs](https://librepvz.github.io/librePvZ/accesskit_winit/struct.Adapter.html), [`egui-winit` Integration](https://github.com/emilk/egui/blob/master/crates/egui-winit/src/lib.rs)). When no screen reader is running, the gameplay loop incurs **zero tree-building allocations**.
- **60 FPS Overlay Throttling Strategy**: Even when a screen reader _is_ active, pushing a full `TreeUpdate` every `16.67 ms` for ticking timers or score counters floods AT-SPI2/UIA and stalls voice synthesis. Enforce three rules in the `ROC Arcade` shell:
  1. **Dirty-Bit Structural Diffing**: Emit incremental `TreeUpdate` patches only when focus moves, menu selection changes, a modal opens/closes, or a discrete state transition occurs—never unconditionally inside `redraw_requested`.
  2. **Debounced Live-Region Announcements**: Throttle rapidly changing HUD counters (score, timer, combo) to discrete milestones (e.g., `<= 2 Hz` or on round-end/pause) using `Live::Polite` rather than every simulation tick.
  3. **Reusable Scratch Buffers**: Pre-allocate a `Vec<(NodeId, Node)>` inside the shell UI struct and `.clear()` between incremental updates so steady-state updates avoid repeated allocator churn.
- **Runtime & Android Gotchas**:
  - **Linux Async Runtime**: On Linux/Unix, `accesskit_winit` internally spawns async AT-SPI2 tasks; hosts using Tokio **must** enable the crate's `tokio` feature flag ([`accesskit_winit` on crates.io](https://crates.io/crates/accesskit_winit/0.29.1)).
  - **Android Activity Requirement**: `accesskit_winit`'s Android backend requires **`GameActivity`** (not legacy `NativeActivity`) ([`accesskit_winit` on crates.io](https://crates.io/crates/accesskit_winit/0.29.1)).

## 3. Pattern 2: Host-Embeddable Library Lifecycle (Lessons from `LibGodot`)

### 3.1 How `LibGodot` Works—and Its Single-Instance Ceiling

Godot `4.6` introduced experimental **`LibGodot`** support on Windows, macOS, and Linux, exposing `gdextension_create_godot_instance(argc, argv, init_func)` and `Window::set_native_surface(Ref<RenderingNativeSurface>)` so host processes (C++, Swift, Rust, Python, .NET) can drive Godot's frame iteration and render into host-owned surfaces or external textures ([`migeran/libgodot` Architecture](https://github.com/migeran/libgodot), [Godot 4.6 Release](https://godotengine.org/releases/4.6/)).

Crucially, `LibGodot` documents a hard architectural limitation: **because Godot relies on internal global data structures and singletons, only ONE Godot instance may exist per OS process** ([`migeran/libgodot`](https://github.com/migeran/libgodot)).

### 3.2 Superior Multi-Instance Boundary for `ROC Arcade`

Because `ROC Arcade` cartridges are pure functional state machines (`init -> State`, `step(State, Input) -> (State, List Cmd)`), our host library boundary can mirror LibGodot's clean external-driver lifecycle **without** the single-instance singleton trap:

| Lifecycle Hook        | `LibGodot` (`4.6` Desktop)                                   | `ROC Arcade` Embeddable Host (`roc-arcade-host`)                                       |
| :-------------------- | :----------------------------------------------------------- | :------------------------------------------------------------------------------------- |
| **Instance Creation** | `gdextension_create_godot_instance(...)` (max 1 per process) | `RocCartridge::new(manifest, seed)` — **arbitrary N concurrent instances per process** |
| **Frame Stepping**    | Host drives `iteration()` loop                               | Host drives fixed `60 Hz` `step(input)` independently of render cadence                |
| **Surface Binding**   | `Window::set_native_surface(RenderingNativeSurface)`         | Host supplies borrowed `wgpu::TextureView` or headless RGBA framebuffer                |
| **Shutdown / Reset**  | Global teardown of engine singletons                         | Drop struct (`Drop` impl); zero leaked process-wide state                              |

This lets **`Super`** (`pkgs/id-explorer/super/`) run live attract-mode previews for multiple cabinets simultaneously—or embed a live cartridge inside an **`id`** workspace pane—without spawning separate OS processes.

## 4. Reproducible Nix AOT Shader Baking (`WGSL` → Target IR)

Godot `4.5`'s AOT **Shader Baker** cut first-launch load times by up to **20×** on Metal and D3D12 by moving shader compilation from runtime to export time ([Godot 4.5 Release](https://godotengine.org/releases/4.5/)). For `ROC Arcade`'s `wgpu`-based hosts, Nix can reproduce most of that benefit deterministically:

- **Portable Build-Time Validation & Lowering (100% Reproducible in Nix)**: Run `naga` (the `wgpu` shader compiler) inside a Nix derivation to validate every `.wgsl` shader and emit pre-lowered **SPIR-V** (for Vulkan/Linux/Android) and **MSL** / **HLSL** source artifacts at build time, eliminating runtime WGSL parsing and Naga validation passes.
- **Driver-Specific Pipeline Caches (Hardware-Bound Caveat)**: Final GPU machine-code ISA compilation (Vulkan `VkPipelineCache`, Metal `.metallib`, DXIL `.dxil`) depends on target OS SDKs (`xcrun metal`, `dxc`) or exact GPU driver UUIDs. In Nix:
  - Cross-platform **SPIR-V** and **DXIL** (via `dxc` in nixpkgs) bake hermetically on Linux CI.
  - Apple **`.metallib`** requires macOS/Xcode tooling (or runtime Metal binary archive caching on first launch).
  - Keep a minimal ubershader set (`<= 5` 2D sprite/CRT/overlay pipelines) so even cold driver pipeline compilation stays under `< 50 ms`.

## 5. Trade-Offs, Failure Modes & Cross-Platform Implications

- **AccessKit Platform Gaps**: Browser/Wasm targets (`pkgs/id-explorer/super/`) do not use `accesskit_winit`; web shells must mirror the same semantic roles into DOM/ARIA live regions so screen-reader ergonomics stay consistent across native and web.
- **Native Surface Thread Safety**: Sharing a GPU surface between a host UI (e.g., `id` or `Super`) and an embedded renderer requires strict command-queue synchronization (or offscreen `wgpu::Texture` copy) to avoid swapchain ownership races.
- **Android 16 KB & `GameActivity`**: Pairing `winit` + `accesskit_winit` on Android requires `GameActivity` plus 16 KB ELF alignment (NDK r28+; see [Android 15+ 16 KB ELF Page-Size Alignment](../topics-concepts/android-ndk-elf-16kb-page-alignment.md)).

## 6. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - `accesskit_winit` (`0.29.1` → `0.34.3`) provides `Adapter::update_if_active`, requires the `tokio` feature on Linux when used with Tokio, and supports Android only via `GameActivity` ([`accesskit_winit` on crates.io](https://crates.io/crates/accesskit_winit/0.29.1), [Debian `rust-accesskit-winit` Review](https://dfsg-new-queue.debian.org/reviews/rust-accesskit-winit)).
  - `LibGodot` (`Godot 4.6`) exposes `gdextension_create_godot_instance` and `set_native_surface`, and is explicitly limited to a single engine instance per process due to internal singletons ([`migeran/libgodot`](https://github.com/migeran/libgodot), [Godot 4.6 Release](https://godotengine.org/releases/4.6/)).
- **Vendor Claims**:
  - Godot's "up to 20× faster load times" figure for the AOT Shader Baker is measured on Godot's own 3D TPS demo on Metal/D3D12; 2D arcade shaders have far smaller pipeline counts so absolute savings will be smaller (tens of milliseconds rather than seconds).
- **Speculation / Open Questions**:
  - Whether `LibGodot` will lift its single-instance-per-process constraint in Godot `4.8+` or remain single-instance indefinitely.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`ROC Arcade` (`#28437`) & `Super`**: Build the native `roc-arcade-host` crate around a multi-instance `init`/`step`/`render`/`shutdown` trait (rendering into caller-provided `wgpu::TextureView`s), wire `accesskit_winit` with dirty-bit diffing and `update_if_active` for all launcher/pause/keybind menus, and pre-bake WGSL → SPIR-V in Nix.
- **`id` & `Launchpad`**: Embedding `roc-arcade-host` as a zero-singleton Rust library lets `id` and `Launchpad` open interactive Roc utilities and games directly inside workspace panes with native screen-reader support.
- **`Fleet`**: Headless `roc-arcade-host` instances (without a GPU surface) can run deterministic replay verification and automated screenshot/playtest bots in `Fleet` CI workers.

## 8. Primary Citations

- [Godot 4.5 Release Announcement (Sep 15, 2025)](https://godotengine.org/releases/4.5/)
- [Godot 4.6 Release Announcement (Jan 26, 2026)](https://godotengine.org/releases/4.6/)
- [`migeran/libgodot` — LibGodot Architecture & Single-Instance Constraints (GitHub)](https://github.com/migeran/libgodot)
- [`accesskit_winit` Crate Documentation & Android `GameActivity` / Tokio Notes (crates.io)](https://crates.io/crates/accesskit_winit/0.29.1)
- [`accesskit_winit::Adapter` API Reference (`update_if_active`)](https://librepvz.github.io/librePvZ/accesskit_winit/struct.Adapter.html)
- [Debian DFSG Review — `rust-accesskit-winit 0.34.3-1` (Dec 18, 2026)](https://dfsg-new-queue.debian.org/reviews/rust-accesskit-winit)
- [`egui-winit` `update_if_active` Reference Implementation (GitHub)](https://github.com/emilk/egui/blob/master/crates/egui-winit/src/lib.rs)

# Bevy 0.19 BSN, Headless glTF & `bevy_ggrs 0.22` for ROC Arcade

- **Slug**: `bevy-019-bsn-headless-gltf-and-ggrs-022-for-roc-arcade-starter`
- **Category**: Rust Arcade Host Shell & Rollback CI
- **Lane**: `games-and-engines` (Lane 1)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Bevy 0.19 (June 2026): BSN, Resources-as-Components, Render-Graph-as-Systems, GPU Clustering & bevy_ggrs 0.22.0](./bevy-019-bsn-resources-as-components-gpu-clustering-and-bevy-ggrs-022-2026.md)
  - [Bevy 0.18 Automatic Gamepad Nav & Feathers for ROC Arcade Shell](./bevy-018-automatic-gamepad-nav-and-feathers-for-roc-arcade-shell.md)
  - [GGRS & Matchbox Rust/Wasm Deterministic Rollback Netcode Over WebRTC (2026)](./ggrs-and-matchbox-rust-wasm-deterministic-rollback-netcode-over-webrtc-2026.md)
  - [ROC Arcade GGRS Matchbox WebRTC Rollback Netplay Spec](./roc-arcade-ggrs-matchbox-webrtc-rollback-netplay-spec.md)
  - [SDL3 `SDL_GPU` vs `wgpu` Host Backend for ROC Arcade](./sdl3-sdl-gpu-vs-wgpu-host-backend-for-roc-arcade.md)
- **Tracking**: `Refs #20785`, `Refs #28437`

## 1. Executive Summary & Evolution

Released on **June 19, 2026** (261 contributors, 1,185 PRs), **Bevy `0.19`** introduces **BSN (Bevy Scene Notation)** via `bsn!` / `bsn_list!`, graduates **Feathers** editor widgets onto BSN, adds upstream **`EditableText`** input, **`AccessibleLabel`** (`AccessKit` mixin), **App Settings** (`bevy-settings`), **Render Recovery**, **Cancellable Web Tasks** (`web-task`), and **Contiguous Query Access** ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)). One week later (June 26, 2026), **`bevy_ggrs 0.22.0`** shipped `bevy ^0.19` + `ggrs ^0.13.0` compatibility (`2.3K SLoC`, `seahash ^4.1`), enabling deterministic P2P rollback and headless `Session::SyncTest` CI verification ([bevy_ggrs 0.22.0 on Docs.rs](https://docs.rs/crate/bevy_ggrs/latest), [bevy_ggrs 0.22.0 on crates.io](https://crates.io/crates/bevy_ggrs/0.22.0)).

Crucially, the upstream **Bevy `0.19` → `0.20` Migration Guide** is already live and reveals significant breaking churn in BSN syntax (`@` prefixes on all scene references, `--` entity separators), `EditableText`/`TextInput` splitting, WESL replacing `naga_oil`, and retained UI rendering—making it essential to isolate Bevy host-shell code cleanly behind a narrow cartridge ABI ([Migration Guide: 0.19 to 0.20](https://bevy.org/learn/migration-guides/0-19-to-0-20/)).

## 2. Architecture & Core Mechanics

### 2.1 BSN (`bsn!`) + Feathers + `AccessibleLabel` + App Settings

- **Composable Patch Semantics**: `bsn!` expressions construct `Template` trees (via `FromTemplate`, auto-implemented for `Default + Clone` types) that layer field patches over defaults, resolve asset paths (`Sprite { image: "player.png" }`) without threading `Res<AssetServer>`, support inline observers (`on(|press: On<Pointer<Press>>| ...)`), and bind entity references (`#Root`) within scope ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)).
- **`SceneComponent` Guarantees**: `#[derive(SceneComponent)]` associates a component with a mandatory scene hierarchy (plus `@prop` inputs evaluated before field patches), guaranteeing invariants at spawn time (`world.spawn_scene(bsn! { @Player { score: 10 } })`).
- **Feathers + `AccessibleLabel` (`#24308`)**: Feathers added 8 new widgets (Text input, Number input, Dropdown menu button/divider, Disclosure toggle, Icon/label, Pane/subpane/group, List view, Scrollbar) and migrated to BSN. `AccessibleLabel` lets app code attach `AccessKit` labels as composable BSN mixins synchronized via component hooks ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)).
- **`EditableText` (`#19106`+)**: Ships Unicode-aware editing, BiDi, IME (CJK), multiline wrapping, `EditableTextFilter`, `max_characters`, and OS clipboard (`system_clipboard`), while explicitly leaving placeholder text, undo-redo, and password masking unimplemented in `0.19` ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)).
- **Official App Settings (`bevy-settings`)**: `#[derive(Resource, SettingsGroup, Reflect, Default)]` + `SettingsPlugin::new("com.example.mygame")` auto-loads persisted settings into ECS resources and writes back via `SaveSettingsDeferred` / `SaveSettingsSync` ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)).

### 2.2 Headless `SyncTest` CI Gate (`bevy_ggrs 0.22.0`)

- **Dedicated Rollback Schedule**: `GgrsPlugin::<GgrsConfig>::default()` registers `RollbackFrameRate(60)`, snapshots only explicitly registered components/resources (e.g., `.rollback_component_with_clone::<Transform>()`), and tags deterministic entities automatically via `#[require(Rollback)]` ([bevy_ggrs 0.22.0 on Docs.rs](https://docs.rs/crate/bevy_ggrs/latest)).
- **Headless Desync Detection**: Running `Session::SyncTest(session)` in a headless Bevy `App` (without windowing, PBR, or audio plugins, benefiting from `0.19`'s decoupled `audio` feature and renderer-free `bevy_gltf` dependency inversion) forces rollback-and-resimulate every tick and compares `seahash` state checksums to catch nondeterminism in CI.
- **Contiguous Query SIMD & Determinism**: Bevy `0.19`'s `contiguous_iter` / `contiguous_iter_mut` exposes flat ECS table slices for LLVM auto-vectorization or explicit SIMD, cutting a 10,000-entity `position += velocity` update from `5.51 µs` to `1.87 µs` (AVX2) and `1.58 µs` with `bypass_change_detection()` ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)). Combined with `0.20`'s upcoming `ScheduleBuildSettings::shuffle_seed` (`#25094`), CI can fuzz system execution order to flush out hidden order-dependent desyncs ([Migration Guide: 0.19 to 0.20](https://bevy.org/learn/migration-guides/0-19-to-0-20/)).

### 2.3 Long-Running Cabinet Resilience (`RenderErrorHandler`)

Bevy `0.19` introduces `RenderErrorHandler` with typed policies (`RenderErrorPolicy::Recover`, `StopRendering`, `Ignore`) for `ErrorType::DeviceLost` (driver crash, thermal event, monitor disconnect) and `OutOfMemory`. Release notes explicitly caution that repeated recovery loops can cause rapid flickering (a photosensitive-epilepsy risk), so production arcade hosts must cap recovery retries before falling back to `StopRendering` ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)).

## 3. Benchmarks & Performance Profile

| Benchmark (`Bevy 0.18` → `Bevy 0.19`)                  | `0.18` Baseline         | `0.19` Result                                                    | Notes                                                                                                |
| :----------------------------------------------------- | :---------------------- | :--------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------- |
| **`many_cubes` (1.6M cubes, culled, mobile RTX 4090)** | `49.47 ms` (21 FPS)     | `18.77 ms` (53 FPS)                                              | GPU batch-set unpacking & parallel mesh gather ([Bevy 0.19](https://bevy.org/news/bevy-0-19/))       |
| **`many_cubes` (1.6M cubes, unculled)**                | `93.1 ms`               | `41.2 ms`                                                        | >2.2× frame-time reduction ([Bevy 0.19](https://bevy.org/news/bevy-0-19/))                           |
| **`bevy_city` (55,000 entities, static / moving)**     | `19.3 ms` / `22.1 ms`   | `11.8 ms` / `16.2 ms`                                            | Sparse uniform uploads & dirty-tree parallelism ([Bevy 0.19](https://bevy.org/news/bevy-0-19/))      |
| **Partial Bindless (Bistro Exterior, 698 materials)**  | Full bindless required  | Apple M2 Max `+15%` (`-57 MB` RAM); NVIDIA 5060 Ti `+46%`        | Metal now takes fast path for texture-only materials ([Bevy 0.19](https://bevy.org/news/bevy-0-19/)) |
| **10,000-entity bulk update (AVX2)**                   | `5.51 µs` (normal iter) | `1.87 µs` (`contiguous_iter_mut`) / `1.58 µs` (no change detect) | Requires dense table storage & archetypal filters ([Bevy 0.19](https://bevy.org/news/bevy-0-19/))    |

## 4. Trade-Offs, Failure Modes & `0.19` → `0.20` Churn Risk

1. **No First-Party `.bsn` Asset Loader in `0.19`**: Scene composition works in Rust via `bsn!`, but external `.bsn` files and hot-reloading are deferred to later releases ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)).
2. **Immediate `0.20` Migration Churn**: Building large UI trees on `0.19` BSN incurs mechanical rewrites in `0.20` (`@` prefix required on all scene references `#25318`, `--` entity separator, `EditableText` + `TextInput` split `#24929`, `Pointer<Press>` → `PointerPress` `#25337`, `WESL` replacing `naga_oil` `#25088`, and `Sprite` moving to `Mesh2d + SpriteMaterial` `#25432`) ([Migration Guide: 0.19 to 0.20](https://bevy.org/learn/migration-guides/0-19-to-0-20/)).
3. **Unmaintained GGRS WebRTC Demo**: `bevy_ggrs` explicitly marks its browser Matchbox demo repository as unmaintained; WebRTC signaling must be self-hosted (e.g., Matchbox signaling on Cloudflare Workers / Durable Objects) ([bevy_ggrs 0.22.0 on Docs.rs](https://docs.rs/crate/bevy_ggrs/latest)).
4. **Rollback Snapshot Completeness**: Omitting any mutated component or resource from `GgrsPlugin` registration produces silent state divergence on rollback.

## 5. Cross-Platform, Wasm & Android Implications

- **Wasm Task Cancellation Fixed (`web-task`, `#21795`)**: Prior to `0.19`, dropping a Bevy `Task` on Wasm leaked the future on the JS event loop. `0.19` adopts cooperative abort flags via `web-task` so Wasm and native task lifetimes match ([Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/)).
- **Wasm & Mobile Bundle Size**: Bevy remains heavier than thin C/Zig/Rust 2D hosts (`sokol`, `SDL3`, `miniquad`) for minimal 2D cartridges, even with `audio` and `bevy_pbr` decoupled. Best positioned as an optional rich host shell, level editor, or headless CI rollback harness rather than the mandatory runtime for lightweight 2D cartridges.
- **Accessibility (`AccessKit`)**: `AccessibleLabel` simplifies screen-reader support across desktop and web cabinet menus without hand-maintaining monolithic `AccessibilityNode` structs.

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - Bevy `0.19` release date (June 19, 2026; 261 contributors, 1,185 PRs), BSN features/limitations, Feathers widgets, `EditableText` capabilities/omissions, `SettingsPlugin`, `RenderErrorHandler`, `web-task` cancellation, `AccessibleLabel`, and all cited benchmark numbers are verified from [Bevy 0.19 Release Notes](https://bevy.org/news/bevy-0-19/).
  - `0.19` → `0.20` breaking changes (`#25318`, `#24929`, `#25088`, `#25337`, `#25094`, `#24893`) are verified from [Migration Guide: 0.19 to 0.20](https://bevy.org/learn/migration-guides/0-19-to-0-20/).
  - `bevy_ggrs 0.22.0` (June 26, 2026; `bevy ^0.19`, `ggrs ^0.13.0`, `seahash ^4.1`, `2.3K SLoC`, `#[require(Rollback)]`, `Session::SyncTest`, unmaintained demo warning) is verified from [Docs.rs](https://docs.rs/crate/bevy_ggrs/latest) and [crates.io](https://crates.io/crates/bevy_ggrs/0.22.0).
- **Vendor Claims**:
  - Benchmark speedups (`many_cubes`, `bevy_city`, Bistro Exterior, `contiguous_iter_mut`) are upstream Bevy contributor measurements on specific developer GPUs/CPUs and have not yet been independently reproduced on our hardware.
- **Speculation / Open Unknowns**:
  - Exact Wasm binary size (gzipped/brotli) of a minimal Bevy `0.19` 2D + Feathers + `bevy_ggrs` cabinet shell compared to our `wgpu`/`SDL3` thin host remains unmeasured.
  - Whether `bevy_ggrs` will track Bevy `0.20` within a similar 1-week cadence is unknown.

## Supplemental: Relevance to `developing-today/code`

- **ROC Arcade (`#28437`)**:
  - Keep **Roc** game cartridges strictly pure and host-agnostic (deterministic fixed-timestep state transitions + command buffers); treat Bevy `0.19` + `bevy_ggrs 0.22.0` as a **reference native/Wasm host shell and headless `SyncTest` CI harness**, not a cartridge-side dependency.
  - Use `SettingsPlugin` + Feathers + `AccessibleLabel` for cabinet keybindings, volume, and accessibility preferences, and bound `RenderErrorPolicy::Recover` retries on kiosk/cabinet builds.
  - Keep BSN usage thin and modular inside the host shell so upgrading to `0.20` (for retained UI rendering and `ScheduleBuildSettings::shuffle_seed`) is low-friction.
- **`id`, `Launchpad`, `Super`, `Fleet`**:
  - Host Matchbox WebRTC signaling for `bevy_ggrs` browser netplay on **Cloudflare Workers / Durable Objects** (`Launchpad` / `Super`) since the upstream demo server is unmaintained.
  - Run headless `Session::SyncTest` rollback determinism suites in `Fleet` CI runners without GPU drivers or audio stacks, and bind `id` player identities/replay hashes (`id-run-v1`) to `bevy_ggrs` `seahash`/BLAKE3 frame checksums.

## 7. Primary Sources

1. [Bevy 0.19 Release Notes (June 19, 2026)](https://bevy.org/news/bevy-0-19/)
2. [Bevy Migration Guide: 0.19 to 0.20](https://bevy.org/learn/migration-guides/0-19-to-0-20/)
3. [bevy_ggrs 0.22.0 — Docs.rs](https://docs.rs/crate/bevy_ggrs/latest)
4. [bevy_ggrs 0.22.0 — crates.io (June 26, 2026)](https://crates.io/crates/bevy_ggrs/0.22.0)

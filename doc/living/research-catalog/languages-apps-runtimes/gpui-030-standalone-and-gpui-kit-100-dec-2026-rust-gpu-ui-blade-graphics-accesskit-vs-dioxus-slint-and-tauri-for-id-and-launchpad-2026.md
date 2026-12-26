# Standalone GPUI 0.3.0 & GPUI Kit 1.0.0 (Dec 2026): Zed's Apache-2.0 Rust GPU UI Framework (`blade-graphics`, AccessKit, SemVer Kit API) vs. Dioxus 0.8, Slint 1.18, Tauri 2, and Compose Multiplatform for `id` and `Launchpad`

- **Status:** Living research reference (Lane 3 — Languages, Apps & Runtimes)
- **Last verified:** 2026-12-26
- **Scope:** Standalone `gpui 0.3.0` (Dec 9, 2026), `gpui-kit 1.0.0` (Dec 14, 2026), optional `GPUI Fast 0.1.23` backend, `blade-graphics` / AccessKit / WebAssembly architecture, ecosystem signals (Zed, Delta, Discord, Longbridge Pro, OpenCode Rune), and concrete architectural fit for `developing-today/code` (`id` and `Launchpad`)
- **Tracking:** Refs #20785

## Executive Summary

In December 2026, Zed's GPU-accelerated Rust UI framework crossed two inflection points that move it from an internal editor engine to an adoptable desktop + WebAssembly application stack:

1. **Standalone `gpui 0.3.0` (December 9, 2026):** Zed Industries extracted GPUI out of the Zed monorepo into a dedicated repository under **Apache 2.0**, published **`gpui 0.3.0`** to `crates.io` (ending a 413-day gap since `0.2.2` in October 2025), launched documentation and an app showcase at [`gpui.rs`](https://gpui.rs), added **AccessKit** accessibility integration, shipped a WebAssembly port built for Zed's successor platform **Delta**, and bundled an `AGENTS.md` plus coding-agent skills directly in the repo ([Zed Blog: GPUI Has Its Own Repository](https://zed.dev/blog/gpui-own-repository)).
2. **`GPUI Kit 1.0.0` (December 14, 2026):** Longbridge's production component suite (75+ components, 25 releases, powering the commercial desktop trading app **Longbridge Pro**) reached **SemVer `1.0.0`**, switched its default backend from unofficial `gpui-pre` snapshots to official standalone **`gpui = "=0.3.0"`** (while keeping optional **`GPUI Fast 0.1.23`** selectable via Cargo feature), added in-process UI automation (`gpui_kit::driver`), expanded accessibility/RTL coverage to 13 UI languages, and formalized a strict SemVer 1.x stability contract ([GPUI Kit Release Notes](https://gpui-kit.com/releases)).

**Recommendation for `developing-today/code`:**

- **Desktop `Launchpad` & `id` Desktop Control Plane:** **Strong evaluation candidate** alongside Slint 1.18 and Dioxus 0.8. If we want a pure-Rust, 120 FPS GPU-rendered desktop app with zero Electron/Chromium memory overhead, native `DataTable`, `DockArea`, `Command` palette, code/diff viewers, and optional WebAssembly compilation, `gpui-kit 1.0.0` on standalone `gpui 0.3.0` now removes the biggest historical adoption blockers (monorepo coupling, missing component library, missing accessibility, and unversioned snapshots).
- **Android (`id` mobile):** **Do not adopt GPUI.** Standalone `gpui 0.3.0` is desktop + WebAssembly first without a mature Android production story. Retain our existing Android-capable candidates (Compose Multiplatform 1.13, Dioxus 0.8, Slint 1.18, or Tauri 2).

## Standalone `gpui 0.3.0`: Architecture, WebAssembly & Governance

### Rendering Architecture & Platform Backends

GPUI organizes an application like a game engine: views construct lightweight element trees that feed batched primitive data (glyph atlases, quads, shadows, paths, underlines) directly to GPU shaders, targeting single-frame input-to-photon latency at 120 FPS ([Zed Blog](https://zed.dev/blog/gpui-own-repository)).

- **GPU Abstraction (`blade-graphics`):** GPUI renders via `blade-graphics` across **Metal** (macOS), **Vulkan** (Linux/Windows), and **GLES/WebGL** rather than layering over HTML/DOM or a heavyweight Skia CPU fallback ([r/rust GPUI discussion](https://www.reddit.com/r/rust/comments/1pl9lz0/gpui_fork/)).
- **WebAssembly Target (Delta):** Building **Delta** (Zed's collaborative successor to PRs at `delta.dev`) required shareable browser links without installation. Zed ported GPUI to WebAssembly so the same Rust UI codebase compiles to native desktop binaries and browser tabs (`gpui_platform_web =0.3.0`) ([Zed Blog](https://zed.dev/blog/gpui-own-repository); [GPUI Kit 1.0.0](https://gpui-kit.com/releases)).
- **Accessibility:** `gpui 0.3.0` integrates **AccessKit** (updated to AccessKit `0.25.2` in the late-2026 snapshot lineage), exposing semantic roles, labels, focus states, and text-run directions to platform screen readers ([GPUI Kit Release Notes](https://gpui-kit.com/releases)).
- **Agent-Ready Repository:** Nathan Sobo explicitly noted that modern coding agents (citing Opus 4.5 and newer models) substantially lowered the Rust borrow-checker tax for UI development; the standalone repo ships `AGENTS.md` and coding-agent skills out of the box ([Zed Blog](https://zed.dev/blog/gpui-own-repository)).

### Governance & Bus-Factor Reality

Zed's governance model is pragmatic and transparent, with clear trade-offs for downstream adopters ([Zed Blog](https://zed.dev/blog/gpui-own-repository)):

- **Single-Steward Core (Today):** Zed Industries maintains GPUI's core and retains merge rights. Zed and Delta consume GPUI from the standalone repo the same way external apps do, though Zed itself still pins specific revisions tightly while core APIs remain `0.x`.
- **Contribution Boundary:** Bug fixes, documentation, examples, and benchmarked performance PRs are welcomed anytime; new core features require an upfront discussion. Higher-level libraries (component kits, charts, themes) are intentionally kept out of core and featured on `gpui.rs`.
- **Future Shared Stewardship:** Zed has started discussions with adopting companies to share long-term stewardship, grounded in the principle that framework maintainers should be teams whose own production apps break on regressions.

### Production Adoption & Ecosystem Divergence (Dec 2026)

| Product / Project            | UI Stack (Dec 2026)                                    | Significance                                                                                                                                                                                                                                                                                                                           |
| ---------------------------- | ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Zed** & **Delta**          | Official standalone `gpui`                             | Core stewards; dogfood desktop (macOS/Linux/Windows) and WebAssembly (`delta.dev`) daily ([Zed Blog](https://zed.dev/blog/gpui-own-repository)).                                                                                                                                                                                       |
| **Longbridge Pro**           | `gpui-kit 1.0.0` + `GPUI Fast` / official `gpui 0.3.0` | Commercial desktop trading app proving high-density tables, charts, docking, and 13-locale i18n ([GPUI Kit](https://gpui-kit.com/releases)).                                                                                                                                                                                           |
| **Discord**                  | Rebuilt desktop client on `gpui`                       | Announced Nov 2026; entered Nitro Early Access Dec 10, 2026 — strongest external validation of GPUI replacing Electron at massive scale ([dev.to Rune/GPUI analysis](https://dev.to/abdalrohman/opencode-ditched-electron-for-its-own-rust-ui-framework-should-anyone-trust-rune-2m3g)).                                               |
| **OpenCode 2.6.0** & **Hex** | **Rune** (`0.0.1`, Taffy + Parley + AccessKit)         | Built an independent Rust UI framework in Oct 2026 when GPUI was still trapped in Zed's monorepo; unreleased on `crates.io` as of Dec 17, 2026, underscoring the risk of pre-1.0 ecosystem fragmentation ([dev.to](https://dev.to/abdalrohman/opencode-ditched-electron-for-its-own-rust-ui-framework-should-anyone-trust-rune-2m3g)). |

## `GPUI Kit 1.0.0`: Production Component Layer & SemVer Isolation

Raw `gpui 0.3.0` is a low-level engine (windows, entities, flexbox layout, shaders, input events) without a built-in widget suite. **`GPUI Kit 1.0.0`** (Dec 14, 2026) fills that gap with a modular crate family and an explicit isolation boundary against GPUI's `0.x` churn ([GPUI Kit Release Notes](https://gpui-kit.com/releases)):

### Crate Architecture

- `gpui-base`: Unstyled, accessible primitives (virtual lists, text input, focus traps, roving tab-stops, scroll bounce, accessibility hooks).
- `gpui-component`: Styled shadcn-style desktop component set (75+ components including `DataTable` with multi-column sort and frozen rows, `DockArea`, `Diff`, `Editor` with LSP inlay hints and `tree-sitter 0.27` / `syntect` highlighting, `Command` palette, `Settings`, `Chart`, `LiveRegion`, `GridLayout`, and `AlertDialog`/`Sheet`).
- `gpui-kit`: Unified facade re-exporting `gpui`, `gpui-base`, and `gpui-component` plus `#[gpui_kit::test]`.
- `gpui-kit-assets`: Bundled SVG icon set, now gated behind the default `bundled` feature so minimal apps can disable embedded SVGs.
- `gpui-webview`: Native OS WebView integration migrated in `0.12.0` from forked `lb-wry` to upstream **`wry 0.57.3`** (macOS, Windows, Linux X11/XWayland).
- `gpui-shell`: Optional JavaScript/TypeScript scripted host backed by `quickjs-jit`, with capability grants (network grant for WebView, strict `"*"` execute grant, URL scheme checks, nesting bounds) and native `loop()`/`frames()`/`spin()` animations.
- `gpui-fps`: Frame-rate telemetry overlay.

### Dual-Backend Model & Exact-Pin Policy

GPUI Kit `1.0.0` solves the classic Rust UI diamond-dependency trap through two deliberate mechanisms ([GPUI Kit 1.0.0](https://gpui-kit.com/releases)):

1. **Exact Upstream Pin (`gpui = "=0.3.0"`):** By default, `gpui-kit 1.0.0` pins `gpui`, `gpui_platform`, `gpui_platform_apple`, and `gpui_platform_web` to `=0.3.0`. Both Kit crates and downstream apps resolve to one runtime.
2. **Optional `GPUI Fast 0.1.23` Feature:** Enabling `features = ["gpui-fast"]` swaps the backend without changing application code (`#[gpui_kit::test]` and CI run on both backends). GPUI Fast stays close to upstream while adding frame-scheduling/layout/text caching, retained-frame reuse for un-notified views, idle-CPU reductions, Windows manifest embedding (Common Controls v6 + DPI awareness), and native popups extending beyond window edges.
3. **SemVer 1.x Stability Boundary:**
   - Kit-owned APIs (types, builders, traits, macros, theme keys, Cargo features, `gpui-shell` JS/TS API) follow strict SemVer `1.x`. Growing structs/enums use `#[non_exhaustive]` (e.g., `IconName`, `Theme`, `ColorTokens`); obsolete APIs are `#[deprecated]` until `2.0`.
   - Breaking upstream GPUI upgrades ship **only in minor `1.x` releases** (never patch releases) with a mandatory "GPUI upgrade" migration section. Apps wanting zero upstream churn can pin `gpui-kit = "~1.0"`.

### High-Signal Engineering Details (`v0.11.0` – `v1.0.0`)

- **In-Process UI Automation (`gpui_kit::driver`):** Enabled only in debug builds when `GPUI_KIT_DRIVER` is set, drives real application windows over stdin or a local socket (pointer, keyboard, element queries, screenshots, ffmpeg recordings) without hijacking the system cursor or stealing macOS foreground focus, and supports `driver::deny_input` for credential windows.
- **Lean Binary & Supply-Chain Hygiene:**
  - Plain-text builds exclude Markdown/HTML parsers — a minimal Windows tooltip app shrank by **19%** (`#4501`).
  - Linux `x11` is an optional default feature (`v0.11.0`), allowing Wayland-only builds to drop `libxkbcommon-x11`.
  - Replaced unmaintained `chrono` (`RUSTSEC-2026-0543`) with **`jiff 1.0`** (`v0.11.0`) and `instant` with **`web-time`** (`v1.0.0`).
  - `web-threads` feature allows `wasm32-unknown-unknown` builds on **stable Rust** (`v0.12.0`), with `tree-sitter 0.27` also compiling for `wasm32`.
  - **MSRV caveat:** GPUI Kit `0.13.0+` / `1.0.0` requires **Rust 1.100** (`#4332`) to match the upstream GPUI dependency graph.
- **Upstream `0.x` Churn Examples to Budget For:** Recent snapshots between `0.8` and `1.0` changed `App::open_window` to async returning `Task<Result<...>>`, changed `Window::text_system()` from `&Arc` to `&Rc` (dropping `Send`/`Sync`), and required static strings for `Keystroke::parse` / `KeyBinding::new`. Keeping app code primarily on `gpui-kit` components rather than deep custom `gpui` platform hooks minimizes migration cost.

## Comparison Against Existing Lane 3 UI Candidates for `id` and `Launchpad`

| Dimension                    | `GPUI 0.3.0` + `GPUI Kit 1.0.0`                                                      | Dioxus 0.8 (Blitz / WGPU)                  | Slint 1.18 (WGPU 30 / Vello)                                | Tauri 2 (OS WebView)                            | Compose Multiplatform 1.13                |
| ---------------------------- | ------------------------------------------------------------------------------------ | ------------------------------------------ | ----------------------------------------------------------- | ----------------------------------------------- | ----------------------------------------- |
| **License**                  | Apache 2.0 (GPUI & GPUI Kit)                                                         | MIT / Apache 2.0                           | GPLv3 / Royalty-free / Commercial                           | MIT / Apache 2.0                                | Apache 2.0                                |
| **Rendering Engine**         | Custom GPU shaders via `blade-graphics` (Metal, Vulkan, GLES/WebGL)                  | Blitz/WGPU native or WebView/DOM           | Skia / FemtoVG / WGPU 30 + Vello                            | System WebView (WKWebView, WebView2, WebKitGTK) | Skia (Skiko) / Android Canvas             |
| **Desktop Platforms**        | macOS, Linux (Wayland/X11), Windows (first-class)                                    | macOS, Linux, Windows                      | macOS, Linux, Windows, Embedded                             | macOS, Linux, Windows                           | macOS, Linux, Windows                     |
| **Web / WASM**               | Yes (`gpui_platform_web`, stable Rust without threads)                               | Yes (first-class WASM/SSR)                 | Yes (WASM + browser decoders)                               | Frontend is web natively                        | Yes (Kotlin/Wasm)                         |
| **Android Mobile**           | **Not production-ready**                                                             | Yes (16 KB page-aligned)                   | Yes (native Android insets)                                 | Yes (Android + capability ACLs)                 | **First-class**                           |
| **Built-in Desktop Widgets** | **75+ SemVer 1.0 components** (`DataTable`, `DockArea`, `Diff`, `Editor`, `Command`) | Growing ecosystem / HTML+CSS               | Native widget library (`.slint` DSL)                        | Full Web/React/Tailwind ecosystem               | Material 3 / Jewel                        |
| **Accessibility**            | AccessKit (`0.25.2+`), ARIA roles/states, RTL, 13 locales                            | AccessKit / DOM native                     | AccessKit / platform native                                 | Browser-native DOM a11y                         | Platform native                           |
| **UI Test Automation**       | `#[gpui_kit::test]` + `gpui_kit::driver` (real windows, no cursor hijack)            | Playwright (web) / unit tests              | `slint-testing`                                             | WebDriver / Playwright                          | Compose UI Test                           |
| **Primary Risk**             | Pre-1.0 `gpui` core churn (`=0.3.0` exact pin), Rust 1.100 MSRV, no Android          | Alpha/rapidly moving Blitz native renderer | `.slint` DSL boundary & licensing review for commercial use | WebView memory/consistency & iframe IPC surface | JVM/Kotlin toolchain split from Rust core |

## Concrete Implications for `developing-today/code`

1. **`Launchpad` (Desktop Workspace / Control Plane):** `GPUI 0.3.0 + GPUI Kit 1.0.0` is an exceptionally strong fit for a high-density, keyboard-first desktop launcher/workspace. `DockArea`, `DataTable` (multi-sort + frozen rows), `Command` palette, `Settings`, `Diff`, and `LiveRegion` map directly onto multi-repo / patch-lane / homelab operations without shipping Chromium. `gpui_kit::driver` also enables deterministic headless/window-level CI checks without moving the host cursor.
2. **`id` (Identity & Cross-Device Client):** Because `id` requires first-class **Android** support alongside desktop, GPUI should **not** replace our Android UI track. If `id` splits into a shared Rust core (`id-core`) with thin platform shells, GPUI Kit 1.0.0 is viable for the desktop shell while Compose Multiplatform or Slint/Tauri/Dioxus handles Android.
3. **Dependency & Upgrade Discipline:** If we prototype with GPUI Kit, pin `gpui-kit = "~1.0"` initially, interact through `gpui-kit` facade re-exports rather than mixing direct `gpui` versions, verify our Nix/Rust toolchain meets the **Rust 1.100** MSRV, and disable `x11` on Wayland-only Linux builds or `bundled` icons if we ship custom SVGs.

## Related Research in This Catalog

- [Dioxus 0.7 to 0.8-alpha (2025–2026): Subsecond Rust Hot-Patching, Blitz/WGPU Native, WASM Split, and Android 16 KB](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
- [Slint 1.16 to 1.18 (2026): Rust Declarative UI, WGPU 30, Vello Renderer, WASM Browser Decoders, and Android Insets](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
- [Tauri 2 Cross-Platform Desktop & Android (2025–2026): Capability ACLs, Streaming IPC Channels, and Iframe Security Caveats](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md)
- [Compose Multiplatform 1.13 & Kotlin 2.5 WASM vs. Dioxus 0.8 and Slint 1.18 for `id` Android](./compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026.md)
- [Vercel Labs Zero Native Zig WebView vs. Dioxus 0.8-alpha4, Slint 1.17, and Tauri for `id` and `Launchpad`](./vercel-labs-zero-native-zig-webview-vs-dioxus-08-alpha4-slint-117-and-tauri-for-id-and-launchpad-2026.md)

## Sources

- Nathan Sobo, _GPUI Has Its Own Repository_, Zed Blog (December 9, 2026): https://zed.dev/blog/gpui-own-repository
- GPUI Kit Release Notes (`v0.8.0` – `v1.0.0`, December 14, 2026): https://gpui-kit.com/releases
- Abdalrohman, _OpenCode Ditched Electron for Its Own Rust UI Framework — Should Anyone Trust Rune?_, dev.to (December 2026): https://dev.to/abdalrohman/opencode-ditched-electron-for-its-own-rust-ui-framework-should-anyone-trust-rune-2m3g
- r/rust community thread on GPUI architecture & `blade-graphics` fork discussion (December 2026): https://www.reddit.com/r/rust/comments/1pl9lz0/gpui_fork/

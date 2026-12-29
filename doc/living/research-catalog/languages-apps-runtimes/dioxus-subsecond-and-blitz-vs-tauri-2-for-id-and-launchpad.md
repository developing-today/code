# `Dioxus 0.7/0.8` (`Subsecond` + `Blitz`) vs. `Tauri 2` for `id` and `Launchpad`

- **Status**: `r2` (Deep Research Article)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-02-27`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Dioxus 0.7 to 0.8-alpha: Subsecond Hot-Patching, Blitz WGPU Native, WASM-Split & Android 16 KB](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [Tauri 2 Cross-Platform Desktop & Android: Capability ACLs, Streaming IPC & Iframe Security](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md)
  - [Tauri 2 Capability ACLs vs. Native Kotlin + UniFFI for `id` Android](./tauri-2-capability-acls-vs-native-kotlin-uniffi-for-id-android.md)
  - [Android 16 KB Alignment CI Gate for `id` and `Roc Arcade`](./android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)
  - [Bevy Subsecond ECS Hot-Patching Workflow](../software-tools/bevy-subsecond-ecs-hotpatching-workflow.md)

## Overview & Architectural Fork

Comparing **Dioxus `0.7` / `0.8`** (`Subsecond` binary hot-patching, `WASM-Split`, and the `Blitz` native HTML/CSS renderer) against **Tauri 2** is not a simple framework rivalry—historically, Dioxus Desktop itself builds on Tauri's `tao` (windowing) and `wry` (system WebView) crates ([Dioxus 0.7 Release Blog](https://dioxuslabs.com/blog/release-070/); [Tauri & Dioxus Architecture Discussion](https://www.reddit.com/r/rust/comments/1hhwfdn/is_tauri_good/)). The real architectural split for `id`, `Launchpad`, and `Super` is threefold:

1. **Dev-Loop Velocity**: Adopting **`Subsecond`** (standalone binary hot-patching via `dx serve`) independently of Dioxus's UI layer.
2. **Rendering Engine**: System **OS WebView** (`Tauri 2` / `Dioxus Desktop`) vs. **`Blitz`** (a modular Rust HTML/CSS engine built on `Stylo`, `Taffy`, `Parley`, `anyrender`/Vello/Skia, `winit`, and `AccessKit`, with _no_ embedded JS runtime) ([DioxusLabs/blitz GitHub](https://github.com/dioxuslabs/blitz)).
3. **Rich-Text & Mobile Readiness**: Supporting complex JS-ecosystem editors (ProseMirror / Tiptap) and production Android/iOS packaging (IME, accessibility, 16 KB `.so` alignment, APK footprint).

## Head-to-Head Architecture & Capability Matrix

| Dimension                    | `Dioxus 0.7/0.8` (WebView Mode)                          | `Dioxus Native` (`Blitz` + `wgpu`/`Vello`)                                        | `Tauri 2` (OS WebView + Rust Core)                                    |
| :--------------------------- | :------------------------------------------------------- | :-------------------------------------------------------------------------------- | :-------------------------------------------------------------------- |
| **Rendering Stack**          | OS WebView (`wry` / `tao`) driven by Rust VirtualDom     | `Stylo` (CSS) + `Taffy` (layout) + `Parley` (text) + `anyrender` (Vello/Skia/CPU) | OS WebView (`WebView2`, `WKWebView`, `WebKit2GTK`, Android WebView)   |
| **JavaScript / ProseMirror** | Supported via JS interop, though Rust-first ergonomics   | **No built-in JS engine** (HTML/CSS + Rust events only)                           | First-class native JS/TS frontend (ProseMirror, CodeMirror, xterm.js) |
| **Hot-Reloading**            | **`Subsecond`** binary hot-patching (Web/Desktop/Mobile) | **`Subsecond`** binary hot-patching                                               | Frontend Vite/HMR instant; Rust core requires full recompile/restart  |
| **Desktop Footprint**        | Small binary + OS WebView RSS                            | ~12 MB stripped macOS binary (demo); ~60–100 MB RAM with 4K GPU buffers           | ~2–10 MB installer; OS WebView process RSS varies by platform         |
| **Mobile (Android/iOS)**     | Supported via `dx` CLI                                   | Beta (`winit` + Android builds in repo)                                           | Mature Android/iOS targets + plugin & capability ACL ecosystem        |
| **Accessibility & IME**      | Inherited from OS WebView                                | `AccessKit` + `winit` (evolving; beta gaps remain)                                | Inherited from OS WebView (mature IME, screen readers, spellcheck)    |

## Deep Answers to `r2` Open Questions

### 1. Standalone `Subsecond` Hot-Patching Outside Dioxus

**Yes.** Dioxus `0.7` explicitly engineered **`Subsecond`** to work across Web (Wasm), Desktop (macOS, Linux, Windows), and mobile (iOS, Android) _and_ to be usable outside the Dioxus UI framework (for example, in Bevy or standalone Rust web/game hosts driven by `dx serve`) ([Dioxus 0.7 Release Blog](https://dioxuslabs.com/blog/release-070/); [Dioxus v0.7.0 Release Notes](https://newreleases.io/project/github/DioxusLabs/dioxus/release/v0.7.0)). That means `Launchpad` and `Roc Arcade` Rust hosts can adopt `Subsecond` for sub-second function-body patching during development without migrating UI stacks away from Tauri 2, Bevy, or SDL3.

### 2. Android APK Size & Mobile Packaging (`Dioxus` vs. `Tauri 2`)

- **Shared WebView Advantage**: Both `Tauri 2` and `Dioxus` (WebView mode) avoid bundling Chromium (unlike Electron's ~100–130 MB+), delegating rendering to Android System WebView ([Building Desktop Apps With deno desktop — 2026 Comparison](https://blog.openreplay.com/build-desktop-apps-deno-desktop/)).
- **WASM-Split Context**: `WASM-Split` primarily shrinks _browser_ initial download payloads by lazy-loading route chunks in Web builds; on native Android APKs, the Rust core compiles to native `aarch64`/`armv7` `.so` libraries rather than Wasm, so APK size is governed by stripped native Rust symbols, `rustls`/crypto/sync crates, and bundled JS/CSS assets—making `Tauri 2` and `Dioxus` WebView APKs broadly comparable (typically single-digit to low-double-digit MB per ABI), while `Blitz` adds `Stylo` + `Vello`/`wgpu` native code (~12 MB stripped on macOS per Blitz's author slides) ([Blitz Web Engines Hackfest Slides](https://webengineshackfest.org/2024/slides/blitz_a_truly_modular_hackable_web_renderer_by_nico_burns.pdf)).
- **Android 16 KB Page Alignment**: Both stacks compile Rust `.so` binaries that must pass our 16 KB ELF `PT_LOAD` alignment gate for Android 15+ Play Store compliance.

### 3. `Blitz` CSS, IME & Accessibility Gaps Blocking Rich-Text Editing

Inspecting `DioxusLabs/blitz` (`README.md` and `AGENTS.md`, December 2026) confirms Blitz is still **beta** ("usable for making apps if you are an early adopter and willing to live on the bleeding edge") with concrete blockers for an `id`-class ProseMirror rich-text editor ([DioxusLabs/blitz GitHub](https://github.com/dioxuslabs/blitz); [blitz/AGENTS.md](https://github.com/DioxusLabs/blitz/blob/main/AGENTS.md)):

- **No JS Engine / No `contenteditable` Ecosystem**: Blitz intentionally omits JavaScript. Running ProseMirror, Tiptap, or collaborative Yjs/Loro web editor plugins is impossible inside Blitz without embedding a separate JS runtime or writing a custom pure-Rust rich-text editor on `Parley`.
- **Layout & Invalidation Edge Cases**: `blitz/AGENTS.md` documents explicit engine constraints—including **no CSS 2.1 block-in-inline split** (an inline box containing blocks lays out as a block), manual `read_by_layout` attribute invalidation whitelists in `mutator.rs`, and quarantined Web Platform Tests (WPT) for unsupported features ([blitz/AGENTS.md](https://github.com/DioxusLabs/blitz/blob/main/AGENTS.md)).
- **GPU/Memory Realism & Renderer Maturity**: While `anyrender` supports pluggable Vello (`wgpu`), Skia, and headless `cpu-softbuffer` backends, Blitz's author noted in late 2026 that realistic 4K double/triple-buffered RGBA surfaces still put modern GPU app RAM around **60–100 MB** rather than single-digit MB, and Vello compute-shader maturity still trails mature browser compositors ([Blitz vs Vello — LibHunt / Author HN Notes, Nov–Dec 2026](https://www.libhunt.com/compare-DioxusLabs--blitz-vs-vello)).

## Failure Modes & Operational Trade-Offs

1. **Tauri 2 Linux `WebKit2GTK` Drift**: Tauri 2's biggest desktop pain point is platform WebView inconsistency—Windows (`WebView2`) and Android are Chromium-backed, macOS/iOS use `WKWebView`, and Linux `WebKit2GTK` frequently exhibits scrolling, transparency, and CSS/WebGPU parity bugs ([Reddit r/rust Tauri WebView Trade-offs 2026](https://www.reddit.com/r/rust/comments/1sk2r5j/hate_towards_tauri_compared_to_native_frameworks/)).
2. **Dioxus `0.x` API Churn & Git-Pin Friction**: Using bleeding-edge `dioxus-native` / `blitz` requires pinning specific git commits (`dioxus-native = { git = ... }`) and matching sub-crate versions (`dioxus-html`, `dioxus-signals`, `dioxus-router`), raising maintenance cost vs. Tauri 2's stable `2.x` release line ([DioxusLabs/blitz GitHub](https://github.com/dioxuslabs/blitz)).
3. **Subsecond Patching Limits**: Binary hot-patching excels at function-body/UI tweaks, but struct layout changes, trait-impl additions, or ABI boundary edits still trigger a full rebuild.

## Evidence Boundaries: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - `Subsecond` (shipped in Dioxus `0.7`) supports Web (Wasm), Desktop, and Mobile and is designed to work outside Dioxus ([Dioxus 0.7 Release Blog](https://dioxuslabs.com/blog/release-070/); [Dioxus v0.7.0 Release Notes](https://newreleases.io/project/github/DioxusLabs/dioxus/release/v0.7.0)).
  - `Blitz` composes `Stylo`, `Taffy`, `Parley`, `html5ever`, `anyrender` (Vello/Skia/CPU `cpu-softbuffer`), `winit`, `AccessKit`, and `Muda`, remains in beta, omits JS, and lacks CSS 2.1 block-in-inline splitting ([DioxusLabs/blitz GitHub](https://github.com/dioxuslabs/blitz); [blitz/AGENTS.md](https://github.com/DioxusLabs/blitz/blob/main/AGENTS.md)).
  - Tauri 2 uses OS WebViews (`WebView2`, `WKWebView`, `WebKit2GTK`, Android WebView) and ships production desktop + Android/iOS targets ([Building Desktop Apps With deno desktop — 2026 Comparison](https://blog.openreplay.com/build-desktop-apps-deno-desktop/)).
- **Author / Benchmark Claims**:
  - Blitz's author reported ~12 MB stripped macOS binary size (vs. ~98 MB Servo, ~130 MB Electron) and ~60–100 MB realistic base RAM with 4K GPU surfaces; Deno's 2026 comparison cites Tauri WebView desktop bundles at ~2–10 MB ([Blitz Web Engines Hackfest Slides](https://webengineshackfest.org/2024/slides/blitz_a_truly_modular_hackable_web_renderer_by_nico_burns.pdf); [Blitz Author Notes Dec 2026](https://www.libhunt.com/compare-DioxusLabs--blitz-vs-vello)).
- **Speculation & Open Benchmarks**:
  - Exact side-by-side Android `.aab`/`.apk` sizes, cold-start times, and IME composition behavior for an `id` ProseMirror shell in `Tauri 2` vs. `Dioxus 0.8` WebView remain to be measured on a physical Android 15/16 device.

## Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (Rich ProseMirror Document Editor)**: **Stay on `Tauri 2` (or native WebView + Rust core)** for desktop/mobile shells that host ProseMirror. `Blitz` is disqualified for `id`'s primary editor until JS or a native `Parley` rich-text editor with full IME/accessibility parity exists.
- **`Launchpad` & `Super` (Companion Dashboards & Log/Status Panes)**: Strong candidates for **Dioxus `0.7/0.8`** (WebView mode today, evaluating `Blitz` later for non-JS static/metrics panes) and immediate candidates to test **standalone `Subsecond`** (`dx serve`) for faster Rust dev loops.
- **`Roc` (ROC Arcade Hosts)**: Evaluate **standalone `Subsecond`** for live-patching Rust game/host code during iteration without adopting Dioxus's DOM/CSS layer.
- **`Fleet`**: Indirect—`Fleet` admin/status tools benefit from sharing one Rust core across web (Wasm) and lightweight desktop companion shells.

## Primary Citations

1. [Dioxus 0.7 Release Announcement (`Subsecond` & `Dioxus Native`)](https://dioxuslabs.com/blog/release-070/)
2. [DioxusLabs/dioxus `v0.7.0` Release Notes](https://newreleases.io/project/github/DioxusLabs/dioxus/release/v0.7.0)
3. [`DioxusLabs/blitz` GitHub Repository (Architecture & Beta Status)](https://github.com/dioxuslabs/blitz)
4. [`DioxusLabs/blitz/AGENTS.md` (Engine Gotchas, WPT & Headless CPU Renderer)](https://github.com/DioxusLabs/blitz/blob/main/AGENTS.md)
5. [Blitz — A Truly Modular, Hackable Web Renderer (Nico Burns, Web Engines Hackfest)](https://webengineshackfest.org/2024/slides/blitz_a_truly_modular_hackable_web_renderer_by_nico_burns.pdf)
6. [Blitz vs. Vello — Author Architecture & RAM Notes (Nov–Dec 2026)](https://www.libhunt.com/compare-DioxusLabs--blitz-vs-vello)
7. [Building Desktop Apps With deno desktop — Tauri 2 Bundle & Mobile Comparison (Sep 2026)](https://blog.openreplay.com/build-desktop-apps-deno-desktop/)
8. [Memory Optimization Across Tauri, Dioxus, Compose & Flutter (`version-fox/vfox-plus#11`, Oct 2026)](https://github.com/version-fox/vfox-plus/issues/11)

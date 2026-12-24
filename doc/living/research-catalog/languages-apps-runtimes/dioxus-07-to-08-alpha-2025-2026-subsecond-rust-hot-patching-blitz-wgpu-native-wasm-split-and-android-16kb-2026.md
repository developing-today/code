# Dioxus (`0.7.0`–`0.7.12` & `0.8.0-alpha`, 2025–2026): `Subsecond` Live Rust Hot-Patching, `Blitz` WGPU Native Renderer, `WASM-Split`, and Android 16 KB Packaging

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [dioxus-subsecond-and-blitz-vs-tauri-2-for-id-and-launchpad.md](./dioxus-subsecond-and-blitz-vs-tauri-2-for-id-and-launchpad.md)
  - [android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md](./android-16kb-page-size-enforcement-2025-2027-ndk-r28-elf-pt-load-relro-alignment-and-rust-zig-so-packaging-2026.md)
  - [rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md](./rust-190-to-192-2025-2026-default-rust-lld-linker-on-x86-64-linux-cargo-workspace-publish-and-macos-x86-tier-2-demotion-2026.md)

## 1. Architecture & 2025–2026 Breakthroughs

**Dioxus** is a cross-platform Rust UI and fullstack application framework targeting Web (Wasm DOM + SSR), Desktop, and Mobile (Android/iOS) from a single reactive RSX/signals codebase ([Dioxus 0.7 Release](https://dioxuslabs.com/blog/release-070/); [DioxusLabs/dioxus](https://github.com/dioxuslabs/dioxus)). Between **Dioxus `0.7.0`** (September 2025), the **`0.7.12`** maintenance line, and **`0.8.0-alpha.4`** (2026), Dioxus introduced four major runtime/toolchain innovations ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)):

1. **`Subsecond` Live Rust Binary Hot-Patching**: Working in tandem with `dx serve`, `Subsecond` hot-patches modified Rust functions (`subsecond::call` sites) **inside a running binary without restarting or losing application state**. Crucially, `Subsecond` is framework-agnostic—by late 2025/2026 it was already integrated into **Bevy**, **Iced**, and **Ratatui** ([Dioxus 0.7 Release](https://dioxuslabs.com/blog/release-070/)). Maintenance releases in 2026 fixed Wasm hot-patching `"table index is out of bounds"` under `v0` symbol mangling (`#6213`) and compatibility with `wasm-bindgen >= 0.2.128` (`#5843`) ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)).
2. **`Dioxus Native` & `Blitz` (`0.3.0-beta.6`)**: A modular **WGPU-based native HTML/CSS renderer** (`Blitz`) that renders Dioxus apps directly on the GPU **without embedding a system WebView**. `0.8-alpha` upgraded Native to `Blitz 0.3.0-beta.6` (`#6153`), added `onresize` (`#6152`) and pointer capture (`MountedData::set_pointer_capture` / `release_pointer_capture`, `#6121`), and fixed a memory leak where removed nodes were never freed (`#5911`) ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)).
3. **`WASM-Split` Route-Based Code Splitting**: Adding `wasm_split` to routes tells `dx` to split a monolithic `.wasm` bundle into lazy-loaded chunks fetched on navigation ([Dioxus 0.7 Release](https://dioxuslabs.com/blog/release-070/)).
4. **Fullstack Axum Rebuild & `0.8` Crate Decoupling**: `0.7` rebuilt Server Functions directly around `Axum` (adding WebSockets and structured HTTP error codes). `0.8-alpha` split the renderer-agnostic `dioxus-core` facade from `dioxus-vdom` (`#6021`, `#6024`), extracted `dioxus-timers` (`#6162`), sped up `asset!()` const evaluation by **`~13x`** per asset (`#6111`), restored static `musl` Linux CLI binaries (`#6052`), and fixed Cargo `build.build-dir` / shared-target worktree clobbering (`#6137`, `#6140`) ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)).

## 2. Android, Mobile & Wasm Implications

- **Android 16 KB Page Alignment Built In**: `dx` links Android `.so` libraries with **16 KB ELF page alignment** (`#6051`), directly addressing Google Play's Android 15/16 enforcement without manual linker-script patches ([Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)).
- **Android/iOS Bundling & JNI**: `dx serve --platform android` builds APKs/IPAs, supports full project customization via `Dioxus.toml`, and allows direct JNI / Objective-C calls alongside either WebView or experimental WGPU/Skia (`Blitz`) rendering ([DioxusLabs/dioxus](https://github.com/dioxuslabs/dioxus)).
- **WebAssembly Footprint**: Project docs report a minimal "hello world" Wasm bundle around `~50 KB`, with `WASM-Split` reducing initial load for multi-route apps and `#5736` resolving a `wasm-opt` `SIGABRT` during binary stripping ([DioxusLabs/dioxus](https://github.com/dioxuslabs/dioxus); [Dioxus Releases](https://github.com/dioxuslabs/dioxus/releases)).

## 3. Design Trade-Offs & Failure Modes

- **`Blitz` Immaturity**: Maintainers and community reviewers note that `Blitz` / `Dioxus Native` remains alpha/beta—certain CSS layouts and DOM events are still incomplete, and there is no cross-renderer imperative escape hatch (like `web_sys`/JS on web) yet ([r/rust Dioxus 0.7 Discussion](https://www.reddit.com/r/rust/comments/1oku64p/release_dioxus_v070_dioxuslabsdioxus/)).
- **Single-Crate `cfg` Ergonomics**: Mixing `web` and `server` targets in one crate via Cargo feature flags can trigger subtle conditional-compilation friction compared to clean client/server workspace crates (though `dx serve @client @server` now supports multi-package workspaces).
- **Component Registry Drift (`0.7` vs `0.8`)**: `0.8-alpha` encountered registry branch skew where `dx components add` pulled `0.7`-targeted primitives until pinned to branch-aware defaults (`#6160`).

## 4. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: `Dioxus 0.7.0` (Sep 2025) through `0.7.12` and `0.8.0-alpha.4` release notes (`Subsecond`, `Blitz 0.3.0-beta.6`, `WASM-Split`, Android 16 KB `#6051`, `v0` mangling Wasm hot-patch fix `#6213`, `13x` `asset!()` speedup `#6111`, worktree target-dir fix `#6140`).
- **Project Claims**: `~50 KB` hello-world Wasm size and "fastest way to build native mobile apps with Rust" are self-reported in Dioxus README/blog; real-world app sizes with routing, TLS, and CRDTs will be significantly larger.
- **Speculation / Open Questions**: Whether `Blitz` reaches production CSS/accessibility parity in `0.8` stable enough to displace Tauri 2 WebView shells for rich text editors (`ProseMirror`).

## 5. Relevance to `id`, `Launchpad`, `Super`, and `Roc Arcade`

- **Immediate Win (`Subsecond` Alone)**: Even without adopting Dioxus UI, `Subsecond` + `dx serve` can hot-patch Rust code in **Bevy / Iced / Ratatui** dev loops—cutting inner-loop iteration times on `Launchpad`, `Super`, or `Roc Arcade` Rust hosts.
- **App Shell Trade-Off**: For `id` (which relies on ProseMirror / web-rich editing), `Tauri 2` or `Dioxus WebView` remains safer than `Blitz` today, while `Dioxus 0.8` + `Android 16 KB` alignment makes a unified Rust+Web+Android shell increasingly viable.
- **Next Step**: Compare `Dioxus 0.7/0.8` (`Subsecond` + `Blitz`/WebView) against `Tauri 2` for `id` and `Launchpad` in [dioxus-subsecond-and-blitz-vs-tauri-2-for-id-and-launchpad.md](./dioxus-subsecond-and-blitz-vs-tauri-2-for-id-and-launchpad.md).

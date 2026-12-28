# Leptos (`0.8`–`0.9.0-rc2`, 2025–2026): Stable Deref Signals, Islands, XSS/Axum Hardening, and Wasm SSR vs. Dioxus, GPUI & Slint for `id` and `Launchpad`

- **Status**: `r2` (Deep Dive)
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md](./gpui-030-standalone-and-gpui-kit-100-dec-2026-rust-gpu-ui-blade-graphics-accesskit-vs-dioxus-slint-and-tauri-for-id-and-launchpad-2026.md)
  - [slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
  - [tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md](./tauri-2-cross-platform-desktop-and-android-2025-2026-capability-acls-streaming-ipc-channels-and-iframe-security-caveats-2026.md)
  - [cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md](./cloudflare-workers-rs-08-to-09-and-wasm-bindgen-2026-panic-unwind-abort-recovery-emscripten-and-workerd-abi-2026.md)
  - [binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md](./binaryen-wasm-opt-version-125-to-134a-wasm-30-stack-switching-wide-arithmetic-fp16-simd-and-wasm-split-2026.md)

## 1. Architecture & 2025–2026 Evolution (`0.8.x` -> `0.9.0-rc2`)

**Leptos** is Rust's leading full-stack **web-first** reactive framework: fine-grained signals (`reactive_graph`) with no virtual DOM, typed `tachys` HTML rendering, isomorphic SSR + streaming out-of-order `Suspense`, partial-hydration **Islands**, and `#[server]` RPC functions integrated with `axum` or `actix-web` ([leptos-rs/leptos Releases](https://github.com/leptos-rs/leptos/releases), [Leptos Cargo.toml](https://github.com/leptos-rs/leptos/blob/main/Cargo.toml)).

Across `0.8` (up to `0.8.23`) and the **`0.9.0-rc1` / `0.9.0-rc2`** release candidates in late 2026, Leptos prioritized ergonomics on **stable Rust**, Wasm binary-size hygiene, and a major server/HTML security hardening pass while keeping most `0.8` application code source-compatible ([leptos-rs/leptos Releases](https://github.com/leptos-rs/leptos/releases)):

- **Stable Rust Deref-Based Signal Call Syntax (`#4654`, `#4617`)**: Adopted deref-based function-call syntax on **both stable and nightly Rust**, eliminating the long-standing ergonomic penalty where clean `signal()` invocation required nightly `Fn` trait features.
- **Rust Edition 2024 & Ecosystem Upgrades (`#4717`, `#4237`)**: Upgraded the workspace to **Rust Edition 2024**, `axum 0.8`, and `serde_qs 1.0`, removed unused unstable `FromWasmAbi` bounds (`#4741`), and stopped forcing `axum` middleware next-state to `()` (`#4653`).
- **Wasm Binary-Size & Lazy-Hydration Fix (`#4438`)**: Disabled lazy-hydration machinery automatically when lazy-loading is not enabled, removing unnecessary Wasm size overhead on standard hydrated apps.
- **Server-Fn & SSR Ergonomics (`#4249`, `#4536`, `#4594`, `#4716`)**: Allowed customizing HTTP status codes and `Content-Type` on server-function error responses, specifying default client types in `server_fn_macro`, and fixed out-of-order SSR template sync chunk ordering.
- **Major Security Hardening Wave (`#4730`, `#4747`, `#4739`, `#4718`–`#4725`)**:
  - Fixed **HTML-injection (XSS) sinks** across `tachys`, `leptos_macro`, and `hydration_context` (`#4730`, `#4747`).
  - Hardened `leptos_axum` integrations against **panics, information leaks, path traversal, and resource leaks** (`#4739`), added WebSocket forwarding back-pressure (`#4725`), and eliminated panics on malformed multipart `Content-Type` headers (`#4718`) and invalid path bytes in error responses (`#4724`).

## 2. Design Trade-Offs, Failure Modes & `0.9.0-rc2` Rough Edges

- **Active Late-2026 `0.9.0-rc2` Bugs to Track Before Pinning**:
  1. **`OnceResource` Read-While-Loading Panic (`#5084`, Dec 22, 2026)**: Reading a `OnceResource` at the moment it finishes loading triggers a panic (reproduced on both `0.8.23` and `0.9.0-rc2`) ([leptos#5084](https://github.com/leptos-rs/leptos/issues/5084)).
  2. **Hydration Flag Override (`#5064`, Dec 10, 2026)**: `RenderFlags::hydrate == false` can be overridden by nested elements during SSR (`0.9.0-rc2`) ([leptos#5064](https://github.com/leptos-rs/leptos/issues/5064)).
  3. **Islands Router `<head>` Navigation Bug (`#4988`, Nov 2, 2026)**: Client navigation in `islands-router` between pages with differing `<head>` metadata exhibits breakage across both `0.8.23` and `0.9.0-rc1` ([leptos#4988](https://github.com/leptos-rs/leptos/issues/4988)).
- **Compile Times vs. JS/TS Iteration Speed**:
  - Full Rust rebuilds for `cargo-leptos` SSR + Wasm bundles commonly take **30–90 seconds** vs. sub-second JS/TS HMR ([Rustify Leptos 2026](https://rustify.rs/articles/rust-leptos-fullstack-web-2026)); mitigating this in CI/dev requires `wild`/`mold`, `sccache`, and workspace crate splitting.
- **Wasm Payload Size & Compression Discipline**:
  - Typical hydrated Leptos Wasm payloads land around **~100–280 KB gzipped** (higher uncompressed; Brotli/gzip via `tower-http` cuts ~500 KB uncompressed down to ~120–150 KB, and `wasm-opt -O3` trims another 20–40%) ([Rustify Leptos vs Dioxus 2026](https://rustify.rs/articles/leptos-vs-dioxus-rust-frontend-2026), [Rustify Cloudflare Workers 2026](https://rustify.rs/articles/rust-cloudflare-workers-edge-2026)). Islands architecture restricts Wasm hydration to interactive subtrees, which can cut client Wasm dramatically on content-heavy pages.
- **Platform Scope Boundary (Web-First, Not Native Mobile)**:
  - Unlike Dioxus, Slint, or GPUI, Leptos targets the browser DOM/Wasm exclusively; desktop or Android packaging requires wrapping it in a WebView host such as **Tauri 2** (inheriting WebView memory/startup overhead and iframe/ACL boundaries).

## 3. Comparison Matrix: Leptos `0.9` vs. Dioxus `0.8`, Slint `1.18`, GPUI `0.30` & Tauri `2`

| Framework                  | Primary Target                 | Rendering Model                                   | SSR & Islands                                     | Best Fit in `developing-today/code`                                                                              |
| -------------------------- | ------------------------------ | ------------------------------------------------- | ------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **Leptos `0.8`–`0.9-rc2`** | Web (Browser Wasm + Rust SSR)  | Fine-grained signals, no VDOM, native DOM         | First-class streaming SSR + Islands + `#[server]` | Web-first `Launchpad` / `Super` consoles & SSR portals where Rust shares types with `axum` or Cloudflare Workers |
| **Dioxus `0.7`–`0.8`**     | Web, Desktop, Mobile, TUI      | Signals + RSX + Blitz/wgpu + Subsecond hot-patch  | Basic SSR (no mature Islands parity)              | Single-codebase cross-platform Rust UI tools needing rapid hot-patch iteration                                   |
| **Slint `1.18`**           | Embedded, Desktop, Mobile, Web | Declarative `.slint` + `wgpu`/Vello               | None (client-rendered)                            | Lightweight embedded / desktop / Android shells with strict memory budgets                                       |
| **GPUI `0.30`**            | Desktop (macOS/Linux/Win)      | GPU-accelerated immediate/retained Rust (`blade`) | None                                              | High-FPS desktop developer workbenches (Zed-class latency)                                                       |
| **Tauri `2` + Leptos**     | Desktop & Android (WebView)    | System WebView + Rust IPC/ACLs                    | Optional SSR or static Wasm                       | Thin desktop wrapper when a Leptos web UI already exists                                                         |

## 4. Cross-Platform, Cloudflare Workers & Android Implications

- **Cloudflare Workers (`workerd`)**: Standard `cargo-leptos` targets `axum`/`actix-web` with Tokio, whereas Cloudflare Workers (`workers-rs`) runs single-threaded Wasm (`wasm-bindgen-futures`, no Tokio OS threads, 10 MB compressed Worker limit, 10 ms free / 50 ms paid CPU limit) ([Rustify Cloudflare Workers 2026](https://rustify.rs/articles/rust-cloudflare-workers-edge-2026)). Running Leptos on Cloudflare requires either static CSR/Islands assets on Cloudflare Pages/R2 paired with a `workers-rs` API, or careful `axum`/Wasm adapter wiring without Tokio-only crates.
- **Android**: Leptos is **not** a native Android UI runtime. For `id` Android, keep native Kotlin/Compose + `UniFFI`/`Diplomat` (or Slint/Dioxus if a pure-Rust UI is chosen), rather than embedding a Leptos WebView for primary mobile screens.

## 5. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: All `0.9.0-rc1`/`0.9.0-rc2` PRs (`#4438`, `#4654`, `#4717`, `#4730`, `#4739`, `#4747`, `#4237`, `#4725`) and active Dec 2026 issues (`#4988`, `#5064`, `#5084`) are verified directly from `github.com/leptos-rs/leptos` releases, `Cargo.toml`, and issue tracker.
- **Third-Party Benchmarks / Claims**: The `~1.2M req/s` 4-core SSR claim, `~100–280 KB` gzipped Wasm bundle ranges, and `30–90s` rebuild figures come from third-party Rust web ecosystem comparisons (`rustify.rs`); treat them as directional and measure on real `developing-today/code` crates with `wasm-opt -O3` and Brotli.
- **Speculation / Forward-Looking**: Final `0.9.0` GA date depends on resolving open RC2 hydration/resource issues (`#5084`, `#5064`, `#4988`); wait for `0.9.0` stable (or pin `0.8.23` + security backports) before adopting in production `Launchpad` services.

## 6. Concrete Relevance & Recommendations for `id`, `Launchpad` & `Super`

1. **Use Leptos `0.9` Only for Web-First Rust SSR / Islands Surfaces**:
   - Where `Launchpad` or `Super` needs a web dashboard sharing Rust domain/auth types directly with an `axum` backend, wait for `0.9.0` GA (bringing stable deref signals, Rust 2024, `axum 0.8`, and the `#4730`/`#4739`/`#4747` XSS/Axum hardening) and enable `tower-http` Brotli + `wasm-opt -O3` by default.
2. **Do Not Use Leptos for `id` Native Android or Desktop-First Shells**:
   - Keep `id` Android on native Kotlin + `UniFFI`/`Diplomat` (and evaluate `GPUI`/`Slint`/`Dioxus` for native desktop tools) to avoid WebView/Wasm cold-start and bridge overhead.
3. **Audit Hydration & `OnceResource` Patterns Before Upgrading**:
   - Track `leptos#5084`, `#5064`, and `#4988` before enabling `islands-router` with dynamic `<head>` metadata or `OnceResource` in production.

## 7. Primary Citations

- [GitHub Releases: `leptos-rs/leptos` (`0.9.0-rc1` / `0.9.0-rc2` Changelog & Security PRs)](https://github.com/leptos-rs/leptos/releases)
- [GitHub: `leptos-rs/leptos/Cargo.toml` (`0.9.0-rc2`, `axum 0.8`)](https://github.com/leptos-rs/leptos/blob/main/Cargo.toml)
- [GitHub Issue `leptos#5084`: `OnceResource` panic while finishing load (Dec 22, 2026)](https://github.com/leptos-rs/leptos/issues/5084)
- [GitHub Issue `leptos#5064`: `RenderFlags::hydrate == false` overridden by nested elements (Dec 10, 2026)](https://github.com/leptos-rs/leptos/issues/5064)
- [GitHub Issue `leptos#4988`: `islands-router` `<head>` client navigation bug (Nov 2, 2026)](https://github.com/leptos-rs/leptos/issues/4988)
- [Rustify: Leptos vs Dioxus 2026 (Updated Aug 2026)](https://rustify.rs/articles/leptos-vs-dioxus-rust-frontend-2026)
- [Rustify: Full-Stack Rust Web Development with Leptos in 2026](https://rustify.rs/articles/rust-leptos-fullstack-web-2026)
- [Rustify: Rust on Cloudflare Workers — WebAssembly at the Edge (2026)](https://rustify.rs/articles/rust-cloudflare-workers-edge-2026)

# Starter Synthesis: Compose Multiplatform `1.13` & Kotlin `2.5` Wasm vs. Dioxus `0.8` & Slint `1.18` for `id-android`

- **Slug**: `compose-multiplatform-113-and-kotlin-25-wasm-vs-dioxus-08-and-slint-118-for-id-android-2026`
- **Category**: `languages-apps-runtimes`
- **Lane**: Lane 3 — Languages, Apps & Runtimes
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Compose Multiplatform `1.8`–`1.13.0` & Kotlin `2.2.20`–`2.5.0` Deep Dive](./compose-multiplatform-110-to-113-and-kotlin-2220-to-250-stable-wasm-nav3-hot-reload-and-android-2026.md)
  - [Dioxus `0.7`–`0.8` Alpha](./dioxus-07-to-08-alpha-2025-2026-subsecond-rust-hot-patching-blitz-wgpu-native-wasm-split-and-android-16kb-2026.md)
  - [Slint `1.16`–`1.18`](./slint-116-to-118-2026-rust-declarative-ui-wgpu-30-vello-renderer-wasm-browser-decoders-and-android-insets-2026.md)
  - [Gradle `9.0`–`9.9.2` & AGP `9.0`–`9.4.1`](./gradle-90-to-992-and-agp-90-to-941-configuration-cache-isolated-projects-kotlin-dsl-incremental-and-security-advisories-2026.md)

## Key Takeaways

- **Compose Multiplatform `1.10`–`1.13`** (Stable iOS with default concurrent rendering, Navigation 3, bundled Compose Hot Reload, WebGL interop, AppCDS/AOT desktop startup) + **Kotlin `2.5.0`** (Stable Kotlin/Wasm) make Compose a genuinely viable shared UI layer if Android + iOS parity is the priority.
- **Dioxus `0.8`** (Subsecond Rust hot-patching + Blitz) and **Slint `1.18`** (`wgpu`/Vello) avoid JVM/Gradle overhead and keep the entire stack in Rust, at the cost of smaller native mobile widget ecosystems.
- **Recommendation for `id-android`**: Keep the Rust JNI/UniFFI core decoupled from UI, adopt Navigation 3 + Compose Hot Reload for fast Android iteration, and reserve Rust-native UI (`Dioxus`/`Slint`) for desktop/embedded/arcade shells.

## Open Gaps

- Benchmark `id-android` JNI startup latency under Gradle `9.3+` + Kotlin `2.3.20`/`2.5.0` + R8 full mode.

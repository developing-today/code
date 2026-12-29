# `cargo-ndk` & Android Rust Cross-Compilation Toolchains

- **Status:** `r2 — Promoted Deep Research Article`
- **Category:** `software-tool`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](../topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md), [`oboe-aaudio-android-low-latency-audio.md`](oboe-aaudio-android-low-latency-audio.md)
- **Last Updated:** `2026-12-28`
- **Next Refresh:** `2027-03-28`

## 1. Overview & Toolchain Landscape

Cross-compiling Rust `cdylib` libraries or pure-Rust native apps for Android requires coordinating four moving parts: `rustc` target stdlibs (`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`), the Android NDK Clang/LLD linker and Bionic sysroot, `cc-rs` C/C++ build-script environment variables, and APK/AAB packaging (`jniLibs/<abi>/`, `AndroidManifest.xml`, `zipalign`, and signing).

Three primary workflows dominate the Rust-on-Android ecosystem:

1. **`cargo-ndk` (`bbqsrc/cargo-ndk`):** A lightweight Cargo subcommand that discovers the Android NDK (`ANDROID_NDK_HOME` or Android Studio's default location), configures per-ABI Clang linkers and `cc-rs` environment variables, compiles `cdylib` targets, and writes `.so` outputs directly into Gradle's `jniLibs/<abi>/` layout.
2. **`xbuild` (`rust-mobile/xbuild`, CLI `x`):** An all-in-one cross-platform packager (successor to `cargo-apk`) that compiles Rust crates, generates manifests, packs/signs APKs natively in Rust, interacts with `adb`, and delegates AAB packaging to a generated Gradle project (`Play Asset Delivery` `baseAssets` support).
3. **Nix `androidenv` + Gradle / `cargo-ndk`:** Pinned, reproducible Nix derivations supplying exact NDK (`r28+`), Android SDK Build Tools, and Rust targets so local dev shells and CI runners share bit-for-bit identical cross-compilers.

## 2. Architecture, Mechanics & Toolchain Comparison

| Dimension                             | `cargo-ndk` + Gradle                                                                                                                                                                                                          | `xbuild` (`rust-mobile/xbuild`)                                                                                                       | Nix `androidenv` + `cargo-ndk`                                                                      |
| :------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------------- |
| **Primary Role**                      | Compiles Rust `.so` libraries into `jniLibs/<abi>/` for an existing Kotlin/Java/Gradle project                                                                                                                                | Full Rust-centric APK/AAB packaging, icon/asset bundling, signing, and `adb` runner (`x run --device adb:<id>`)                       | Reproducible declarative NDK/SDK/Rust toolchain provisioning feeding `cargo-ndk` + Gradle           |
| **NDK & API Level Wiring**            | Auto-detects NDK or honors `ANDROID_NDK_HOME`; exports `CARGO_NDK_ANDROID_PLATFORM`, `CARGO_NDK_ANDROID_TARGET`, `CARGO_NDK_OUTPUT_PATH`, `CARGO_NDK_SYSROOT_PATH`, `CARGO_NDK_SYSROOT_TARGET`, `CARGO_NDK_SYSROOT_LIBS_PATH` | Sets SDK/API level via version-suffixed `--target` triples (compiles native code against `min_sdk`, not `target_sdk`, per 2025 fixes) | Explicitly pins NDK revision (`r28+` for default `16 KB` alignment) and build-tools in `flake.lock` |
| **AAB / Play Store Packaging**        | Native Android Gradle Plugin (`AGP 8.5.1+`) produces `16 KB`-ZIP-aligned AABs and strips release `.so`s                                                                                                                       | Generates a Gradle build under the hood for AABs (`x` defers AAB complexity to Gradle)                                                | Full AGP `8.5.1+` AAB pipeline with deterministic CI caching                                        |
| **IDE / `rust-analyzer` Integration** | `cargo ndk-env` (`--json` or shell `source <(cargo ndk-env)`) exports exact env vars for `rust-analyzer`                                                                                                                      | Managed via `manifest.yaml` + `x` CLI                                                                                                 | `nix develop` shell hooks expose NDK/Clang env vars automatically                                   |
| **`libc++_shared.so` Handling**       | Copied in `build.rs` using `CARGO_NDK_SYSROOT_LIBS_PATH` + `CARGO_NDK_OUTPUT_PATH` + `CARGO_NDK_ANDROID_TARGET`                                                                                                               | Managed by `xbuild` packaging logic                                                                                                   | Explicit copy or static `c++_static` when only a single `.so` is loaded                             |

### Key `cargo-ndk` Mechanics

- **Invocation:** `cargo ndk -t armeabi-v7a -t arm64-v8a -o ./jniLibs build --release` builds each requested ABI and stages the `.so` files directly into Android's `jniLibs/<abi>/` tree.
- **`16 KB` Page-Size Alignment:** With **NDK r28+**, Clang/LLD links `16 KB`-aligned `PT_LOAD` segments (`0x4000`) by default; on **NDK r27**, pass `-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384` via `RUSTFLAGS` (scoped to `aarch64-linux-android` and `x86_64-linux-android`).
- **Symbol Stripping & Crash Symbolication:** Modern `AGP 8.5.1+` automatically strips native `.so` libraries packaged into the APK/AAB. Keeping unstripped `.so` files in Cargo's `target/<triple>/release/` output (which Cargo strips by default since Rust 1.77 unless debuginfo is preserved) allows `ndk-stack` and Play Console native crash symbolication while users download only stripped binaries.

## 3. Trade-Offs & Operational Failure Modes

### Trade-Offs

- **`cargo-ndk` + Gradle vs. `xbuild`:** `cargo-ndk` stays thin, composable, and directly compatible with standard Android Studio / Gradle projects (Jetpack Compose, Kotlin JNI bridges, Play Console AAB signing). `xbuild` shines for quick pure-Rust `NativeActivity` / `GameActivity` prototypes, but community feedback (e.g., `rust-mobile/cargo-apk#66`) notes sparser documentation, slower crates.io release cadence (many projects install patched forks from Git), and the fact that AABs still delegate back to Gradle anyway.
- **Single-ABI Local Dev vs. Multi-ABI CI:** Compiling all 4 Android ABIs locally slows edit-compile-run loops; pairing Gradle with `cargo-ndk` to build only the connected device's ABI (`arm64-v8a`) locally while compiling full 64-bit release matrices (`arm64-v8a`, `x86_64`) on CI cuts local iteration time dramatically.

### Failure Modes

1. **NDK Version Drift & `-lgcc` Linker Breakage:** Historically, NDK r23+ replaced `libgcc` with `libunwind`, breaking older `cargo-ndk` or `rustc` versions with `ld: error: unable to find library -lgcc`. Pinning NDK `r28+` and a current `cargo-ndk` release eliminates this class of breakage.
2. **Yanked Crates & Unpinned Subcommands:** `cargo-ndk` `v3.5.5` was yanked on crates.io; CI should pin verified, non-yanked versions via Nix rather than running unpinned `cargo install cargo-ndk`.
3. **Missing `libc++_shared.so` at Runtime:** When a Rust crate links a C++ dependency (such as Oboe/AAudio or Skia) dynamically against `c++_shared`, forgetting to copy `libc++_shared.so` from `CARGO_NDK_SYSROOT_LIBS_PATH` into `jniLibs/<abi>/` causes immediate `UnsatisfiedLinkError` on launch.
4. **Android 35+ Resource & Packaging Drift:** Pure-Rust APK packers (`xbuild`) must continually chase new Android resource table formats (e.g., Android 35 `COMPACT` type entries in `arsc`) and `16 KB` ZIP alignment rules, whereas AGP tracks Google Play requirements directly.

## 4. Cross-Platform, Wasm & Android Implications

- **Host OS Support:** `cargo-ndk` runs natively on Linux, macOS (`x86_64`/`arm64`), and Windows, making it straightforward for contributors on mixed workstations while `Fleet` Linux CI runners produce canonical release AABs.
- **Audio & Native Bridges:** Pairs directly with [`oboe-aaudio-android-low-latency-audio.md`](oboe-aaudio-android-low-latency-audio.md) (ensuring `libc++_shared.so` is staged cleanly when Oboe is linked) and [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](../topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md).
- **Wasm Separation:** Android NDK cross-compilation is strictly orthogonal to `wasm32` builds; sharing pure-Rust core crates (`no_std`/platform-agnostic) across `cargo-ndk` (Android `.so`) and `wasm32` avoids duplicating business logic.

## 5. Epistemic Classification

### Verified Facts

- `cargo-ndk` (`github.com/bbqsrc/cargo-ndk`) configures Android NDK linkers and `cc-rs` env vars, generates `jniLibs/<abi>/`, exports `CARGO_NDK_ANDROID_PLATFORM`, `CARGO_NDK_ANDROID_TARGET`, `CARGO_NDK_OUTPUT_PATH`, `CARGO_NDK_SYSROOT_PATH`, `CARGO_NDK_SYSROOT_TARGET`, and `CARGO_NDK_SYSROOT_LIBS_PATH`, and provides `cargo ndk-env` (`--json` / shell) for `rust-analyzer` (`crates.io/crates/cargo-ndk/3.5.5`, note `3.5.5` is marked yanked).
- `rust-mobile/xbuild` (`x` CLI) natively implements APK packaging/signing/ADB logcat, supports Android 35 `COMPACT` resource entries and `min_sdk` compilation fixes (Jul–Aug 2025 commits), and delegates AAB generation to Gradle (`github.com/rust-mobile/xbuild/activity`, `traverse.nl`, `github.com/rust-mobile/cargo-apk/issues/66`).
- Android Developers docs confirm NDK `r28+` defaults to `16 KB` ELF alignment and `AGP 8.5.1+` defaults to `16 KB` ZIP alignment for uncompressed `.so` files (`developer.android.com/guide/practices/page-sizes`).

### Vendor / Author Claims

- `Traverse Research` (maintainer of `cargo-apk`/`xbuild`) frames `xbuild` as unifying pure-Rust mobile/desktop packaging without requiring Android Studio or manual `aapt`/`zipalign`/`apksigner` plumbing.
- `cargo-ndk` documentation recommends copying `libc++_shared.so` from `CARGO_NDK_SYSROOT_LIBS_PATH` inside `build.rs` when linking C++ shared runtimes.

### Open Questions & Speculation

- Whether `rust-mobile/xbuild` will eventually support native `16 KB`-aligned AAB generation without delegating to Gradle, or if `cargo-ndk` + Gradle (`AGP 8.5.1+`) will remain the permanent production standard for Play Store submissions.

## 6. Relevance to `developing-today/code` (`id`, `Roc`, `Launchpad`, `Super`, `Fleet`)

- **`id`:** Standardize `id` Android on **Nix-pinned `NDK r28+` + `cargo-ndk` + Gradle (`AGP 8.5.1+`)** rather than `xbuild`, so `id` gets first-class Kotlin/Android lifecycle integration, reliable `16 KB` AAB packaging, and `cargo ndk-env --json` support for `rust-analyzer`.
- **`Roc`:** Compile `ROC Arcade` native Android cores alongside `id`'s Rust host using the same pinned NDK `r28+` sysroot so all `arm64-v8a`/`x86_64` shared objects share consistent Bionic API levels and `16 KB` alignment.
- **`Launchpad`:** Use single-ABI `cargo-ndk` builds for local developer preview installs and full 64-bit release AAB builds with archived unstripped symbols (`ndk-stack`) in `Launchpad`'s release pipeline.
- **`Super` & `Fleet`:** Cache the pinned Nix `androidenv` (NDK `r28+`, `cargo-ndk`, Build Tools) in the Cloudflare Nix binary cache so `Fleet` CI runners execute zero-drift Android builds and report build/size telemetry to `Super`.

## 7. Primary Citations

- [`cargo-ndk` — crates.io (`bbqsrc/cargo-ndk`)](https://crates.io/crates/cargo-ndk/3.5.5)
- [Android NDK Documentation — JNI Tips](https://developer.android.com/ndk/guides/jni-tips)
- [Android Developers — Support `16 KB` Page Sizes (NDK `r28+`, AGP `8.5.1+`)](https://developer.android.com/guide/practices/page-sizes)
- [GitHub — `rust-mobile/xbuild` Activity Log](https://github.com/rust-mobile/xbuild/activity)
- [Traverse Research — Building Pure Rust Apps for Android (`cargo-apk` & `xbuild`)](https://traverse.nl/blog/building-pure-rust-apps-for-android/)
- [GitHub — `rust-mobile/cargo-apk#66` (AAB Gradle Delegation Discussion)](https://github.com/rust-mobile/cargo-apk/issues/66)
- Internal Repository Cross-Links: [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](../topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md), [`oboe-aaudio-android-low-latency-audio.md`](oboe-aaudio-android-low-latency-audio.md)

# `rndk` (`0.25.1`, Nov 2026) & `cargo-rapk` vs. `cargo-ndk 4.1.2` + Gradle: Pure-Rust Android APK Packaging Trade-Offs

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b051`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Android NDK `r28`–`r29` & `cargo-ndk 4.1.2` (Feb 2027 16 KB Enforcement)](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)
  - [Starter: `rndk`/`cargo-rapk` Prototype vs. `cargo-ndk`+Gradle for `id` Android & ROC Arcade](./starter-rndk-cargo-rapk-prototype-vs-cargo-ndk-gradle-for-id-android-and-roc-arcade-2026.md)

## 1. Executive Summary

[`rndk`](https://lib.rs/crates/rndk) (`v0.25.1`, November 2, 2026, Rust 2024 Edition, MIT/Apache-2.0, ~11K SLoC) and its CLI companion **`cargo-rapk`** provide a pure-Rust, Gradle-free workflow for cross-compiling Rust libraries and packaging/running Android APKs (`cargo rapk run --target aarch64-linux-android --lib`, used by Rust GUI frameworks like [`repose-navigation`](https://lib.rs/crates/repose-navigation) and F-Droid apps like `org.mlm.yadaw` in [F-Droid build logs](https://monitor.f-droid.org/builds/log/org.mlm.yadaw/16779864)). While `rndk`/`cargo-rapk` dramatically shortens iteration loops for pure-Rust native activities and demos, its high churn rate (37 releases, 13 breaking) and lack of full Gradle/AGP Play Store AAB ecosystem integration mean **`cargo-ndk 4.1.2` + Gradle** remains the safer production backbone for Play Store releases like `id` Android.

## 2. Comparison: `rndk` / `cargo-rapk` vs. `cargo-ndk 4.1.2` + Gradle

| Dimension                         | `rndk 0.25.1` + `cargo-rapk`                                                                           | `cargo-ndk 4.1.2` + Gradle (`Exec`)                                                        |
| :-------------------------------- | :----------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- |
| **Workflow**                      | Pure Rust (`cargo rapk run --target aarch64-linux-android --lib`), zero Gradle JVM startup             | `cargo ndk` invoked by Gradle `Exec` writing `app/build/rustJniLibs/<variant>/`            |
| **Maturity & Stability**          | Rapidly evolving (37 releases, 13 breaking; ~151 downloads/mo on [Lib.rs](https://lib.rs/crates/rndk)) | Production standard across Rust Android apps & F-Droid (`rs.ruffle`)                       |
| **Play Store / Kotlin / Jetpack** | Limited to native-activity / minimal-Java APKs; manual AAB/Play/Jetpack wiring                         | Full Kotlin/Compose, Jetpack Benchmark, R8, AAB & Play Console 16 KB tooling               |
| **Best Fit**                      | Fast pure-Rust demos, ROC Arcade standalone Android test APKs, F-Droid native Rust apps                | Production `id` Android app with Kotlin UI, Play Store AABs & Feb 1, 2027 16 KB compliance |

## 3. Concrete Relevance to `developing-today/code`

- **Keep `cargo-ndk 4.1.2` + NDK `r29` + Gradle for `id` Android**: Do not replace Gradle for Play Store AAB releases ahead of the February 1, 2027 16 KB enforcement deadline.
- **Evaluate `cargo-rapk` for ROC Arcade Native Prototypes**: For pure-Rust/wgpu ROC Arcade test harnesses that need zero-Gradle `adb` deployment during local dev, `cargo-rapk` is worth evaluating as a lightweight dev runner.

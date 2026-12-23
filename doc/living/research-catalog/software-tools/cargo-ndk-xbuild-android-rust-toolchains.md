# `cargo-ndk` & Android Rust Cross-Compilation Toolchains

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](../topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md), [`oboe-aaudio-android-low-latency-audio.md`](oboe-aaudio-android-low-latency-audio.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

**`cargo-ndk`** is a Cargo subcommand that automates Android NDK toolchain discovery (`ANDROID_NDK_HOME`), target ABI linker configuration (`aarch64-linux-android`, `armv7-linux-androideabi`, `x86_64-linux-android`), and `jniLibs/<abi>/` output layout generation for Gradle Android builds ([`cargo-ndk` on crates.io](https://crates.io/crates/cargo-ndk/2.4.0)).

## 2. Architecture / Mechanics (Starter Summary)

- **CLI workflow**: `cargo ndk -t armeabi-v7a -t arm64-v8a -o ./jniLibs build --release` compiles Rust `cdylib` crates against the target Android API level and copies `.so` outputs into Gradle's expected directory structure.
- **Pending deep research**: `cargo-ndk` v3/v4 API-level flags (`-P`), 16 KB ELF page-size linker flags (`-C link-arg=-Wl,-z,max-page-size=16384`), comparison with `xbuild` and Nix `androidenv`, and symbol stripping for Play Store crash symbolication.

## 3. Related Entities & Relevance to `developing-today/code`

- Pairs with [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](../topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md) for packaging `id` and ROC Arcade Rust cores into Android `.aab` releases.

## 4. Primary Citations & Links

- [`cargo-ndk` — crates.io](https://crates.io/crates/cargo-ndk/2.4.0)
- [JNI Tips — Android NDK Documentation](https://developer.android.com/ndk/guides/jni-tips)

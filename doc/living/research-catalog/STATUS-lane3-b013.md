# Research Library Status Tracker — Lane 3 (Languages, Apps & Runtimes) — Batch 013

- **Batch ID:** `research-library-lane3-b013-v1`
- **Lane:** `lane-3 (languages-apps-runtimes)`
- **Base Commit:** `c9a3f8aa40ebdbd2c6070f43ca8b0ed8adaf3947` (`origin/main`)
- **Tracking Epic:** `Refs #20785`
- **Last Updated (UTC):** `2026-12-21T11:45:00Z`
- **Verification:** `compiled_by_producer: false` (`statically_audited_only` — docs-only batch; 0 broken relative links, clean `git diff --cached --check`, clean `git apply --check`)

## Completed & Added Items (Batch 013)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `windows-dll-macos-dylib-pe-macho-abi-linking` | `topic-concept` | `lane-3` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md), [`roc.md`](software-tools/roc.md) | `Refs #20785` | Windows requires explicit `dllexport`/`.lib` and paired allocators (avoiding `DllMain` locks/TLS traps); macOS uses two-level namespaces, `@rpath`/`@loader_path`, `dyld` shared cache, and requires re-signing after `install_name_tool`. | Automate CI `otool -L` / `dumpbin /dependents` leak audits across release bundles. |
| `android-ndk-bionic-jni-performance-threading-play-packaging` | `topic-concept` | `lane-3` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`cargo-ndk-xbuild-android-rust-toolchains.md`](software-tools/cargo-ndk-xbuild-android-rust-toolchains.md), [`oboe-aaudio-android-low-latency-audio.md`](software-tools/oboe-aaudio-android-low-latency-audio.md) | `Refs #20785` | Coarse JNI calls + `ByteBuffer.allocateDirect`, `-fvisibility=hidden` + `JNI_OnLoad`, MUTF-8 safety, and Oboe `LowLatency`/`Exclusive`/`Usage::Game` lock-free callbacks eliminate JNI jitter and audio XRuns. | Benchmark Rust `oboe-rs`/`cpal` vs. thin C++ Oboe wrapper on physical Android 15/16 devices. |
| `zig-async-io-allocators-build-zon-package-graph` | `topic-concept` | `lane-3` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`zig2nix-zon2nix-reproducible-zig-builds.md`](software-tools/zig2nix-zon2nix-reproducible-zig-builds.md), [`roc.md`](software-tools/roc.md) | `Refs #20785` | Zig's `maker`/`configurer` DAG, `build.zig.zon` hashes/lazy deps, `-fqemu` cross-tests, and explicit `Arena`/`FixedBuffer` allocators pair cleanly with hermetic Nix `--system` builds. | Validate nixpkgs `zig.hook` vs. `zon2nix` with transitive lazy dependencies in Roc's Zig build. |
| `cargo-ndk-xbuild-android-rust-toolchains` | `software-tool` | `lane-3` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md) | `Refs #20785` | Automates Android NDK linker selection and Gradle `jniLibs/<abi>/` layout for Rust `cdylib` targets. | `cargo-ndk` v3/v4 16 KB page-size flags & Nix `androidenv` integration. |
| `oboe-aaudio-android-low-latency-audio` | `software-tool` | `lane-3` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`android-ndk-bionic-jni-performance-threading-play-packaging.md`](topics-concepts/android-ndk-bionic-jni-performance-threading-play-packaging.md) | `Refs #20785` | Unified AAudio (API 27+) / OpenSL ES wrapper with MMAP exclusive mode and `QuirksManager`. | Rust binding ergonomics & Bluetooth route-change stream recovery. |
| `zig2nix-zon2nix-reproducible-zig-builds` | `software-tool` | `lane-3` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`zig-async-io-allocators-build-zon-package-graph.md`](topics-concepts/zig-async-io-allocators-build-zon-package-graph.md) | `Refs #20785` | Translates `build.zig.zon` into offline Nix fixed-output derivations for `zig build --system`. | Nested transitive `build.zig.zon` handling & R2 binary cache hit-rate measurement. |

## Recursively Queued Next-Batch Candidates (Lane 3)

- `cargo-ndk-xbuild-android-rust-toolchains` (upgrade `r1` → `r2` with 16 KB page-size & Nix `androidenv`)
- `oboe-aaudio-android-low-latency-audio` (upgrade `r1` → `r2` with Rust bindings & Bluetooth disconnect recovery)
- `zig2nix-zon2nix-reproducible-zig-builds` (upgrade `r1` → `r2` with nixpkgs `zig.hook` & transitive lazy deps)
- `apple-codesign-notarytool-hardened-runtime-dylibs` (new `r1`/`r2` — macOS Hardened Runtime, notarization & library validation)
- `windows-dll-hijacking-manifests-set-default-dll-dirs` (new `r1`/`r2` — Windows SxS manifests & safe DLL search-order hardening)

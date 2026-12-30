# Starter Draft: NDK `r29`, `cargo-ndk 4.1.2` & 16 KB ZRAM Allocator Audit for `id` Android

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b050`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [Android NDK `r28`–`r29` & `cargo-ndk 4.1.2` Deep Dive](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)

## Goal

Ensure all `id` Android and ROC Arcade native `.so` builds pass Google Play's **February 1, 2027** 16 KB page-size enforcement deadline and adopt clean `cargo-ndk 4.1.2` + Gradle `Exec` builds.

## Checklist

1. Pin `ndkVersion` to NDK `r29` (`29.0.14206865`) and install `cargo-ndk 4.1.2` via `cargo binstall cargo-ndk` in CI.
2. Replace any hand-copied `src/main/jniLibs/` with a Gradle `Exec` task outputting to `app/build/rustJniLibs/<variant>/` and enforce `readelf` 16 KB `PT_LOAD` checks ([CI Gate](./android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)).
3. Audit any custom Rust/Zig arenas or buffer caches in `id` Android against the 5 Dec 2026 Android 16 KB rules (dynamic `sysconf(_SC_PAGESIZE)` thresholds, dense-first slabs, immediate `MADV_DONTNEED` on >64 KB cached buffers, and zero-on-free for ZRAM).

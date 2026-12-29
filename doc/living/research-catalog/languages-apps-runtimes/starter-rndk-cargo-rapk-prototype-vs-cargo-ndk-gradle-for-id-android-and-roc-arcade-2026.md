# Starter Draft: `rndk`/`cargo-rapk` Prototype vs. `cargo-ndk`+Gradle for `id` Android & ROC Arcade

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b051`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [`rndk 0.25.1` & `cargo-rapk` vs. `cargo-ndk 4.1.2` Deep Dive](./rndk-025-and-cargo-rapk-vs-cargo-ndk-412-gradle-2025-2026-pure-rust-android-apk-packaging-tradeoffs-2026.md)

## Decision Guardrail

- Keep **`cargo-ndk 4.1.2` + NDK `r29` + Gradle** for production `id` Android Play Store AABs ([NDK `r29` Guide](./android-ndk-r28-to-r29-and-cargo-ndk-412-2025-2026-feb-2027-16kb-enforcement-allocator-zram-rules-and-rust-jnilibs-2026.md)).
- Optionally test `cargo-rapk` strictly for standalone, zero-Gradle pure-Rust ROC Arcade device prototypes, pinning exact crate versions due to `rndk`'s frequent breaking releases.

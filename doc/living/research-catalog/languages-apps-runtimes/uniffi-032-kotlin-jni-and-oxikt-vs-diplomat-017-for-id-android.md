# Starter Draft: UniFFI 0.32 Kotlin JNI & `oxikt` vs. Diplomat 0.17 for `id` Android

- **Slug**: `uniffi-032-kotlin-jni-and-oxikt-vs-diplomat-017-for-id-android`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Batch**: `lane3-b052`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [UniFFI 0.32 & Diplomat 0.17 (2026 Rust FFI Refresh)](./uniffi-032-jni-parse-rs-and-diplomat-017-rust-ffi-2026-refresh.md)
- **Related Articles**:
  - [Diplomat vs. UniFFI for Rust Android Kotlin & Wasm FFI](./diplomat-vs-uniffi-for-rust-android-kotlin-and-wasm-ffi.md)
  - [Android 16 KB Alignment CI Gate for `id` & ROC Arcade](./android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md)

## Evaluation Scope

Benchmark **UniFFI `0.32`** (`uniffi_parse_rs` + JNA `#3011` vs. experimental `uniffi-bindgen-kotlin-jni` `#2911` + `oxikt` KMP Gradle plugin) against **Diplomat `0.17.0`** on an Android 16 KB-aligned ARM64 build of `id`'s Rust core.

## Open Questions to Verify in Next Pass

1. **JNI vs. JNA Latency**: Measure microsecond overhead per 10k primitive & `ByteBuffer` FFI calls on Android ARM64 between `uniffi-bindgen-kotlin-jni` and JNA `#3011`.
2. **Nix Source-Only Codegen**: Verify `uniffi-bindgen src:<crate>` runs cleanly inside a Nix derivation without requiring an intermediate `.so` build step.

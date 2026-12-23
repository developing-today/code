# Mozilla UniFFI: Direct Kotlin JNI, `uniffi_parse_rs` & Zero-Copy Mobile FFI

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b016-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

With [mozilla/uniffi-rs](https://github.com/mozilla/uniffi-rs) maturing its direct **`uniffi-bindgen-kotlin-jni`** backend alongside zero-copy `&[u8]`/`&mut [u8]` `ByteBuffer` transfers and `uniffi_parse_rs` scaffolding ([Issue #2932](https://github.com/mozilla/uniffi-rs/issues/2932)), Android Kotlin apps can share a single Rust core without JNA's reflection/marshaling overhead.

## Research Questions for `r2` Promotion

1. **Direct JNI (`uniffi-bindgen-kotlin-jni`) vs. JNA**: Benchmark per-call overhead and APK size savings on Android ARM64.
2. **Async Foreign Futures**: Evaluate Tokio/Swift Concurrency/Kotlin Coroutines bridging overhead and cancellation safety.
3. **Gobley Kotlin Multiplatform**: Assess sharing one UniFFI binding across Android + JVM Desktop + iOS.

## Related Catalog Entries

- [Rust & Zig `cdylib` FFI, `C-unwind` & UniFFI ABI Boundaries](../topics-concepts/rust-zig-cdylib-ffi-uniffi-abi-boundaries.md)

## Initial Sources

- [mozilla/uniffi-rs CHANGELOG.md](https://github.com/mozilla/uniffi-rs/blob/main/CHANGELOG.md)
- [mozilla/uniffi-rs Issue #2932 — `uniffi_parse_rs` scaffolding](https://github.com/mozilla/uniffi-rs/issues/2932)

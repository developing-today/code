# ELF Symbol Versioning, `DT_SONAME` & Safe `dlopen` Plugin ABI Boundaries

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Shipping dynamically linked native plugins, FFI libraries, or cross-compiled Linux binaries requires strict control over ELF symbol visibility (`-fvisibility=hidden`), `DT_SONAME`, GNU symbol versioning (`GLIBC_*` caps verified via `readelf -W --version-info --dyn-syms`), and `dlopen` isolation flags (`RTLD_LOCAL`, `RTLD_NOW`, `RTLD_DEEPBIND`) to prevent silent symbol interposition crashes across host and plugin boundaries ([rust-cross/cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild)).

## Research Questions for `r2` Promotion

1. **Symbol Interposition Hazards**: Document failure modes when two loaded `.so` plugins link conflicting versions of `libz`, `libssl`, or `OpenBLAS` without `RTLD_LOCAL` or version scripts.
2. **Version Scripts & ABI Compatibility Audits**: Evaluate `libabigail` (`abidiff`) and `cargo-semver-checks` / `abi_stable` for automated C/Rust FFI CI gates.
3. **WASI Component Model vs. ELF `.so`**: Contrast WIT-typed Wasm component boundaries ([WASI Preview 2 & Component Model](../protocols-standards/wasi-preview2-component-model.md)) against native `dlopen` plugins.

## Related Catalog Entries

- [Zig Cross-Compilation & `zig cc` Hermetic Toolchains](../software-tools/zig-cross-compilation-abi-hermetic-toolchains.md)
- [Android 16 KB Memory Page Sizes & NDK ELF Alignment](../topics-concepts/android-16kb-page-size-ndk-elf-alignment.md)
- [WASI Preview 2 & Component Model](../protocols-standards/wasi-preview2-component-model.md)

## Initial Sources

- [rust-cross/cargo-zigbuild (GitHub)](https://github.com/rust-cross/cargo-zigbuild)

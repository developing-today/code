# `cargo-zigbuild` & Nix Cross-Compilation Workflows

- **Status**: `r1` (Starter Draft)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`research-library-lane3-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Scope & Why It Matters

Combining [`cargo-zigbuild`](https://github.com/rust-cross/cargo-zigbuild) with Nix flakes promises single-host cross-compilation for `x86_64`/`aarch64` Linux (`glibc` version-pinned and `musl` static) and macOS (`MACOSX_DEPLOYMENT_TARGET`) without maintaining heavyweight multi-arch Docker sysroots. Documenting exact cache paths (`global_cache_dir`, `CARGO_TARGET_DIR`), `bindgen`/`libclang 18+` pinning for Zig `0.15+`, and Nix sandbox compatibility closes a recurring CI friction point.

## Research Questions for `r2` Promotion

1. **Nix Sandbox & Zig Cache Isolation**: Configure `ZIG_GLOBAL_CACHE_DIR` and `ZIG_LOCAL_CACHE_DIR` cleanly inside pure Nix derivations (`crane` / `naersk`).
2. **Cross-Language LTO (`rustc` + `zig cc`)**: Verify LLVM version alignment required for ThinLTO across Rust and C crates (`ring`, `zstd`, `sqlite3`).
3. **Android NDK vs. `zig cc`**: Test where `zig cc` can and cannot substitute for Android NDK r28 (`16 KB` ELF alignment + bionic sysroots).

## Related Catalog Entries

- [Zig Cross-Compilation & `zig cc` Hermetic Toolchains](../software-tools/zig-cross-compilation-abi-hermetic-toolchains.md)
- [Android 16 KB Memory Page Sizes & NDK ELF Alignment](../topics-concepts/android-16kb-page-size-ndk-elf-alignment.md)

## Initial Sources

- [rust-cross/cargo-zigbuild (GitHub)](https://github.com/rust-cross/cargo-zigbuild)

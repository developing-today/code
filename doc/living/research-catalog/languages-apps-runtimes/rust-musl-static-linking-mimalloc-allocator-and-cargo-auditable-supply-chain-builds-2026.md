# Rust `musl` Static Linking, `mimalloc` Allocator, and `cargo-auditable` Supply-Chain Builds (2026)

- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Stage**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Batch**: `research-library-lane3-b044-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Scope & Motivation

Because `zig cc` does not support `-C target-feature=+crt-static` on `*-gnu` targets ([`cargo-zigbuild 0.20–0.25.0` Deep Dive](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)), static Linux distribution in Rust relies on `*-musl` targets. Production deployments must address musl's default allocator lock contention (commonly via `mimalloc` or `jemalloc`), audit `-L path` linker flags so static linking is not silently disabled, and embed SBOM dependency metadata via `cargo-auditable`.

## Key Questions for `r2` Promotion

1. **Allocator Trade-Offs on `musl`**: Benchmark `mimalloc` vs. `tikv-jemallocator` vs. musl `mallocng` under multi-threaded Rust workloads (and check cross-compilation compatibility with `cargo-zigbuild 0.25.0`).
2. **Static Verification Gate**: Standardize `readelf -d` / `ldd` CI assertions to catch `-L path` regressions where Zig silently drops `+crt-static`.
3. **Supply-Chain Provenance**: Verify `cargo-auditable` + `cargo-dist` + `cargo-zigbuild` integration for `.dep-v0` ELF section embedding and `cargo audit bin` scanning.
4. **musl vs. glibc.2.17 vs. Cosmopolitan APE**: Compare binary size, DNS/NSS behavior, and dynamic-plugin (`dlopen`) support against [Cosmopolitan Libc 5.0–5.1](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md).

## Cross-Links

- **Parent `r2` Deep Dive**: [`cargo-zigbuild` (`0.20`–`0.25.0`): Rust Cross-Compilation, glibc Pinning, Zig `0.15`/`0.16` Caveats, and macOS `universal2` (2026 Refresh)](./cargo-zigbuild-020-to-025-rust-cross-compilation-glibc-pinning-zig-015-016-and-macos-universal2-2026.md)
- **Related Lane 3 Note**: [Cosmopolitan Libc 5.0–5.1: APE, `tlscc` & `cosmo_dlopen` Foreign ABI (2026)](./cosmopolitan-libc-50-51-ape-tlscc-and-cosmo-dlopen-foreign-abi-2026.md)

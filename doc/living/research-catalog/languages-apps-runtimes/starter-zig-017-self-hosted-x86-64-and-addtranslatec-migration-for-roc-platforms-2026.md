# Starter Draft: Zig `0.17` Self-Hosted `x86_64` & `b.addTranslateC()` Migration for Roc Platforms

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b050`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [Zig `0.16` → `0.17-dev` Refresh](./zig-016-to-017-dev-2026-refresh-self-hosted-x86-64-backend-30ms-elf-linker-14ms-build-system-and-addtranslatec-2026.md)

## Goal

Prepare Roc Zig platform hosts and Zig helper modules in `developing-today/code` for Zig `0.17` by replacing deprecated `@cImport` calls with `b.addTranslateC()` and leveraging the ~30 ms incremental ELF linker.

## Checklist

1. Inventory all `@cImport` and `@Type` usages across Zig-based Roc platform shims and FFI wrappers; migrate C header translation to `b.addTranslateC()` in `build.zig` for hermetic Nix caching.
2. Verify `zig-pkg/` is gitignored and document `zig build --fork=...` for local Roc platform iteration.
3. Track `std.Io` evented backend maturity in `0.17-dev` before adopting `io_uring`/GCD fibers in production hosts.

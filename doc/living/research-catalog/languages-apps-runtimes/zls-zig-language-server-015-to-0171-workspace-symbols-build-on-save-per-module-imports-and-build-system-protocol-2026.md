# ZLS (Zig Language Server, `0.15.0`–`0.17.1`, 2025–2026): Workspace Symbols, Build-on-Save, Per-Module `@import` Resolution & Build System Protocol

- **Revision**: `r2` (deep dive)
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`lane3-b045`)
- **Date**: 2026-12-23
- **Tracking**: `Refs #20785`
- **Primary Sources**:
  - [zigtools — ZLS Releases Archive (`0.14.0`–`0.17.1`)](https://zigtools.org/zls/releases/)
  - [zigtools — ZLS `0.16.0` Release Notes (Apr 16, 2026)](https://zigtools.org/zls/releases/0.16.0/)
  - [zigtools — ZLS `0.17.0` Release Notes](https://zigtools.org/zls/releases/0.17.0/)
  - [zigtools/zls GitHub Releases](https://github.com/zigtools/zls/releases)

## Executive Summary

**ZLS (Zig Language Server)** tracks Zig's rapid compiler evolution with lockstep minor releases—shipping **`0.15.0` (Aug 24, 2025)**, **`0.15.1` (Dec 5, 2025)**, **`0.16.0` (Apr 16, 2026)**, **`0.16.1` (Oct 18, 2026)**, **`0.17.0`**, and **`0.17.1` (Dec 15, 2026)**. Across `0.16.0`–`0.17.1`, ZLS closed long-standing multi-module IDE gaps by separating per-module `@import` resolution, implementing `workspace/symbol` with bounded RAM overhead, routing `@compileLog` output into `enable_build_on_save` diagnostics, expanding comptime-branching types such as `std.Io.Evented` on hover, and integrating Zig's **build system protocol** for editor-native testing, fuzzing, coverage, and debugging.

## 2025–2026 Release Progression

| ZLS Version         | Release Date             | Paired Zig Release | Key Technical Changes                                                                                                                                                                                                                                                                                |
| :------------------ | :----------------------- | :----------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `0.15.0` / `0.15.1` | Aug 24 / Dec 5, 2025     | Zig `0.15.1`       | Stabilized `enable_build_on_save` diagnostics via `zig build` and Zig `0.15` AST/std changes                                                                                                                                                                                                         |
| `0.16.0` / `0.16.1` | Apr 16 / Oct 18, 2026    | Zig `0.16.0`       | `workspace/symbol` (`#2339`), reworked cross-file references/rename (`#2608`), per-module `@import` resolution (`#2510`), `@compileLog` diagnostics (`#2493`), branching comptime type hover (`#2349`) & merged completions (`#2638`), `@This()` navigation (`#2582`), `@import()` folding (`#2514`) |
| `0.17.0` / `0.17.1` | Late 2026 / Dec 15, 2026 | Zig `0.17.0`       | Alias-safe rename (`#3199`), Zig build system protocol integration for editor test/fuzz/coverage/debug workflows, plus tracked regressions (`#3277`)                                                                                                                                                 |

## Architecture & Performance Benchmarks (`0.16.0`–`0.17.1`)

1. **Per-Module Build-Graph Extraction (`#2510`)**: Earlier ZLS releases used a custom build runner that flattened a project's `build.zig` graph into a single merged module/compilation unit, causing spurious collisions and wrong completions in multi-package workspaces. ZLS `0.16.0` tracks each module independently, mirroring how `zig build` resolves `@import` across `build.zig.zon` dependencies.
2. **Bounded-Memory Workspace Indexing (`#2339`)**: To power case-insensitive, underscore-ignoring `workspace/symbol` queries and reliable cross-file `Find All References` / `Rename Symbol` (`#2608`), ZLS loads workspace files at startup while excluding `.zig-cache` and `zig-pkg`. Lazy symbol-table population keeps memory predictable:

| Codebase     | RAM After Startup | RAM After `workspace/symbol` Request |
| :----------- | :---------------- | :----------------------------------- |
| ZLS          | 11.8 MiB          | 17.4 MiB                             |
| Zig Compiler | 234.0 MiB         | 338.8 MiB                            |

3. **Comptime-Aware Type Analysis (`#2349`, `#2638`)**: Because Zig heavily uses comptime branching (for example, `std.Io.Evented` backends in Zig `0.16`), ZLS `0.16.0` expands all reachable comptime type variants in hover popups and deduplicates merged completions across branches.
4. **Compact, Minisign-Signed Multi-Target Distribution (`0.17.0`)**: ZLS ships minisign-verified archives across 14 targets, including **`zls-aarch64-macos-0.17.0.tar.xz` (1.02 MiB)**, **`zls-x86_64-linux-0.17.0.tar.xz` (3.88 MiB)**, **`zls-riscv64-linux-0.17.0.tar.xz` (4.39 MiB)**, `loongarch64`, `s390x`, and **`zls-wasm32-wasi-0.17.0.tar.xz` (2.36 MiB)**—enabling browser/WASI-hosted Zig language intelligence without a native daemon.

## Failure Modes & Known `0.17.0` Regressions (`#3277`)

- **Strict Zig Version Coupling**: ZLS is intentionally version-locked to its matching Zig minor release; mismatched `zig` and `zls` binaries break AST/std analysis immediately (zigtools recommends using the official Install Tool or pinned Nix/mise flakes).
- **Standalone Exported Modules**: In ZLS `0.17.0`, `@import` type resolution regressed for modules exported solely via `b.addModule` without an attached compile step (`#3277`).
- **Windows File Watching (`ziglang/zig#37236`)**: Build system protocol file watching regressed on Windows; ZLS mitigates in-editor edits via LSP save events, but external changes (e.g., `git checkout` or code generators) are not automatically picked up on Windows until upstream Zig fixes `#37236`.

## Relevance to `developing-today/code`

Both the **Roc Zig compiler rewrite** (~89–92% Zig codebase) and **`libghostty-vt` (`1.0` on Zig `0.17`)** sit squarely in ZLS's multi-module sweet spot. Pinning ZLS `0.17.1` in Nix devShells (with `enable_build_on_save` enabled and `zls-wasm32-wasi` evaluated for browser playgrounds) directly improves daily contributor ergonomics across Zig-backed components.

## Related Research

- Starter synthesis: [ZLS `0.17` Build-on-Save & WASI Bundle for Roc Zig Compiler & `libghostty-vt` DX](./zls-017-build-on-save-and-wasi-bundle-for-roc-zig-compiler-and-libghostty-dx-2026.md)
- Zig runtime & linker foundation: [Zig `0.16.0` (`std.Io`, `io_uring` Fibers, New ELF Linker & DLL `.def` Import Libs)](./zig-016-0-2026-io-as-an-interface-io-uring-fibers-new-elf-linker-zig-pkg-llvm-21-and-dll-def-import-libs-2026.md)
- Zig-based targets in our stack: [Roc Compiler Zig Rewrite (2025–2026)](./roc-compiler-zig-rewrite-2025-2026-89-to-92pct-zig-codebase-roc-playground-wasm-and-headerless-echo-platform-2026.md) and [`libghostty-vt` `1.0` (Zig `0.17`, Stable C ABI & SIMD128 Wasm)](./libghostty-vt-10-nov-2026-zig-017-stable-c-abi-opaque-handles-simd128-wasm-and-feature-stripping-2026.md)

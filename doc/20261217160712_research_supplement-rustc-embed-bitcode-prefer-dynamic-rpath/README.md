# `rustc` Codegen Options: `-C embed-bitcode`, `-C prefer-dynamic`, and `-C rpath`

- **Track / Cells**: Track I (`I403`, `I404`, `I405`)
- **Batch**: `21513-b306`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://doc.rust-lang.org/rustc/codegen-options/index.html

## Overview

`rustc` exposes codegen flags under `-C` that govern how intermediate LLVM bitcode is stored in `.rlib` archives, whether Rust dependencies link statically or dynamically, and how the OS dynamic loader locates shared libraries at runtime.

## `-C embed-bitcode=yes|no`

- **Behavior**: Controls whether LLVM bitcode is embedded inside generated `.rlib` object files alongside native machine code.
- **Why it exists**: Link-Time Optimization (LTO) requires LLVM bitcode from upstream crates to perform cross-crate optimization at link time.
- **Performance tradeoff**:
  - Default is `yes`, which preserves LTO capability across crates.
  - Setting `-C embed-bitcode=no` when LTO is disabled eliminates bitcode serialization overhead, reducing compile time and `.rlib` disk footprint in `target/`.
  - Cargo automatically passes `-C embed-bitcode=no` for crates in build profiles where LTO is not enabled.

## `-C prefer-dynamic`

- **Behavior**: Overrides `rustc`'s default preference for statically linking Rust crate dependencies (`.rlib`) and instructs the compiler to prefer dynamic libraries (`.dylib` / `.so` / `.dll`) when both static and dynamic variants are available.
- **Tradeoffs**:
  - **Pros**: Shrinks individual binary sizes when shipping many small executables that share the Rust standard library or common workspace crates.
  - **Cons**: Introduces runtime shared-library deployment coupling and Rust ABI fragility (Rust has no stable cross-compiler ABI, so all dynamically linked Rust crates must be built with the exact same `rustc` version and compatible flags).

## `-C rpath`

- **Behavior**: Instructs `rustc` to embed runtime library search paths (`DT_RPATH` / `DT_RUNPATH` on ELF, `@rpath` / install paths on Mach-O) into dynamically linked binaries and shared libraries.
- **Operational effect**: Allows executables built with `-C prefer-dynamic` (or linked against non-system shared libraries) to resolve their `.so` / `.dylib` dependencies at launch without requiring callers to set `LD_LIBRARY_PATH` or `DYLD_LIBRARY_PATH`.
- **Packaging caution**: Embedded absolute rpaths can make build artifacts non-relocatable across hosts unless normalized with relative origins (`$ORIGIN` / `@loader_path`) or stripped during distribution packaging.

## Decision Matrix

| Scenario                                               | Recommended Flag Combination                                  |
| ------------------------------------------------------ | ------------------------------------------------------------- |
| Fast dev/CI builds without LTO                         | `-C embed-bitcode=no` (default via Cargo when LTO is off)     |
| Release binary with Thin/Fat LTO                       | `-C embed-bitcode=yes` + `-C lto=thin` or `-C lto=fat`        |
| Multi-binary suite sharing identical toolchain runtime | `-C prefer-dynamic` + `-C rpath` (with controlled deployment) |
| Self-contained portable binary                         | Omit `-C prefer-dynamic` (use default static `.rlib` linkage) |
| Scenario                                               | Recommended Flag Combination                                  |
| ---                                                    | ---                                                           |
| Fast dev/CI builds without LTO                         | `-C embed-bitcode=no` (default via Cargo when LTO is off)     |
| Release binary with Thin/Fat LTO                       | `-C embed-bitcode=yes` + `-C lto=thin` or `-C lto=fat`        |
| Self-contained portable binary                         | Omit `-C prefer-dynamic` (use default static `.rlib` linkage) |

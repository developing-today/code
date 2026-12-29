# Research Supplement: `rustc -Z regparm`

- **Batch / Track**: `21513-b461` / Track I (`I610-I612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, `regparm`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/regparm.html
  - Rust Tracking Issue `#131749`: https://github.com/rust-lang/rust/issues/131749

## 1. Overview and Purpose

`-Z regparm=N` is an unstable `rustc` compiler flag tracked under `rust-lang/rust#131749` that mirrors GCC/Clang's `-mregparm=N` option on 32-bit x86 (`i386`/`i686`) targets. It directs the compiler to pass up to `N` integer/pointer arguments in general-purpose registers rather than on the stack under the target's C calling convention.

## 2. ABI Compatibility and Use Cases

- **Kernel and low-level C FFI interop**: Systems such as the 32-bit Linux kernel compile C translation units with `-mregparm=3`. Passing matching `-Z regparm=3` when compiling Rust code ensures `extern "C"` boundaries agree on argument locations without hand-written assembly shims.
- **Whole-crate ABI impact**: Because changing register parameter counts alters the C calling convention for compiled objects, all linked crates and C objects sharing `extern "C"` boundaries must be built with the same `regparm` setting; mismatches silently corrupt arguments at call sites.
- **Architecture scope**: Meaningful specifically for 32-bit x86 calling conventions where standard `cdecl` passes arguments on the stack; modern 64-bit ABIs (such as System V AMD64 and AArch64) already pass primary integer arguments in registers by default.

## 3. Build and Specification Constraints

- **Nightly-only**: As a `-Z` unstable flag, `-Z regparm=N` requires a nightly `rustc` toolchain and cannot be used in stable release builds without stabilization.
- **Companion flag**: Often evaluated alongside `-Z reg-struct-return` (tracking issue `#116973`) when matching legacy 32-bit x86 C ABI conventions.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No `Cargo.toml`, `.cargo/config.toml`, or Rust source files are modified.

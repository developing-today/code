# Research Supplement: `rustc -Z reg-struct-return`

- **Batch / Track**: `21513-b463` / Track I (`I613-I615`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, `reg_struct_return`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/reg-struct-return.html
  - Rust Tracking Issue `#116973`: https://github.com/rust-lang/rust/issues/116973

## 1. Overview and Purpose

`-Z reg-struct-return` is an unstable `rustc` compiler flag tracked under `rust-lang/rust#116973` that mirrors GCC/Clang's `-freg-struct-return` option. On 32-bit x86 targets where the default System V i386 ABI returns composite structs via a hidden caller-allocated memory pointer (`sret`), `-Z reg-struct-return` instructs the compiler to return small structs (fitting in registers) directly in general-purpose registers instead.

## 2. ABI Compatibility and Pairing

- **Interoperating with custom C toolchains**: Essential when linking Rust `extern "C"` code into 32-bit kernels, firmware, or legacy C codebases built with `-freg-struct-return` (and frequently paired with `-Z regparm=N`, tracking issue `#131749`).
- **Whole-binary consistency**: Because returning structs in registers changes the calling convention at function return boundaries, every compilation unit participating in `extern "C"` calls with affected struct return types must agree on `-Z reg-struct-return`; mixing incompatible objects causes silent register/stack corruption on return.
- **Target specificity**: Primarily relevant on 32-bit x86 (`i386`/`i686`) targets; modern 64-bit ABIs (System V AMD64, AArch64) already define register-return rules for small aggregates as part of their base ABI.

## 3. Build and Specification Constraints

- **Nightly-only**: As an unstable `-Z` flag, `-Z reg-struct-return` requires a nightly `rustc` toolchain and must be guarded accordingly in build specifications.
- **Verification**: Cross-language FFI harnesses testing `-Z reg-struct-return` should exercise small `#[repr(C)]` structs of 1, 2, 4, and 8 bytes across both Rust-calls-C and C-calls-Rust boundaries.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No `Cargo.toml`, `.cargo/config.toml`, or Rust source files are modified.

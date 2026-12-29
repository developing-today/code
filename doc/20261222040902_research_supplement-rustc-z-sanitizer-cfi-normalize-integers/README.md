# Research Supplement: rustc `-Z sanitizer-cfi-normalize-integers`

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track I (`I691-I693`)
- **Batch**: `21513-b522` (`code-producer-seat`)
- **Canonical Sources**:
  - Rust Unstable Book (`-Z sanitizer-cfi-normalize-integers`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer-cfi-normalize-integers.html
  - Rust Compiler Book (Sanitizer Support -- CFI & KCFI): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html

## Overview

The unstable `rustc` flag `-Z sanitizer-cfi-normalize-integers` normalizes Rust integer types when encoding function-pointer type metadata for LLVM Control Flow Integrity (`-Z sanitizer=cfi`) and Kernel Control Flow Integrity (`-Z sanitizer=kcfi`). It resolves cross-language type-hash mismatches between Rust and C/C++ (for example, in the Linux kernel's Rust-for-Linux subsystem) where distinct Rust integer types map to equivalent C integer types in the Itanium C++ ABI mangling scheme used by Clang CFI/KCFI.

## Why Normalization Is Required

1. **Default Rust Encoding**: Without normalization, Rust encodes `isize`/`usize`, `i8`/`i16`/`i32`/`i64`, `u8`/`u16`/`u32`/`u64`, and `c_char`/`c_long` using Rust-specific type identifiers in CFI/KCFI type-id hashes.
2. **Cross-Language FFI Mismatch**: On LP64 targets (such as `x86_64-unknown-linux-gnu`), C `long` and Rust `isize`/`i64` have identical ABI representation, yet Clang encodes `long` as `l` while default Rust CFI encodes `i64` differently -- causing false-positive CFI/KCFI traps on indirect calls across the Rust/C FFI boundary.
3. **Normalized Encoding**: Enabling `-Z sanitizer-cfi-normalize-integers` normalizes integer types to their canonical bit-width / signedness representation matching Clang's `-fsanitize-cfi-icall-experimental-normalize-integers`, allowing indirect function pointers (callbacks, vtables, kernel `ops` structs) to pass CFI/KCFI checks seamlessly between Rust and C compilation units.

## Operational Notes

- **Paired Toolchain Requirement**: Both the Rust compiler (`-Z sanitizer-cfi-normalize-integers`) and Clang (`-fsanitize-cfi-icall-experimental-normalize-integers` for CFI/KCFI builds) must enable integer normalization consistently across all linked object files; mixing normalized and non-normalized objects causes immediate runtime CFI traps.
- **Standard Library Rebuilds**: When using `-Z sanitizer=cfi` or `-Z sanitizer=kcfi` with integer normalization, rebuild `core`/`alloc`/`std` with matching flags (e.g., via Cargo `-Z build-std`) so indirect calls inside standard library routines share the same type-id encoding.

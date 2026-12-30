# Research Supplement: rustc `-Z virtual-function-elimination` Compiler Flag

- **Batch**: `21513-b398` (Track I, cells `I526-I528`)
- **Primary Sources**:
  - The Rust Unstable Book -- `virtual_function_elimination`: <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/virtual-function-elimination.html>
  - Rust Issue #123955 (ICE on trait objects with `-C lto -Z virtual-function-elimination`, fixed in Rust 1.83.0 via `#130734`): <https://github.com/rust-lang/rust/issues/123955>
  - Rust Issue #124093 (LLVM error when combining `-Z virtual-function-elimination=true` with `--crate-type=lib` / FatLTO cleanup): <https://github.com/rust-lang/rust/issues/124093>

## 1. Purpose and LTO Requirement

`-Z virtual-function-elimination` (nightly-only) enables LLVM's Virtual Function Elimination (VFE) pass to strip unused virtual method entries from vtables (such as unreachable trait-object methods) and dead-strip the corresponding functions during whole-program optimization.

- **Mandatory LTO Precondition**: VFE requires whole-program visibility and is only valid with `-C lto` (`-C lto=yes` or `-C lto=fat`).

## 2. Known Edge Cases and Diagnostic Interactions

- **Principal-Trait & Auto-Trait Casts**: Casting to trait objects without a principal trait (e.g., `Box::new(()) as Box<dyn Send>`) historically triggered ICEs under `-C lto -Z virtual-function-elimination` (`rust-lang/rust#123955`, resolved in Rust 1.83.0 via `#130734`).
- **Library Crate Types & IR Verification**: Using `-Z virtual-function-elimination=true` on `--crate-type=lib` without full LTO finalization can leave type-test metadata unhandled by backend lowering (`rust-lang/rust#124093`); pairing with `-Z verify-llvm-ir` helps detect malformed IR during nightly compiler testing.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Unstable Book and issue URLs resolve.

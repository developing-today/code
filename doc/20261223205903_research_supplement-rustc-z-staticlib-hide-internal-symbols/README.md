# Rust Compiler Unstable Flag: `-Z staticlib-hide-internal-symbols`

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track I (`I793-I795`)
- **Batch**: `21513-b600` (`offset-producer-seat`)

## 1. Flag Purpose & Motivation

When `rustc` builds a `staticlib` archive for linking into a C, C++, or other foreign-language host binary, Rust standard library and crate-internal symbols remain in the archive object files. Linking multiple independently built Rust `staticlib` archives (or linking a Rust `staticlib` into a shared library that re-exports symbols by default) can trigger duplicate symbol errors or unintended dynamic symbol interposition.

The unstable compiler flag `-Z staticlib-hide-internal-symbols` instructs `rustc` to hide all non-exported Rust-internal symbols in the resulting `staticlib` output while preserving explicitly exported FFI symbols (such as `#[unsafe(no_mangle)]` or `#[unsafe(export_name = "...")]` items).

## 2. Platform Visibility Semantics & Constraints

1. **ELF Targets**: Sets symbol visibility to `STV_HIDDEN` on non-exported Rust-internal symbols so downstream linkers do not export them into a shared object's dynamic symbol table.
2. **Mach-O Targets**: Marks non-exported internal symbols with private-extern visibility during archive generation so they remain local to the linked linkage unit (verified by `tests/run-make/staticlib-hide-internal-symbols-macho`).
3. **Crate-Type Guard**: Valid only when building a `staticlib` crate type; passing `-Z staticlib-hide-internal-symbols` for incompatible crate types is rejected by the compiler session validation (`tests/ui/linking/staticlib-hide-internal-symbols-wrong-crate-type.rs`).
4. **Compiler Implementation Surface**: Wired through `rustc_session::options` / `config`, `rustc_codegen_ssa::back::archive`, and `rustc_codegen_ssa::back::link`.

## 3. Primary References

- The Rust Unstable Book (`staticlib-hide-internal-symbols`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/staticlib-hide-internal-symbols.html
- Upstream Rust commit adding `-Z staticlib-hide-internal-symbols` (`6caae6711542c2185d1e65a2f1a265bcd562fffc`): https://rust.googlesource.com/rust/+/6caae6711542c2185d1e65a2f1a265bcd562fffc

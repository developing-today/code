# Research Supplement: `rustc` `-Z emit-stack-sizes`

- **Batch**: `21513-b403` (Track I, cells `I532-I534`)
- **Primary Sources**:
  - The Rust Unstable Book -- `emit_stack_sizes`: <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/emit-stack-sizes.html>
  - `japaric/stack-sizes` parser tooling: <https://github.com/japaric/stack-sizes>

## 1. ELF `.stack_sizes` Section Emission

Passing `-Z emit-stack-sizes` to nightly `rustc` enables LLVM's `EmitStackSizeSection` option, writing per-function stack usage metadata into an ELF section named `.stack_sizes`. Each entry is a pair consisting of a pointer-sized function symbol value followed by an unsigned LEB128-encoded stack frame size.

## 2. Linker Retention and Static Stack Analysis

- **ELF-Only Support**: The LLVM backend emits `.stack_sizes` only for ELF object targets; on non-ELF targets (such as macOS Mach-O or Windows PE/COFF) the flag is ignored.
- **Linker Script Preservation**: Linkers discard `.stack_sizes` by default during garbage collection. Preserving it in final binaries requires an explicit linker script directive such as `.stack_sizes (INFO) : { KEEP(*(.stack_sizes)); }`.
- **Whole-Program Overflow Proofs**: Embedded and MMU-less targets combine `.stack_sizes` metadata with call-graph analyzers (such as `cargo-call-stack` and `stack-sizes`) to bound worst-case stack depth statically at compile time.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the Rust Unstable Book URL resolves.

# Research Supplement: `rustc -Z use-ctors-section`

- **Track / Cells**: Track I (`I649-I651`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _`use_ctors_section` -- The Rust Unstable Book_, <https://doc.rust-lang.org/beta/unstable-book/compiler-flags/use-ctors-section.html>

## 1. Purpose & Mechanism

`-Z use-ctors-section` is an unstable `rustc` codegen flag that instructs the LLVM backend to place static/global constructor function pointers into the legacy ELF **`.ctors`** section instead of the modern **`.init_array`** section.

On modern ELF systems (Linux/glibc, musl, BSDs, modern LLD/GNU ld), `.init_array` is the standard ABI section for pre-`main` initialization hooks (such as sanitizer runtime hooks, coverage/profiling initialization, or FFI/linker-section constructors). Certain older ELF linkers, custom bare-metal linker scripts, or legacy operating system loaders only process `.ctors` and ignore `.init_array`.

## 2. ABI & Linker Ordering Considerations

- **Execution Order Difference**:
  - `.init_array` entries are executed in **forward** order (lowest address to highest address), with optional priority suffixes (`.init_array.<priority>`).
  - `.ctors` entries are historically executed in **reverse** order by `crtbegin`/`crtend` startup stubs.
- **Mixed-Section Linker Behavior**: Modern linkers (GNU `ld` and `lld`) typically translate `.ctors` input sections into `.init_array` output sections when linking standard ELF binaries, but custom embedded linker scripts that explicitly discard or omit `.init_array` require either updating the linker script or enabling `-Z use-ctors-section` so startup constructors run reliably.
- **Nightly-Only Stability**: Because `-Z use-ctors-section` is an unstable internal compiler flag without a stabilization guarantee, production targets should prefer standard `.init_array` support in their linker scripts and target specifications, reserving `-Z use-ctors-section` for debugging or legacy toolchain bring-up.

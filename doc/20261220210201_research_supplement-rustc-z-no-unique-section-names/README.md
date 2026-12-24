# Research Supplement: `rustc -Z no-unique-section-names`

- **Batch / Track**: `21513-b459` / Track I (`I607-I609`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Unstable Book, `no-unique-section-names`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/no-unique-section-names.html
  - The Rust Unstable Book, `function-sections`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/function-sections.html

## 1. Overview and Purpose

`-Z no-unique-section-names` is an unstable `rustc` codegen flag that prevents the compiler from emitting unique ELF section names (such as `.text.<mangled_symbol>`) for each separate code and data item when `-Z function-sections` is active. Instead, separate sections share standard base names (such as `.text` or `.rodata`), while still remaining distinct ELF sections at the object-file level.

## 2. Interaction with `-Z function-sections` and Linkers

- **Object-file size reduction**: In large Rust crates with heavily monomorphized generic functions, unique mangled section names inflate the ELF `.shstrtab` (section header string table) inside `.o` / `.rlib` artifacts. Suppressing unique names shrinks intermediate object files and reduces linker I/O and memory pressure.
- **Preservation of `--gc-sections`**: Because each function or data item still resides in its own section header entry, modern ELF linkers (such as `lld`, `mold`, and GNU `ld`) can continue to perform section-level garbage collection (`--gc-sections`) without relying on unique section-name suffixes.
- **Compatibility trade-off**: Linker scripts or binary-analysis tools that match individual functions by section-name globs (for example `.text.my_symbol*`) will no longer see per-symbol section names when `-Z no-unique-section-names` is enabled.

## 3. Specification and Build-Pipeline Considerations

- **Nightly-only gating**: As a `-Z` flag, `-Z no-unique-section-names` requires a nightly `rustc` toolchain and is not stabilized for release-channel builds.
- **Companion flag relationship**: Evaluate alongside `-Z function-sections` (enabled by default on most ELF targets) and LTO settings; disabling unique section names is most impactful in non-LTO or ThinLTO builds with many small monomorphized items.
- **Artifact inspection**: Verification scripts inspecting ELF objects (`readelf -S`, `llvm-objdump -h`) should expect repeated `.text` section names distinguished by section index rather than unique name strings.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No `Cargo.toml`, `.cargo/config.toml`, or Rust source files are modified.

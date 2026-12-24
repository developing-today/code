# Research Supplement: `rustc -Z function-sections` Unstable Compiler Flag

- **Track / Cells**: Track I (`I604-I606`)
- **Batch**: `21513-b457` (`offset-producer-seat`)
- **Primary Source**: The Rust Unstable Book, `function_sections` ([doc.rust-lang.org](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/function-sections.html)) and companion flag `no_unique_section_names` ([doc.rust-lang.org](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/no-unique-section-names.html))
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Compiler-Internal Status

`-Z function-sections` is an unstable `rustc` codegen flag that controls whether the compiler places each function (and corresponding data item) into its own separate object-file section (analogous to `-ffunction-sections` / `-fdata-sections` in GCC and Clang). The Rust Unstable Book notes that `function_sections` has no stabilization tracking issue and is treated as internal to the compiler rather than a general-purpose user interface.

## 2. Linker Garbage Collection and Section Naming

- **Dead-code elimination (`--gc-sections`)**: Placing functions in separate sections allows the linker (such as `ld` or `lld` with `--gc-sections`) to discard unreferenced functions at link time, reducing final binary size -- a critical property for Rust crates that compile many monomorphized generic instantiations and library functions.
- **Interaction with `-Z no-unique-section-names`**: When `-Z function-sections` is enabled on ELF targets, each code and data item normally receives a unique ELF section name (for example `.text.<symbol>`). Passing `-Z no-unique-section-names` suppresses unique per-item ELF section names while keeping separate sections, reducing string-table overhead in large builds when downstream tooling does not rely on distinct section names.
- **Trade-offs**: Disabling function sections (`-Z function-sections=no`) can slightly reduce object-file section-header counts and assembler/linker metadata overhead in specialized builds, at the cost of preventing fine-grained linker section garbage collection.

## 3. Verification Checklist for Integrator Review

- Verify that `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/function-sections.html` and `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/no-unique-section-names.html` resolve in the Rust Unstable Book.
- Confirm the compiler-internal status (no tracking issue) and interaction with ELF unique section naming.

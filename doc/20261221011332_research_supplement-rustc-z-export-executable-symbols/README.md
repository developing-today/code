# Research Supplement: `rustc -Z export-executable-symbols` (I619-I621)

- **Batch / Track**: `21513-b468` / Track I (`I619-I621`)
- **Primary Sources**:
  - The Rust Unstable Book: `export-executable-symbols` (`https://doc.rust-lang.org/beta/unstable-book/compiler-flags/export-executable-symbols.html`)
  - Tracking Issue: `rust-lang/rust#84161` (referenced by Unstable Book and `rust-fuzz/cargo-fuzz#396`, `https://github.com/rust-fuzz/cargo-fuzz/issues/396`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Behavior

By default, `rustc` strips or hides non-entry symbols when linking executable targets (`bin` crates), because executables are normally invoked as standalone processes rather than dynamically queried for symbols.

The unstable compiler flag **`-Z export-executable-symbols`** (tracking issue `#84161`) instructs `rustc` to **export symbols from executables** so that the resulting binary remains runnable as an executable while also exposing its exported symbols to dynamically loaded libraries or runtime symbol lookups (e.g., `dlopen` / `dlsym` host-to-plugin callbacks, fuzzing harnesses such as `libFuzzer` custom mutators on Apple targets, or embedders).

## 2. Contrast with Related Flags

- **`-C link-dead-code`**: Retains unreferenced code units in the linked object, which is a workaround for dead-code stripping rather than an explicit executable dynamic-symbol export contract.
- **`-Z export-executable-symbols`**: Explicitly controls symbol export visibility for executable artifacts across target linkers.

## 3. Operational and Security Trade-Offs

1. **Binary Size and Load Time**: Exporting executable symbols enlarges the dynamic symbol table (`.dynsym` / Mach-O export trie / PE export directory) and can inhibit linker-level dead-code elimination and LTO internalization.
2. **ABI Surface**: Exporting symbols from a host binary implicitly turns internal `#[no_mangle]` / `extern "C"` functions into a runtime ABI surface for loaded plugins; versioned symbol tables or explicit host-API structs remain safer than broad symbol export.
3. **Nightly-Only Stability**: Because `-Z export-executable-symbols` is gated behind `-Z` (tracking issue `#84161`), production toolchains targeting stable Rust must either use explicit plugin-registration vtables passed across `dlopen` entry points or isolate `-Z` usage to nightly-only fuzzing/diagnostic profiles.

## 4. Specification and Design Implications for `developing-today/code`

1. **Host-Plugin Boundary Design**: Prefer passing an explicit `extern "C"` function-pointer table from host executable to dynamically loaded modules rather than depending on unstable executable symbol exports.
2. **Toolchain Gating**: Document any `-Z` flag dependencies under nightly-only diagnostic/fuzzing profiles so stable release builds remain unaffected.

# Research Supplement: `rustc` Unstable Flag `-Z packed-bundled-libs`

- **Batch / Cell**: `21513-b421` / Track I (`I556-I558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [The Rust Unstable Book: `packed_bundled_libs`](https://dev-doc.rust-lang.org/stable/unstable-book/compiler-flags/packed-bundled-libs.html)
  - [Ferrocene Mirror of The Rust Unstable Book: `packed_bundled_libs`](https://public-docs.ferrocene.dev/main//unstable-book/compiler-flags/packed-bundled-libs.html)
  - [Rust `run-make` Test Porting Tracking Issue (`rust-lang/rust#121876`)](https://github.com/rust-lang/rust/issues/121876)

## 1. Purpose and Rlib Packaging Change

`-Z packed-bundled-libs` is an internal, unstable `rustc` compiler flag that changes the `.rlib` archive format so bundled native static libraries are stored as nested archive members inside the `.rlib` rather than being unpacked and flattened as individual object files.

## 2. Stability Posture and Linker Implications

- **Internal Compiler Feature**: The Rust Unstable Book notes that `packed_bundled_libs` has no public stabilization tracking issue and is intended as an internal compiler mechanism rather than a stable user-facing CLI contract.
- **Native Link Modifier Interaction**: Tested in `rustc`'s `run-make` suite alongside `native-link-modifier-bundle`, preserving archive boundaries prevents object-file name collisions across multiple bundled native archives and lets downstream linkers honor static-archive member selection semantics when linking final executables or shared libraries.

## 3. Relevance to `developing-today/code`

Understanding `.rlib` native library bundling mechanics is directly relevant to FFI-heavy Rust crates, Nix/Cargo static linking pipelines, and diagnosing duplicate-symbol or archive-extraction issues in `developing-today/code`.

## 4. Verification Checklist for Integrator

- Verify all source URLs resolve and match The Rust Unstable Book entry for `packed_bundled_libs`.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).

# Research Supplement: `rustc` Codegen Option -- `-C strip`

- **Batch**: `21513-b499` (`offset-producer-seat`, Track I `I661-I663`)
- **Primary Sources**:
  - _The `rustc` Book -- Codegen Options (`-C strip`)_ ([doc.rust-lang.org](https://doc.rust-lang.org/stable/rustc/codegen-options/index.html#strip)).
  - Rust stabilization history: `-C strip` stabilized in Rust 1.58; Cargo `profile.<name>.strip` stabilized in Rust 1.59 ([libcnb.rs #319 reference](https://github.com/heroku/libcnb.rs/issues/319)).

## 1. Purpose and Modes

`-C strip=<value>` instructs `rustc` (and the underlying linker/stripper) to remove debug information and/or symbol tables from compiled binaries and shared libraries directly during linking, eliminating the need for a separate post-build `strip` shell step.

Supported values:

- `none` (default for most targets): Do not strip any debuginfo or symbols.
- `debuginfo`: Remove debug information sections (e.g., DWARF `.debug_*` sections) while retaining the symbol table. Stack traces can still resolve function names from the symbol table, though file/line numbers are omitted.
- `symbols`: Remove both debug information and the symbol table (note: dynamic symbols required for dynamic linking or exported `#[no_mangle]`/`pub extern "C"` entry points in `cdylib` crates remain intact). Produces the smallest release binary size.

## 2. Cargo Profile Integration

In Cargo (`Cargo.toml`, Rust 1.59+), `-C strip` is configured declaratively per profile:

```toml
[profile.release]
strip = "symbols"   # or "debuginfo", "none", true (alias for "symbols"), false (alias for "none")
```

Passing `RUSTFLAGS="-C strip=symbols"` directly to `rustc` also works when overriding profiles in CI or container builds.

## 3. Interactions and Platform Nuances

- **Backtraces and crash diagnostics**: With `strip = "symbols"`, `RUST_BACKTRACE=1` outputs raw addresses without function names or line numbers unless external symbolication is configured. Services that rely on in-process symbolicated panic traces should prefer `strip = "debuginfo"` or pair stripping with split debuginfo.
- **Split debuginfo (`-C split-debuginfo`)**: On macOS (`dsymutil`/`.dSYM` bundles) and Linux (`packed` or `unpacked` DWARF `.dwp`/`.dwo`), debug info can be archived separately from the stripped production binary so crash reporters and profilers retain full symbolication without bloating deployed container images.
- **Windows MSVC**: MSVC places debug info in separate `.pdb` files rather than embedding DWARF inside the `.exe`/`.dll`, so `-C strip` has minimal size impact on MSVC binaries compared to ELF (Linux) and Mach-O (macOS).
- **Dynamic libraries (`cdylib`)**: Stripping removes internal symbols but preserves the dynamic export table needed by callers.

## 4. Verification Checklist

- Confirm binary size reduction and retained dynamic exports with `ls -lh`, `file`, `nm -D` (Linux ELF), or `nm -gU` (macOS Mach-O).
- Verify whether `RUST_BACKTRACE=1` meets production observability requirements before switching from `debuginfo` to `symbols`.

## 5. References

1. _The `rustc` Book -- Codegen Options (`strip`)_: https://doc.rust-lang.org/stable/rustc/codegen-options/index.html#strip
2. _Rust 1.58/1.59 `-C strip` stabilization context_: https://github.com/heroku/libcnb.rs/issues/319

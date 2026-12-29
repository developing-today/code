# Rust Reference: The `link_ordinal` Attribute for External Blocks

- **Primary Source**: [The Rust Reference -- External blocks](https://doc.rust-lang.org/reference/items/external-blocks.html) and [Rust 1.71.0 Release Notes](https://doc.rust-lang.org/beta/releases.html) (stabilized in Rust 1.71.0 on 2023-07-13 alongside `raw-dylib` and `import_name_type`)
- **Batch / Track**: `21513-b618` / Track D (`D817-D819`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Purpose

The `#[link_ordinal(N)]` attribute is applied to foreign function or static declarations inside an `extern` block to specify the **numeric export ordinal** used when `rustc` generates a Windows import library for a `#[link(name = "...", kind = "raw-dylib")]` dependency. Some Windows DLLs export symbols solely by ordinal (or expose stable ordinals without symbolic names), making name-based linking insufficient.

## 2. Syntax and Interaction with `raw-dylib`

```rust
#[cfg(all(windows, target_arch = "x86"))]
#[link(name = "exporter", kind = "raw-dylib")]
unsafe extern "stdcall" {
    #[link_ordinal(15)]
    fn imported_by_ordinal();
}
```

Key specification rules from the Rust Reference:

1. **Placement**: `#[link_ordinal(N)]` is valid only on declarations inside an `extern` block.
2. **Platform and Link Kind Constraint**: `kind = "raw-dylib"` is supported only on Windows targets; `link_ordinal` directs the compiler's generated import library entry to import the symbol by its numeric ordinal rather than by symbol name.
3. **FFI Safety Boundary**: As with all foreign declarations in `extern` blocks, calling imported functions or accessing imported statics requires `unsafe` (and `unsafe extern` blocks in Rust 2024 edition). Supplying an incorrect ordinal binds the declaration to the wrong DLL export entry at load time, causing immediate undefined behavior when invoked.
4. **Companion Features (Rust 1.71.0)**: Stabilized together with `raw-dylib` (allowing linking against Windows DLLs without requiring an external `.lib` import library at build time) and `import_name_type` (controlling name decoration on x86 Windows).

## 3. Specification and Design Takeaways

- **Zero-Import-Lib Windows FFI**: Combining `kind = "raw-dylib"` with `#[link_ordinal(N)]` eliminates the need to ship or generate external `.def`/`.lib` files when targeting ordinal-exported Windows APIs.
- **Strict Target Gating**: Always guard `raw-dylib` and `link_ordinal` blocks with `#[cfg(windows)]` (and architecture gates where calling conventions like `"stdcall"` or ordinals differ across `x86` vs `x86_64`/`aarch64`).

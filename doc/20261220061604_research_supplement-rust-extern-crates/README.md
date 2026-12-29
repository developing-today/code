# Research Supplement: The Rust Reference -- Extern Crates

- **Batch / Track**: `21513-b446` / Track D (`D592-D594`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _The Rust Reference -- Items: Extern crates_, `https://doc.rust-lang.org/reference/items/extern-crates.html`

## 1. Syntax and Namespace Binding

An `extern crate` declaration specifies a dependency on an external crate and binds it into the declaring scope in the **type namespace**:

```rust
ExternCrate -> extern crate CrateRef AsClause? ;
CrateRef    -> IDENTIFIER | self
AsClause    -> as ( IDENTIFIER | _ )
```

- **Default Crate Name**: When no `as` clause or crate-name override is supplied, the identifier names both the external crate and the local binding (for example, `extern crate std;` is equivalent to `extern crate std as std;`).
- **Aliasing**: `extern crate std as ruststd;` links against `std` while binding it locally under `ruststd`.
- **Self Import**: `extern crate self as my_alias;` binds the current crate under an explicit alias; the `as` clause is required when `CrateRef` is `self`.
- **Extern Prelude**: When an `extern crate` declaration appears at the crate root, the bound name is also added to the _extern prelude_, making it automatically in scope across all modules of the crate.

## 2. Crate Naming, Underscore Imports, and Edition Notes

- **Hyphen-to-Underscore Normalization**: Rust crate identifiers cannot contain hyphens (`-`), whereas Cargo package names can. When `Cargo.toml` does not specify an explicit library name, Cargo transparently replaces `-` with `_` (per RFC 940), e.g., package `hello-world` is imported as `extern crate hello_world;`.
- **Underscore Imports (`as _`)**: `extern crate foo as _;` links the crate without binding a name into scope. This is useful when a crate only needs to be linked (for example, for side effects or macro exports) and avoids unused-import warnings. The `#[macro_use]` attribute continues to import macros into the `macro_use` prelude even with `as _`.
- **Sysroot Crates in Rust 2018+**: Although Cargo passes `--extern` for dependencies listed in `Cargo.toml` (making `extern crate` largely unnecessary for regular dependencies since Rust 2018), sysroot crates shipped with `rustc` such as `proc_macro`, `alloc`, and `test` are not automatically passed via `--extern` by Cargo and still require an explicit `extern crate` declaration (e.g., `extern crate alloc;`).

## 3. The `#[no_link]` Attribute

- **Behavior**: Applying `#[no_link]` (MetaWord syntax) to an `extern crate` item prevents linking the external crate's compiled object/library code into the output artifact.
- **Primary Use Case**: Useful when only the macros of an external crate are needed (`#[no_link] extern crate other_crate;`).
- **Position and Duplicate Rules**: `#[no_link]` is only allowed on an `extern crate` declaration; `rustc` ignores it in other positions and lints against invalid placements or duplicate `#[no_link]` attributes on the same declaration (only the first has effect, and future compiler versions may turn these lints into hard errors).

## 4. Specification and Codebase Relevance

- **No-std and Proc-Macro Crates**: Explicit `extern crate alloc;` and `extern crate proc_macro;` remain normative requirements even in modern Rust editions.
- **Macro-Only Dependencies**: Using `#[no_link]` or `as _` clarifies intent in generated or minimal crates where linking overhead or namespace pollution must be avoided.

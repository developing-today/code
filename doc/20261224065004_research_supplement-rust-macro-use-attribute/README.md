# Rust Reference: The `macro_use` Attribute for Modules and External Crates

- **Primary Source**: [The Rust Reference -- Macros by example (`The macro_use attribute`)](https://doc.rust-lang.org/reference/macros-by-example.html) and [The Rust Reference -- Names (`[names.explicit.macro_use]`)](https://doc.rust-lang.org/reference/names.html)
- **Batch / Track**: `21513-b620` / Track D (`D820-D822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Dual Purpose in Rust Name Resolution

The built-in `#[macro_use]` attribute controls **textual macro scoping** and **crate-level macro imports** for declarative (`macro_rules!`) macros (and legacy procedural-macro imports). It serves two distinct roles depending on where it is placed:

1. **On a Module (`#[macro_use] mod inner;`)**:
   - Normally, a `macro_rules!` definition is textually scoped only to the remainder of the module in which it is defined and its submodules; its scope ends when the module closes.
   - Applying `#[macro_use]` to a module extends the textual scope of all macros defined inside that module so they remain visible to subsequent items in the parent module and sibling modules declared after it.
2. **On an `extern crate` Item (`#[macro_use] extern crate foo;`)**:
   - Introduces macros marked with `#[macro_export]` from crate `foo` into the macro prelude of the current crate (`[names.explicit.macro_use]`).
   - Accepts either the bare `MetaWord` form `#[macro_use]` (importing all exported macros from that crate) or the `MetaListIdents` form `#[macro_use(m1, m2)]` (importing only the explicitly listed macro names).

## 2. Conflict and Modern Edition Interactions

- **Duplicate `MetaListIdents` Imports**: The Rust Reference specifies defined behavior when multiple `MetaListIdents` `#[macro_use(...)]` attributes reference the same macro name, preventing silent ambiguity in macro resolution.
- **Contrast with `#[macro_export]` and Path-Based `use`**: While `#[macro_export]` places a macro alias into the defining crate's root so downstream crates (Rust 2018+) can import it via ordinary path-based `use some_crate::my_macro;`, `#[macro_use]` remains essential for module-local textual macro scoping (`#[macro_use] mod macros;`) and for crates that still load a dependency's macro prelude via `extern crate`.

## 3. Specification and Design Takeaways

- **Prefer Path-Based `use` Across Crates**: For cross-crate macro consumption in Rust 2018/2021/2024 editions, explicit `use dep::macro_name;` avoids polluting the crate-wide macro prelude and makes macro provenance obvious.
- **Keep Module Order Explicit**: When using `#[macro_use]` on an internal module, declare that module before any sibling modules that invoke its macros, because textual macro scoping is strictly source-order dependent.

# Research Supplement: Rust `#[no_link]` Attribute on `extern crate` Declarations

- **Batch**: `21513-b641` (`code-producer-seat`)
- **Track / Cells**: Track D (`D847-D849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference -- Extern crates (`[items.extern-crate.no_link]`): https://doc.rust-lang.org/reference/items/extern-crates.html

## Overview

In Rust, the `#[no_link]` attribute may be applied to an `extern crate` declaration to import compile-time items (such as macros) from an external crate while preventing the compiler from linking that crate's object code into the resulting binary or library.

## Normative Reference Rules

- **Syntax (`[items.extern-crate.no_link.syntax]`)**: Uses `MetaWord` syntax (`#[no_link]`), taking no arguments.
- **Allowed positions (`[items.extern-crate.no_link.allowed-positions]`)**: May only be applied to an `extern crate` declaration (e.g., `#[no_link] extern crate other_crate;`). Applying `#[no_link]` to any other item is ignored by `rustc` with a lint warning that may become a hard error in future compiler releases.
- **Duplicates**: `rustc` lints against repeated `#[no_link]` attributes on the same `extern crate` item with a future-compatibility warning.
- **Interaction with `#[macro_use]` and underscore imports**: Combining `#[no_link]` with `extern crate` allows macro-only consumption (`other_crate::some_macro!()`) without introducing a runtime link dependency on `other_crate`.

## Practical Engineering Notes

1. **Macro-only crates and `no_std` / FFI targets**: Useful when a crate provides declarative macros (`macro_rules!`) that expand purely to syntax or calls into `core`, and linking the crate's rlib/native symbols would be unnecessary or incompatible with a restricted target.
2. **Distinction from `-Z no-link`**: Unlike the unstable compiler flag `-Z no-link` (which suppresses final binary linking for the whole crate invocation), `#[no_link]` is a stable language attribute scoped to a single `extern crate` dependency.
3. **Edition 2018+ ergonomics**: Even in Rust 2018/2021/2024 where `extern crate` is generally optional, an explicit `#[no_link] extern crate foo;` remains the standard syntax when opting out of linking a specific crate.

## Applicability to `developing-today/code`

When auditing Rust `extern crate` declarations, macro-only dependencies, or minimal-linkage `no_std` crates in `developing-today/code`, enforce the `MetaWord` form and `extern crate`-only placement rule defined in `[items.extern-crate.no_link]`.

# Research Supplement: Rust Reference -- The `no_implicit_prelude` Attribute

- **Track / Cells**: Track D (`D805-D807`)
- **Batch**: `21513-b608` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference, _Preludes_ (`[names.preludes.no_implicit_prelude]`): https://doc.rust-lang.org/reference/names/preludes.html

## 1. Purpose and Syntax

In Rust, a **prelude** is a set of names implicitly queried during name resolution in every module of a crate (covering five prelude kinds: standard library prelude, extern prelude, language prelude, `macro_use` prelude, and tool prelude).

The `no_implicit_prelude` attribute (`#![no_implicit_prelude]` or `#[no_implicit_prelude]`) uses `MetaWord` syntax and disables implicit prelude injection for the attributed scope and all of its descendant modules.

## 2. Allowed Positions and Duplicates

- **Allowed positions**: May only be applied to the **crate root** (affecting all modules in the crate) or to a **module** (affecting that module and its descendants). `rustc` currently ignores uses in other positions with a lint that may become a hard error in the future.
- **Duplicates**: May appear multiple times on a form, though `rustc` lints against any occurrence after the first.

## 3. Excluded vs. Remaining Preludes

When `no_implicit_prelude` is active on a crate or module, it prevents four preludes from being brought into scope:

1. **Standard library prelude** (`std::prelude::*` or `core::prelude::*`),
2. **Extern prelude** (external crates passed via `--extern`),
3. **`macro_use` prelude** (macros imported via `#[macro_use] extern crate`), and
4. **Tool prelude** (tool namespace names such as `clippy` or `rustfmt`).

Crucially, the **language prelude** (built-in primitive types `bool`, `char`, `str`, `i8`..`i128`, `u8`..`u128`, `usize`, `isize`, `f32`, `f64`, plus built-in attributes and derive macros) is **always in scope** and is not disabled by `no_implicit_prelude`.

## 4. Practical Use in Macro Hygiene and Codegen Testing

Proc-macro authors and spec-gen code generators frequently wrap generated test modules in `#[no_implicit_prelude]` to verify that every generated path is fully qualified (e.g., `::core::option::Option`, `::core::result::Result`) and cannot be shadowed by user-defined types or broken in `#![no_std]` / `#![no_implicit_prelude]` downstream crates.

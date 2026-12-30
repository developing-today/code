# Research Supplement: Rust ABI Symbol & Section Attributes (`#[used]`, `#[link_section]`, `#[export_name]`)

- **Batch**: `21513-b282` (`Track D`, cells `D373`-`D375`)
- **Primary Source**: The Rust Reference -- Application Binary Interface (`https://doc.rust-lang.org/reference/abi.html`)
- **Scope**: Additive, docs-only Rust ABI and code-generation reference covering `#[used]` static retention, `#[unsafe(link_section = "...")]`, `#[unsafe(export_name = "...")]`, duplicate-attribute rules, and Rust 2024 Edition `unsafe(...)` requirements.

## 1. Attribute Matrix and Syntax

| Attribute                         | Syntax Form        | Allowed Positions                                                                     | Rust 2024 `unsafe(...)` Required?                  |
| :-------------------------------- | :----------------- | :------------------------------------------------------------------------------------ | :------------------------------------------------- |
| `#[used]`                         | `MetaWord`         | `static` items only                                                                   | No                                                 |
| `#[unsafe(link_section = "...")]` | `MetaNameValueStr` | Functions and `static` items                                                          | Yes (allowed without `unsafe` before Edition 2024) |
| `#[unsafe(export_name = "...")]`  | `MetaNameValueStr` | Functions and `static` items                                                          | Yes (collision with another symbol is UB)          |
| `#[unsafe(no_mangle)]`            | `MetaWord`         | `static` items, free functions, inherent associated functions, trait `impl` functions | Yes (unmangled symbol collision is UB)             |

## 2. `#[used]` Object-File Retention vs. Linker GC

Applying `#[used]` to a `static` forces `rustc` to keep the static symbol in the emitted object file (`.o`, `.rlib`, etc.) even when no other item in the crate references it. However, `#[used]` alone does **not** guarantee survival in the final linked binary: the platform linker remains free to garbage-collect unreferenced sections (e.g., under `--gc-sections`) unless external linker scripts or platform-specific keep directives preserve the section.

## 3. Safety Invariants and Duplicate-Attribute Rules

- **Section placement safety (`link_section`)**: Placing code or mutable statics into incompatible object-file sections (such as placing mutable data into a read-only section) can cause memory faults or undefined behavior, which is why Rust 2024 requires `#[unsafe(link_section = "...")]`.
- **Symbol collision safety (`export_name` / `no_mangle`)**: Custom exported symbol names bypass Rust's disambiguating mangler and can collide with symbols from other crates or C libraries, resulting in undefined behavior; combining `no_mangle` with `export_name` triggers a compiler lint.
- **Duplicate attributes**: For `used`, `link_section`, and `export_name`, only the **first** attribute on an item takes effect; subsequent duplicates trigger compiler lints (and a future-compatibility warning for `link_section`).

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It documents upstream Rust Reference ABI attribute rules for FFI and low-level systems work without modifying repository code or claiming compiled verification.

| Attribute                         | Syntax Form        | Allowed Positions                                                                     | Rust 2024 `unsafe(...)` Required?                  |
| :-------------------------------- | :----------------- | :------------------------------------------------------------------------------------ | :------------------------------------------------- |
| `#[used]`                         | `MetaWord`         | `static` items only                                                                   | No                                                 |
| `#[unsafe(link_section = "...")]` | `MetaNameValueStr` | Functions and `static` items                                                          | Yes (allowed without `unsafe` before Edition 2024) |
| `#[unsafe(export_name = "...")]`  | `MetaNameValueStr` | Functions and `static` items                                                          | Yes (collision with another symbol is UB)          |
| `#[unsafe(no_mangle)]`            | `MetaWord`         | `static` items, free functions, inherent associated functions, trait `impl` functions | Yes (unmangled symbol collision is UB)             |

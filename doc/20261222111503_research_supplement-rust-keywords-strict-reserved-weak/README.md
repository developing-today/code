# Research Supplement: The Rust Reference -- Keywords (Strict, Reserved, and Weak)

- **Track / Cells**: Track D (`D712-D714`)
- **Batch**: `21513-b536` (`code-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: The Rust Reference, "Keywords" (`https://doc.rust-lang.org/reference/keywords.html`) and "Identifiers" (`https://doc.rust-lang.org/reference/identifiers.html`)

## 1. Executive Summary

The Rust lexical grammar partitions keywords into three distinct categories -- **strict**, **reserved**, and **weak** -- to balance language evolution across Rust editions against backward compatibility for existing crates. Strict and reserved keywords cannot be used as ordinary identifiers (unless escaped as raw identifiers with `r#`), whereas weak keywords carry special syntactic meaning only in specific grammar positions and remain valid identifiers everywhere else.

## 2. Keyword Categories and Edition Transitions

1. **Strict Keywords**: Always carry syntactic meaning and cannot be used as plain identifiers (items, variables, function/field/type names, lifetimes, or labels).
   - **2015 Edition baseline**: `as`, `break`, `const`, `continue`, `crate`, `else`, `enum`, `extern`, `false`, `fn`, `for`, `if`, `impl`, `in`, `let`, `loop`, `match`, `mod`, `move`, `mut`, `pub`, `ref`, `return`, `self`, `Self`, `static`, `struct`, `super`, `trait`, `true`, `type`, `unsafe`, `use`, `where`, `while`.
   - **2018 Edition additions**: `async`, `await`, `dyn` (promoted from weak/contextual usage to strict keywords in Rust 2018+).
   - **2024 Edition additions**: `gen` (reserved/strict for generator blocks in Rust 2024).
2. **Reserved Keywords**: Not currently used in stable syntax (or reserved for future language features) and rejected as plain identifiers so future editions can adopt them without breaking code:
   - **2015+**: `abstract`, `become`, `box`, `do`, `final`, `macro`, `override`, `priv`, `typeof`, `unsized`, `virtual`, `yield`.
   - **2018+**: `try` (used for experimental `try` blocks).
3. **Weak Keywords**: Have special meaning only in specific syntactic contexts and remain valid plain identifiers elsewhere:
   - `macro_rules` (macro definition `macro_rules! name { ... }`).
   - `union` (item declaration `union Foo { ... }`).
   - `'static` (lifetime, though `static` itself is a strict keyword).
   - `safe` (2024 edition `unsafe extern` blocks for marking safe FFI items).
   - `raw` (2024 edition `&raw const` / `&raw mut` raw borrow operators).

## 3. Raw Identifiers (`r#`) and Path-Segment Exceptions

- **Escaping with `r#`**: Almost any strict or reserved keyword can be written as a raw identifier (e.g., `r#match`, `r#async`, `r#type`, `r#gen`) to interoperate with older editions, FFI symbols, or external schemas.
- **Unescapable path keywords**: Four keywords CANNOT be used even as raw identifiers (`r#crate`, `r#self`, `r#super`, `r#Self` are lexically rejected) because they have special module-path resolution semantics that cannot be disambiguated safely.
- **Macro hygiene and edition tokens**: Because tokens in declarative (`macro_rules!`) and procedural macros carry span/edition metadata, a macro defined in a 2015-edition crate can expand tokens containing `async` or `gen` as identifiers when invoked from a 2024-edition crate, and vice versa.

## 4. Relevance to Parser, Lexer, and Codegen Tooling

- **Edition-aware lexing**: Lexers and code generators targeting Rust must track the active edition (`2015`, `2018`, `2021`, `2024`) when deciding whether to emit `r#` escapes for generated identifiers (such as `r#async`, `r#try`, or `r#gen`).
- **Safe identifier sanitization**: Automated binding generators (FFI, protobuf, OpenAPI, SQL schema codegen) should escape all strict and reserved keywords across all editions with `r#`, and rename the four unescapable path keywords (`crate`, `self`, `Self`, `super`) with a suffix or prefix.

## 5. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm Rust Reference URLs resolve and keyword lists match the official Rust Reference edition tables.

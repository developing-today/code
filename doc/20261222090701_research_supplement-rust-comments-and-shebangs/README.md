# Rust Reference -- Comments, Doc Comments, and Shebang Lexical Rules

- **Batch**: `21513-b532` (`code-producer-seat`, Track D, cells `D706-D708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference -- Comments and Crates & Source Files (Shebang), `https://doc.rust-lang.org/reference/comments.html` and `https://doc.rust-lang.org/reference/crates-and-source-files.html#shebang`

## 1. Non-Doc Comments and Nesting

Rust defines two forms of non-documentation comments that are discarded as whitespace during lexing (after tokenization boundaries are established):

1. **Line comments (`// ...`)**: Extend from `//` to the next `\n` (LF) or end of file.
2. **Block comments (`/* ... */`)**: Delimited by `/*` and `*/`. Unlike C and C++, Rust block comments **nest arbitrarily**: every inner `/*` must be balanced by a matching `*/`, allowing developers to comment out regions that already contain block comments without premature termination.

### Subtle Lexing Edge Cases

- `////` (four or more slashes) is a **non-doc line comment**, not a doc comment.
- `/**/` is an **empty non-doc block comment** (not an unterminated doc comment).
- `/*** ... */` (three or more asterisks) is a **non-doc block comment**, not a doc comment.
- Isolated `\r` (CR not followed by `\n`) is disallowed inside doc comments and normalized in standard source files.

## 2. Documentation Comments and Attribute Desugaring

Documentation comments are **not** discarded by the lexer; `rustc` desugars them directly into `#[doc = "..."]` / `#![doc = "..."]` attributes during parsing so they participate in macro expansion, `rustdoc`, and lint checks (`missing_docs`, `broken_intra_doc_links`):

| Syntax        | Kind                    | Desugared Form      | Applies To                                    |
| ------------- | ----------------------- | ------------------- | --------------------------------------------- |
| `/// text`    | Outer line doc comment  | `#[doc = " text"]`  | Following item, field, variant, or macro arm. |
| `//! text`    | Inner line doc comment  | `#![doc = " text"]` | Enclosing crate, module, or block item.       |
| `/** text */` | Outer block doc comment | `#[doc = " text"]`  | Following item (supports nested `/* ... */`). |
| `/*! text */` | Inner block doc comment | `#![doc = " text"]` | Enclosing item (supports nested `/* ... */`). |

Because doc comments become attributes, placing an outer doc comment (`///`) where no item follows (for example, at the end of a block or before a `}` closing brace) is a **syntax error**, whereas a regular `//` comment is always valid there.

## 3. Shebang (`#!`) Stripping and Inner Attribute Disambiguation

A Rust source file may begin with a Unix shebang line (`#!`) -- for example, `#!/usr/bin/env -S cargo +nightly -Zscript` -- to enable direct execution on POSIX systems. However, `#!` also begins an **inner attribute** (`#![allow(dead_code)]`).

`rustc` resolves this ambiguity strictly at the start of the file (after an optional UTF-8 BOM `\u{FEFF}`):

1. If the file starts with `#!` **not** followed by optional whitespace/comments and `[`, the lexer strips the entire first line up to the first `\n` as a shebang.
2. If the file starts with `#![...]` (or `#!` followed by whitespace/comments and then `[`), it is parsed as a normal **inner attribute**, not stripped as a shebang.

### Practical Implications for Tooling and Linters

- Custom Rust lexers, formatters, and macro-free source scanners must implement both **nested block-comment counting** and **shebang-vs-inner-attribute lookahead** to avoid misparsing valid crates.
- Byte offsets for diagnostics still account for the stripped shebang line so line numbers match editor positions.

## 4. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify Rust Reference URLs (`https://doc.rust-lang.org/reference/comments.html`, `https://doc.rust-lang.org/reference/crates-and-source-files.html#shebang`), and confirm doc-comment desugaring and `////`/`/**/` edge cases.

# Rust Shebang Syntax and Inner-Attribute Disambiguation

- **Batch**: `21513-b548` (`offset-producer-seat`, Track D: `D727-D729`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Sources

This supplement captures the normative lexical rules for Rust source file shebangs and their disambiguation against inner attributes (`#![...]`), grounded in:

1. The Rust Reference, _Shebang_ (`https://doc.rust-lang.org/reference/shebang.html`).
2. The Rust Reference normative commit diff defining `r[shebang.position]` and `r[shebang.syntax-description]` (`https://rust.googlesource.com/rust-lang/reference/+/853831a06e30e72ea14054e0bce14505be56e8d7%5E%21/`).

## Lexical Position and Line Span (`r[shebang.position]`)

- A Rust source file may begin with a shebang line immediately at byte offset 0, or immediately after an optional UTF-8 byte order mark (BOM).
- A shebang starts with the two-character prefix `#!` and spans up to and including the first `U+000A` (LF) character, or through end-of-file (EOF) if no LF appears in the file.
- When recognized as a shebang, the entire prefix line is stripped by the lexer before normal token production begins.

## Inner-Attribute Disambiguation (`r[shebang.syntax-description]`)

Because Rust inner attributes also begin with `#!` (specifically `#![...]`), the lexer applies a lookahead disambiguation rule whenever a file starts with `#!`:

1. **Whitespace and non-doc comments are skipped**: If `#!` is followed by `[` after ignoring any intervening whitespace or non-doc comments (including nested block comments governed by `SHEBANG_NESTED_BLOCK_COMMENT`), the sequence is **not** a shebang and is lexed as an inner attribute instead.
2. **Doc comments are NOT skipped**: Intervening doc comments (`/*! ... */`, `/** ... */`, `///`, `//!`) do **not** count as ignorable comments for this lookahead. For example, `#! /*! */ [allow(unused)]` at the start of a file is treated as a shebang line rather than an inner attribute, because `/*! */` is a doc comment.
3. **Unterminated block comment text on a shebang line**: Text after `#!` that resembles an unterminated block comment (such as `#!/*`) does not trigger a lexical error; because no `[` follows valid ignorable trivia, the line is stripped as a shebang.

## Practical Implications for Spec and Tooling Authors

- **Lexers and formatters**: Any standalone Rust parser, linter, or code generator that strips leading shebangs with a naive `starts_with("#!") && !starts_with("#![")` check will misclassify files that place whitespace or `/* ... */` non-doc comments between `#!` and `[`, or conversely misclassify `#! /*! */ [...]` as an inner attribute.
- **BOM handling**: Tools reading raw UTF-8 bytes must strip or account for an optional leading UTF-8 BOM (`0xEF 0xBB 0xBF`) before testing for `#!`.
- **Error-free stripping**: Once the lookahead determines the line is a shebang, arbitrary bytes up to `U+000A` or EOF are discarded without running Rust comment or token validation on the shebang payload.

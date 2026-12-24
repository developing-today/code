# Research Supplement: Rust Reference -- Input Format and Lexical Preprocessing

- **Batch**: `21513-b543` (`code-producer-seat`)
- **Track / Cells**: Track D (`D721-D723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Reference, _Input format_ (`[input.syntax]`, `[input.encoding]`, `[input.byte-order-mark]`, `[input.crlf]`, `[input.shebang]`): <https://doc.rust-lang.org/reference/input-format.html>

## 1. Lexical Character Primitives

Before tokenization, the Rust Reference defines the input domain over Unicode scalar values (`[input.syntax]`):

- `CHAR`: `[U+0000-U+D7FF U+E000-U+10FFFF]` (any Unicode scalar value; UTF-16 surrogates are excluded).
- `ASCII`: `[U+0000-U+007F]`.
- `NUL`: `U+0000`.
- `EOF`: `! CHAR` (end of file or input).

Every Rust source file is interpreted as a sequence of Unicode characters encoded strictly in **UTF-8** (`[input.encoding.utf8]`). Non-UTF-8 inputs (including UTF-16 BE/LE files without or with invalid UTF-8 sequences) are rejected as compilation errors (`[input.encoding.invalid]`).

## 2. Ordered Preprocessing Pipeline

Prior to tokenization, `rustc` applies three deterministic preprocessing passes to a source file:

1. **Byte Order Mark (BOM) Removal (`[input.byte-order-mark]`)**: A leading UTF-8 BOM (`U+FEFF`, bytes `EF BB BF`) at the start of the file is stripped.
2. **Single-Pass CRLF Normalization (`[input.crlf]`)**: Each pair of `U+000D` (CR) immediately followed by `U+000A` (LF) is replaced by a single `U+000A` (LF). Crucially, this pass executes **once, not repeatedly**: a raw sequence `CR CR LF LF` normalizes to `CR LF LF`, leaving a surviving `CR LF` pair. Bare `U+000D` (CR) characters not followed by LF remain in place and are treated as whitespace (though disallowed inside doc comments).
3. **Shebang Removal (`[input.shebang]`)**: A leading `#!` line (distinguished from an inner attribute `#![...]`) is stripped at the start of a crate or source file.

## 3. Interaction with the `include!` Macro

When the `include!` macro reads an external file, it applies the same preprocessing transformations with one context-sensitive rule:

- **Byte order mark removal**: Always applied.
- **CRLF normalization**: Always applied.
- **Shebang removal**: Applied **only when `include!` is invoked in an item context**, not in expression or statement contexts.

## 4. Engineering Implications

- **Cross-Platform Source Portability**: Single-pass CRLF normalization ensures string literals and doc comments behave consistently across Windows and Unix checkouts, while rejecting bare CR in doc comments catches malformed line endings.
- **Tooling Parity**: Custom Rust lexers, formatters, or static analyzers must strip a leading UTF-8 BOM and run single-pass CRLF normalization before computing byte offsets or doc-comment spans to stay aligned with `rustc`.

# Research Supplement: Rust Reference -- Tokens, Literals, and Escape Rules

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track D (`D724-D726`)
- **Batch**: `21513-b545` (`code-producer-seat`)
- **Primary Source**:
  - The Rust Reference, _Tokens_ (`[lex.token.syntax]`, `[lex.token.literal]`): https://doc.rust-lang.org/reference/tokens.html

## 1. Lexical Token Taxonomy (D724)

In the Rust Reference (`[lex.token.syntax]`), tokens are the primitive grammar productions produced by the lexer from preprocessed input. Each token class is defined by a **regular** (non-recursive) language across six categories:

1. **Keywords**: Strict, reserved, and weak keywords with contextual grammar roles.
2. **Identifiers**: Standard and raw (`r#...`) identifiers following Unicode XID rules.
3. **Literals**: Character, string, raw string, byte, byte string, raw byte string, C string, raw C string, integer, and floating-point literals.
4. **Lifetimes and Loop Labels**: Leading apostrophe tokens (`'a`, `'_`, `'static`).
5. **Punctuation**: Single- and multi-character operators and structural punctuation.
6. **Delimiters**: Paired grouping tokens (`(...)`, `[...]`, `{...}`) that form token trees for macro expansion.

## 2. Literal Suffix Validity: Lexer/Macro vs. Expression/Pattern Split (D725)

A subtle and critical invariant in Rust's grammar (`[lex.token.literal.suffix.validity]`, `[lex.token.literal.suffix.parse]`) is the separation between **lexical suffix acceptance** and **semantic suffix validation**:

- **Lexical Level (Macros)**: **Any** literal token -- including character, string, byte, C-string, integer, and float literals -- may carry an arbitrary identifier-like suffix (e.g., `"hello"custom`, `'a'tag`, `42km`). Such tokens are lexically valid and are accepted verbatim by macro token-tree matchers (`$tt:tt`) and `literal` fragment specifiers, enabling custom DSLs inside procedural and declarative macros.
- **Expression and Pattern Level**: Outside macro-consumed token streams, literal expressions and literal patterns enforce strict suffix restrictions:
  - **Non-numeric literals** (character, string, byte, C-string) reject **all** suffixes.
  - **Integer literals** accept only the defined integer type suffixes (`i8`, `i16`, `i32`, `i64`, `i128`, `isize`, `u8`, `u16`, `u32`, `u64`, `u128`, `usize`).
  - **Floating-point literals** accept only the defined float type suffixes (`f32`, `f64`, and where stabilized/applicable, target float suffixes).

This two-phase rule prevents lexers from hardcoding semantic type tables while keeping macro hygiene and DSL extensibility intact.

## 3. Character, String, Byte, and C-String Escape Constraints (D726)

Rust defines strict escape rules across quoted literal families (`'...'`, `"..."`, `b'...'`, `b"..."`, `c"..."`, plus raw forms `r#"..."#`, `br#"..."#`, `cr#"..."#`):

| Escape Form                           | Syntax                         | Semantics & Constraints                                                                                                                                                                                                                                                                                            |
| ------------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 7-bit ASCII Hex                       | `\x00`..`\x7F`                 | Valid in character and UTF-8 string literals only up to `0x7F`; `\x80`..`\xFF` are **rejected** in `char`/`str` literals to prevent ambiguity between Unicode scalar values (`U+0080`..`U+00FF`) and raw UTF-8 bytes. Byte and C-string literals allow full 8-bit `\x00`..`\xFF` (except NUL `\x00` in C strings). |
| Unicode Scalar                        | `\u{...}`                      | 1 to 6 hexadecimal digits representing a valid Unicode Scalar Value (excluding UTF-16 surrogates `U+D800`..`U+DFFF`). Permitted in `char`, `str`, and `c"..."` literals (excluding `\u{0}` in C strings); disallowed in byte literals (`b'...'`, `b"..."`).                                                        |
| Whitespace & Control                  | `\n`, `\r`, `\t`, `\0`         | Line feed, carriage return, horizontal tab, and NUL (`\0` forbidden in C-string literals because C strings are NUL-terminated).                                                                                                                                                                                    |
| Quote & Backslash                     | `\\`, `\'`, `\"`               | Escapes literal backslash and quote delimiters.                                                                                                                                                                                                                                                                    |
| Line Continuation (`STRING_CONTINUE`) | `\` followed immediately by LF | Strips the backslash, the newline, and any immediately following horizontal whitespace (` `, `\t`) on the next line in non-raw string/byte-string/C-string literals.                                                                                                                                               |

## 4. Engineering Takeaways for Parsers and Spec Tooling

- **Keep Lexing Context-Free of Type Semantics**: Emit `(literal_kind, raw_payload, optional_suffix)` from the lexer so macro expanders receive intact suffixed literals while HIR/AST lowering validates suffixes strictly.
- **Enforce UTF-8 vs. Byte Escape Boundaries**: Unit-test `\x80` rejection in `str`/`char` alongside acceptance in `b"..."` and `c"..."`, plus NUL (`\0`, `\x00`, `\u{0}`) rejection in `c"..."` and `cr"..."`.
- **Normalize Line Continuations Carefully**: Handle `STRING_CONTINUE` after CRLF-to-LF preprocessing so Windows line endings do not break `\` + LF detection.

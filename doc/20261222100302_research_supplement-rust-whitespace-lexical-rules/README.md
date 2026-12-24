# Rust Reference -- Whitespace and Unicode `Pattern_White_Space` Lexical Rules

- **Batch**: `21513-b534` (`code-producer-seat`, Track D, cells `D709-D711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference -- Whitespace (`https://doc.rust-lang.org/reference/whitespace.html`) and Tokens (`https://doc.rust-lang.org/reference/tokens.html`)

## 1. Exact Lexical Whitespace Set (`Pattern_White_Space`)

Rust defines lexical whitespace strictly as the 11 Unicode scalar values carrying the **`Pattern_White_Space`** property (UAX #31), **not** the broader `White_Space` property returned by `char::is_whitespace()`:

| Code Point | Name                     | Notes                                                                                          |
| ---------- | ------------------------ | ---------------------------------------------------------------------------------------------- |
| `U+0009`   | Horizontal Tab (`\t`)    | Standard ASCII whitespace.                                                                     |
| `U+000A`   | Line Feed (`\n`)         | Line terminator.                                                                               |
| `U+000B`   | Vertical Tab             | Accepted as lexical whitespace.                                                                |
| `U+000C`   | Form Feed                | Accepted as lexical whitespace.                                                                |
| `U+000D`   | Carriage Return (`\r`)   | Normalized when paired in `\r\n`; isolated `\r` is rejected in literals/doc comments.          |
| `U+0020`   | Space (` `)              | Standard ASCII space.                                                                          |
| `U+0085`   | Next Line (NEL)          | C1 control whitespace in `Pattern_White_Space`.                                                |
| `U+200E`   | Left-to-Right Mark (LRM) | Bidirectional control; invisible in editors (linted by `text_direction_codepoint_in_literal`). |
| `U+200F`   | Right-to-Left Mark (RLM) | Bidirectional control; invisible in editors.                                                   |
| `U+2028`   | Line Separator           | Unicode line break.                                                                            |
| `U+2029`   | Paragraph Separator      | Unicode paragraph break.                                                                       |

### Key Distinction from `char::is_whitespace()`

Characters such as `U+00A0` (No-Break Space), `U+2003` (Em Space), and `U+3000` (Ideographic Space) return `true` for `char::is_whitespace()`, **but are syntax errors** when used as token separators in Rust source code because they are not in `Pattern_White_Space`.

## 2. Line-Ending Normalization and String Continuations

1. **CRLF Normalization**: Inside string literals (`"..."`), raw string literals (`r#"..."#`), byte string literals, and doc comments, `rustc` translates every `\r\n` sequence to a single `\n` (`U+000A`) so compiled string constants are identical across Windows and Unix checkouts.
2. **String Line Continuation (`\` + `\n`)**: In a non-raw string or byte string literal, a backslash immediately followed by `\n` (or `\r\n`) strips the newline and **all leading ASCII whitespace** (` `, `\t`, `\n`, `\r`) on the following line -- note that unlike general lexical whitespace, string line-continuation skips only ASCII space/tab/newline, not `U+200E`/`U+2028`.
3. **Significant Whitespace Boundaries**: Rust is mostly free-form, but whitespace is required to separate adjacent identifiers/keywords and to prevent maximal-munch merging (for example, `let x = y - 1` vs. token boundaries in declarative `macro_rules!`, or `..` vs. float literals).

## 3. Security and Tooling Implications

- **Trojan Source (CVE-2021-42574)**: Because `U+200E` and `U+200F` are valid lexical whitespace, `rustc` includes built-in deny-by-default lints (`text_direction_codepoint_in_comment`, `text_direction_codepoint_in_literal`) against bidirectional override attacks; custom lexers should mirror UAX #31 `Pattern_White_Space` exactly.

## 4. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify Rust Reference URL (`https://doc.rust-lang.org/reference/whitespace.html`), and confirm the 11 `Pattern_White_Space` code points.

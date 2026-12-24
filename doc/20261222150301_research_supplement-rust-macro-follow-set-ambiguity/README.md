# Research Supplement: Rust Reference -- Macro Follow-Set Ambiguity Formal Specification

- **Batch**: `21513-b541` (`code-producer-seat`)
- **Track / Cells**: Track D (`D718-D720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference -- _Macro follow-set ambiguity formal specification_: <https://doc.rust-lang.org/reference/macro-ambiguity.html>

## 1. Why Follow-Set Restrictions Exist

Rust's `macro_rules!` parser (`macro parser`) parses invocation token trees using a grammar derived from all matcher arms while delegating typed metavariables (`$x:expr`, `$t:ty`, `$p:pat`, `$s:stmt`, `$v:vis`, etc.) to the core Rust parser. If arbitrary tokens were permitted immediately after a fragment specifier, future Rust grammar additions (new binary operators, type constructors, or pattern syntax) could silently change where a fragment ends and break existing macros. The Reference therefore formalizes strict **matcher invariants** based on permitted **FOLLOW sets**.

## 2. Fragment Specifiers and Permitted Follow Sets

Each metavariable fragment specifier restricts which token(s) may legally follow it in a matcher (either directly or across nullable repetitions `$(...)*` / `$(...)?`):

| Fragment Specifier                                            | Allowed Direct Follow Tokens (Summary)                                                                            |
| ------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `expr`, `stmt`                                                | `=>`, `,`, `;` (plus closing delimiters `)`, `]`, `}`)                                                            |
| `pat` (Edition 2021+)                                         | `=>`, `,`, `=`, `if`, `in` (plus closing delimiters)                                                              |
| `pat_param`                                                   | `=>`, `,`, `=`, `\|`, `if`, `in` (plus closing delimiters)                                                        |
| `path`, `ty`                                                  | `{`, `[`, `=>`, `,`, `>`, `=`, `:`, `;`, `\|`, `as`, `where`, and `$block`                                        |
| `vis`                                                         | `,`, any identifier other than a non-raw `priv`, any token that can start a `type`, or `$ident` / `$ty` / `$path` |
| `block`, `ident`, `tt`, `item`, `lifetime`, `literal`, `meta` | Any token (unrestricted follow set)                                                                               |

### Key Formal Rules (`FIRST` / `FOLLOW` Composition)

1. **Repetition separators and tails**: Inside `$( M ) sep *`, the separator `sep` must lie in `FOLLOW(M)`, and because `*` or `?` can match zero times, anything following the repetition must also be compatible with both `M` (for `+`/`*`) and the element preceding the repetition (for `*`/`?`).
2. **Left-to-right determinism**: Matchers are checked statically at macro-definition time (even if the macro is never invoked), rejecting ambiguous follow tokens with a compile error (`$x:expr` is not followed by `=>`, `,`, or `;`).
3. **Edition sensitivity (`pat` vs `pat_param`)**: Rust 2021 expanded `$p:pat` to match top-level or-patterns (`A | B`), removing `|` from `FOLLOW(pat)` and introducing `pat_param` for macros that intentionally use `|` as a delimiter.

## 3. Practical Macro Authoring Patterns

1. **Use explicit separators**: Terminate `$e:expr` with `,`, `;`, or `=>`, and wrap structured clauses in matched delimiters `(...)`, `[...]`, or `{...}` to isolate follow sets cleanly.
2. **Reach for `$tt` only when necessary**: Token-tree munchers (`$($t:tt)*`) bypass fragment follow-set constraints because `tt` has an unrestricted follow set, at the cost of deeper recursion (interacting with `#![recursion_limit]`).
3. **Prefer `pat_param` when matching `|`-separated arms**: Preserves Edition 2021+ compatibility without re-parsing raw token trees.

## 4. Primary References

- The Rust Reference, _Macro follow-set ambiguity formal specification_: <https://doc.rust-lang.org/reference/macro-ambiguity.html>

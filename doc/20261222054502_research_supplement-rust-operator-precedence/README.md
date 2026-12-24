# Research Supplement: The Rust Reference -- Expression Precedence and Associativity

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track D (`D697-D699`)
- **Primary Standard**: The Rust Reference -- _Expressions_ (Expression Precedence & Associativity)
- **Related Sections**: Operators, Range Expressions, Closures, Control-Flow Expressions, Macro Transcription
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Motivation

Rust's expression grammar defines a strict precedence hierarchy across 18 tiers from path resolution down to `return`/`break`/`yield` and assignment operators. Unlike C and C++, Rust explicitly marks comparison operators as **non-associative** (requiring parentheses to chain), places bitwise operators tighter than comparisons, and defines explicit disambiguation rules around `as` casts, `..` ranges, closures, and block-like expressions.

## 2. Complete Precedence Hierarchy (Highest to Lowest)

| Tier | Operators / Forms                                                         | Associativity           | Notes                                                         |
| :--- | :------------------------------------------------------------------------ | :---------------------- | :------------------------------------------------------------ |
| 1    | Paths (`a::b`)                                                            | Left-to-right           | Highest binding                                               |
| 2    | Method calls (`x.f()`), field expressions (`x.a`), tuple indexing (`x.0`) | Left-to-right           | `.await` also binds at postfix tier                           |
| 3    | Function calls (`f()`), array indexing (`a[i]`)                           | Left-to-right           | Postfix                                                       |
| 4    | `?` (try / error propagation)                                             | Left-to-right           | Postfix; binds tighter than unary `*`, `&`, `-`, `!`          |
| 5    | Unary `-`, `*`, `!`, `&`, `&mut`, `&raw const`, `&raw mut`                | Right-to-left (prefix)  | Prefix unary operators                                        |
| 6    | `as` (type cast)                                                          | Left-to-right           | Binds looser than unary (`-1 as u32` parses as `(-1) as u32`) |
| 7    | `*`, `/`, `%`                                                             | Left-to-right           | Multiplicative                                                |
| 8    | `+`, `-`                                                                  | Left-to-right           | Additive                                                      |
| 9    | `<<`, `>>`                                                                | Left-to-right           | Bitwise shifts                                                |
| 10   | `&`                                                                       | Left-to-right           | Bitwise AND                                                   |
| 11   | `^`                                                                       | Left-to-right           | Bitwise XOR                                                   |
| 12   | `                                                                         | `                       | Left-to-right                                                 | Bitwise OR                   |
| 13   | `==`, `!=`, `<`, `>`, `<=`, `>=`                                          | **Require parentheses** | Non-associative; `a < b < c` is a syntax error                |
| 14   | `&&`                                                                      | Left-to-right           | Lazy logical AND (short-circuiting)                           |
| 15   | `                                                                         |                         | `                                                             | Left-to-right                | Lazy logical OR (short-circuiting)                |
| 16   | `..`, `..=`                                                               | **Require parentheses** | Range constructors; looser than `                             |                              | ` (`a                                             |     | b..c`parses as`(a |     | b)..c`) |
| 17   | `=`, `+=`, `-=`, `*=`, `/=`, `%=`, `&=`, `                                | =`, `^=`, `<<=`, `>>=`  | **Right-to-left**                                             | Assignment evaluates to `()` |
| 18   | `return`, `break`, closures (`                                            | x                       | expr`)                                                        | Right-to-left (prefix)       | Lowest; consumes the full expression to the right |

## 3. High-Impact Parsing Rules and Footguns

1. **Postfix `?` vs. Prefix `*` / `&`**: `*x?` parses as `*(x?)`, not `(*x)?`. Similarly, `&x?` parses as `&(x?)`, and `x.await?` parses as `(x.await)?`.
2. **Unary Negation vs. Method Call**: Because method calls (Tier 2) bind tighter than unary `-` (Tier 5), `-1i32.abs()` parses as `-(1i32.abs()) == -1`, not `(-1i32).abs() == 1`. Parentheses are mandatory when calling methods on negated literals.
3. **Bitwise Operators vs. Comparisons (Divergence from C)**: In Rust, bitwise `&`, `^`, and `|` (Tiers 10--12) bind **tighter** than comparison operators `==`, `!=`, `<`, `>` (Tier 13), reversing C's historical precedence. Thus `a & b == c` parses as `(a & b) == c` in Rust (whereas C parses it as `a & (b == c)`).
4. **Non-Associative Comparisons**: Chaining `a == b == c` or `0 < x < 10` is a hard parse error rather than evaluating `(a == b) == c`.
5. **Right-Associative Assignment**: `a = b = c` parses as `a = (b = c)`. Since assignment evaluates to `()`, `a` receives `()` (which only type-checks if `a: ()`).
6. **Range Expressions and Block Restrictions**: Inside `if`, `while`, `match`, and `for` scrutinees, struct literal syntax is disallowed to avoid ambiguity with `{ ... }` blocks, and `..` binds looser than `||`, so `x..y + 1` parses as `x..(y + 1)` while `x..=y` cannot be chained without parentheses.
7. **Evaluation Order vs. Precedence**: Precedence determines parse tree grouping, not side-effect evaluation order. Rust generally evaluates operands left-to-right, except assignment expressions (`lhs = rhs` and compound assignments `lhs += rhs`), which evaluate `rhs` before evaluating the `lhs` place expression.

## 4. Implementation & Audit Checklist for Spec-Gen

- Model comparisons (`==`, `!=`, `<`, `>`, `<=`, `>=`) and ranges (`..`, `..=`) as non-associative in parser/spec tables so chained forms are rejected at parse time.
- Preserve the Rust-specific ordering where bitwise `&`, `^`, `|` bind tighter than comparison operators (unlike C/C++).
- Keep unary prefix operators looser than postfix method calls / `.await` / `?`, and tighter than `as` casts.
- Document assignment evaluation order (`rhs` before `lhs`) separately from parse associativity (right-to-left).

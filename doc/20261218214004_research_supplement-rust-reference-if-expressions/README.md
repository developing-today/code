# Research Supplement: The Rust Reference -- `if` Expressions and `if let` Chains

- **Batch**: `21513-b365` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D484`-`D486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _`if` expressions_ -- https://doc.rust-lang.org/reference/expressions/if-expr.html

## 1. Syntax, Type Unification, and Divergence Rules (D484)

An `if` expression (`ExpressionWithBlock`) evaluates a condition (`Expression` except `StructExpression`, or a `LetChain`) and executes the matching arm:

- **Uniform Arm Type Requirement**: All arms of an `if` / `else if` / `else` chain MUST unify to the same type. If the final `else` branch is omitted, the implicit fallback evaluates to `()`, so the consequent block MUST also have type `()` (or diverge with `!`).
- **Divergence Semantics (`[expr.if.diverging]`)**: An `if` expression diverges (has type `!`) if EITHER:
  1. The condition expression itself diverges (e.g., `if return { ... }`), OR
  2. **All** arms (including an explicit `else` arm) diverge (e.g., `if cond { loop {} } else { panic!() }`).
     An `if` without an `else` arm whose condition does not diverge evaluates to `()`, NOT `!`, even if the `then` block diverges.

## 2. `if let`, Or-Patterns, and Edition 2024 `let` Chains (D485)

- **`if let` Pattern Matching**: `if let PAT = EXPR { ... }` binds pattern variables into the consequent block when `EXPR` matches `PAT` (supporting top-level `|` or-patterns with the same semantics as `match`, e.g., `if let E::X(n) | E::Y(n) = v`).
- **`let` Chains (`&&`, Rust 2024 Edition)**:
  - Multiple boolean expressions and `let PAT = EXPR` conditions can be chained left-to-right with `&&`, short-circuiting on the first `false` or refuted pattern; variables bound by earlier `let` operands are in scope for subsequent operands in the chain and the consequent block.
  - **No Unparenthesized `||` in `let` Chains (`[expr.if.chains.or]`)**: If any condition operand in a chain is a `let` pattern, no operand in that chain may be a top-level `||` lazy boolean expression due to scrutinee precedence ambiguity; `||` subexpressions MUST be explicitly parenthesized (e.g., `if let Some(x) = foo && (c1 || c2)`).
  - **Edition Gate**: Prior to the 2024 edition, `let` chains are not supported.

## 3. Spec-Gen Invariants and Test Targets (D486)

- **Rust `if` / `if let` Compiler Test Targets**:
  1. Verify `if cond { 1 }` without an `else` branch fails type checking (`E0317`) because the implicit `else` has type `()` instead of `{integer}`.
  2. Verify `fn f(c: bool) -> ! { if c { loop {} } else { loop {} } }` compiles as diverging (`!`), while omitting `else` fails because the `if` expression has type `()`.
  3. Verify `if let Some(x) = opt && x > 0` compiles under Rust 2024 edition with `x` in scope in the second operand, and rejects unparenthesized `if let Some(x) = opt && a || b`.
  4. Verify `if let E::X(n) | E::Y(n) = v` binds `n` identically across both variants and skips the body when `v` is `E::Z(_)`.
- **Primary Source**: The Rust Reference, *`if` expressions* -- https://doc.rust-lang.org/reference/expressions/if-expr.html
  An `if` without an `else` arm whose condition does not diverge evaluates to `()`, NOT `!`, even if the `then` block diverges.

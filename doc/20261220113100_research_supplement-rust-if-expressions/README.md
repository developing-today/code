# Research Supplement: Rust Reference -- `if` Expressions

- **Batch / Track / Cells**: `21513-b440` / Track D / `D583-D585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference, "If expressions" (`https://doc.rust-lang.org/reference/expressions/if-expr.html`)

## 1. Syntax, Evaluation, and Type Unification

An `if` expression evaluates one or more conditions and branches to a consequent block (`BlockExpressionNoInnerAttributes`), optionally followed by `else` plus either another `if` expression (`else if`) or a fallback block:

- **Grammar Restriction**: Direct `StructExpression` literals are excluded from condition expressions (`Expression except StructExpression`) so the opening `{` of the consequent block is unambiguous.
- **Result Value**: An `if` expression evaluates to the value of the executed block, or `()` when no `else` branch is present and the condition is false.
- **Type Unification**: Every branch of an `if` expression must unify to the same type. Consequently, an `if` without an `else` must have a consequent block of type `()` (or `!`).
- **Divergence (`!`)**: An `if` expression diverges (has type `!`) if its condition diverges or if all arms diverge (for example, `if true { loop {} } else { loop {} }`).

## 2. `if let` Patterns and Or-Patterns

- **Refutable Matching**: `if let Pattern = Scrutinee { ... }` evaluates the consequent block when `Scrutinee` matches `Pattern`, binding pattern variables inside the consequent scope; otherwise it skips to `else if` or `else`.
- **Or-Patterns (`|`)**: Multiple alternative patterns may be combined with `|` (e.g., `if let E::X(n) | E::Y(n) = v`), following the same binding consistency rules as `match` arms.

## 3. Let Chains (`&&`) and `||` Precedence Guardrail

- **Chained Conditions**: Multiple boolean expressions and `let Pattern = Scrutinee` conditions can be chained with `&&` (left-to-right short-circuiting), replacing deeply nested `if let` pyramids.
- **No Unparenthesized `||` in Let Chains**: When any operand in a chain is a `let` pattern, unparenthesized lazy `||` expressions are disallowed as condition operands to prevent parsing ambiguity with the `let` scrutinee; parenthesizing `(cond1 || cond2)` is required.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.

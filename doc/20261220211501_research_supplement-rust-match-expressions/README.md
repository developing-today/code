# Research Supplement: Rust Reference -- Match Expressions

- **Batch / Track**: `21513-b460` / Track D (`D610-D612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference, "Match expressions": https://doc.rust-lang.org/reference/expressions/match-expr.html

## 1. Scrutinee Semantics: Place vs. Value Expressions

A `match` expression branches sequentially on patterns from top to bottom and selects the first matching arm:

- **Value expression scrutinee**: Evaluated into a temporary location first; the temporary is compared sequentially against arm patterns, and lifetimes derived from it are bounded by the match's temporary drop scope.
- **Place expression scrutinee**: Does not allocate a temporary location; matching inherits the lifetime of the place expression itself, though by-value bindings may still copy or move from the place depending on the binding mode (`move`, `copy`, or reference).

## 2. Typing, Divergence, and Or-Patterns

- **Overall match type**: The type of a `match` expression is the least upper bound (LUB) of the types of its individual arms.
- **Empty match**: A `match` with zero arms diverges and has the never type `!`.
- **Or-patterns (`|`)**: Multiple patterns joined by `|` are tested left-to-right. Every identifier bound in one alternative of an `|`-separated pattern must appear in all alternatives of that arm with the exact same type and binding mode.

## 3. Match Guards and Guard Chains

Match arms accept optional `if` guards (`MatchArmGuard -> if MatchConditions`) evaluated only after the arm's pattern matches:

- **Boolean and `let` guard chains**: Guards may be boolean expressions or `&&`-chained conditions combining boolean expressions and conditional `let Pattern = Scrutinee` matches.
- **Short-circuit order**: Conditions evaluate left-to-right like `&&`, stopping at the first `false` expression or failed `let` match.
- **Precedence restriction**: When any guard operand is a `let` pattern, `||` lazy boolean expressions are disallowed as top-level guard operands to avoid ambiguity with the `let` scrutinee; excluded unparenthesized guard conditions include lazy booleans, range expressions, and assignment expressions.

## 4. Attributes on Match Expressions and Arms

- **Outer attributes on arms**: Permitted on individual match arms, where only `cfg` and lint check attributes carry semantic meaning.
- **Inner attributes**: Permitted directly after the opening `{` of the `match` expression, following the same rules as block expressions.

## 5. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No compiler, language-runtime, or test source files are modified.

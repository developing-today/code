# Research Supplement: Rust Diverging Expressions and Control-Flow Type Coercion

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track D (`D694-D696`)
- **Batch**: `21513-b523` (`offset-producer-seat`)
- **Canonical Sources**:
  - The Rust Reference (Expressions -- Diverging expressions & Never type `!`): https://doc.rust-lang.org/reference/types/never.html
  - The Rust Reference (Type Coercions -- Uninhabited / Never coercions): https://doc.rust-lang.org/reference/type-coercions.html

## Overview

In Rust, a **diverging expression** is an expression whose evaluation never produces a normal return value to its enclosing context because it unconditionally transfers control away (via `return`, `break`, `continue`, an infinite `loop {}` without `break`, a call to a `-> !` function such as `panic!()` or `std::process::exit`, or an exhaustive `match` on an uninhabited type). Diverging expressions have the **never type** `!`, which can coerce to any target type `T` so control-flow branches unify cleanly during type inference.

## Typing and Coercion Mechanics

1. **Bottom-Type Coercion**: Because `!` is uninhabited, a diverging branch in an `if`/`else` or `match` arm coerces to the concrete type of the sibling arms (`let x: i32 = match opt { Some(v) => v, None => return };`).
2. **Propagation Through Compound Expressions**: If any mandatory sub-expression in a tuple, array, struct literal, function call, or binary operator diverges, evaluation never reaches the remaining operands (in left-to-right evaluation order), and the compiler emits an `unreachable_code` lint for subsequent expressions while treating the enclosing expression as diverging.
3. **Fallback Behavior (`!` vs. `()` )**: When a diverging expression's type is unconstrained by surrounding inference (for example, `let x = return;` or `panic!()` passed to a generic function `fn foo<T>() -> T` with no concrete type hint), Rust's type-inference fallback historically defaulted unconstrained diverging type variables to `()`, with ongoing edition-gated stabilization toward `!` (Rust 2024 never-type fallback changes).

## Practical Implications

- **Exhaustiveness with Uninhabited Types**: Matching on `Result<T, std::convert::Infallible>` allows empty-arm or direct destructuring without runtime branching because `Infallible` is an uninhabited enum isomorphic to `!`.

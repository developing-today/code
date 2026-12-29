# Research Supplement: Rust Reference -- Never Type (`!`) and Diverging Expressions

- **Track / Cells**: Track D (`D427`-`D429`)
- **Batch**: `21513-b323`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Never type - The Rust Reference](https://doc.rust-lang.org/reference/types/never.html)
  - [Type coercions - The Rust Reference](https://doc.rust-lang.org/reference/type-coercions.html)
  - [Loop expressions - The Rust Reference](https://doc.rust-lang.org/reference/expressions/loop-expr.html)
  - [Enumerations - The Rust Reference](https://doc.rust-lang.org/reference/items/enumerations.html)

## 1. Core Definition and Uninhabited Semantics

In Rust, the never type `!` is a primitive type with **no values**. It represents computations that never complete normally -- referred to in the Rust Reference as **diverging computations**. Because no runtime value of type `!` can ever be constructed, any expression whose evaluation is guaranteed not to produce a value (such as `return`, `break`, `continue`, `panic!()`, or an infinite `loop` with no reachable non-diverging `break`) carries the never type or diverges.

## 2. Coercion Rules (`[coerce.types.never]`)

The Rust Reference specifies that `!` can coerce to **any other type `T`** at coercion sites (`[coerce.site.intro]`). Coercion sites include:

- `let` bindings and function results (final expression of a block without a trailing semicolon, or an operand of `return`).
- Assigned value operands in assignment expressions.
- Coercion-propagating expressions (such as array elements, tuples, blocks, `if`/`else` branches, and `match` arms), where coercion propagates recursively to relevant sub-expressions.

In Least Upper Bound (LUB) coercions (`[coerce.least-upper-bound]`), such as determining a common type across `if` branches or `match` arms, diverging arms of type `!` unify cleanly with concrete types in sibling arms (for example, `let x: u32 = match opt { Some(v) => v, None => return };`).

## 3. Diverging Control Flow (`loop`, `break`, Blocks)

- **Loops**: A `loop` expression is diverging when it has no `break` targeting it, or when all `break` operands targeting that loop are themselves diverging.
- **Blocks**: A block expression is diverging if an expression statement within it diverges (and control cannot skip past it) or if its tail expression diverges; if control can reach a non-diverging tail expression (such as `if true { () } else { return }`), the enclosing block is not diverging.
- **Control-Flow Boundaries**: Control-flow operators like `break` cannot cross `async` block or closure boundaries (the Rust Reference notes `error[E0267]` for `break` inside an `async move` block nested inside a `loop`).

## 4. Contrast with Zero-Variant Enumerations

Under `[items.enum.empty.uninhabited]`, a zero-variant enumeration (e.g., `enum ZeroVariants {}`) is also uninhabited and has no valid values, so it cannot be instantiated. However, the Rust Reference explicitly distinguishes it from `!`:

- Zero-variant enums are **equivalent to the never type in inhabitance**, **but they cannot be implicitly coerced into other types**.
- Assigning a value of type `ZeroVariants` (obtained via a diverging expression such as `panic!()`) to a variable of type `u32` produces a mismatched-type compiler error, whereas `!` coerces implicitly at any coercion site.

## 5. Engineering Takeaways for Compiler and Spec Verification

1. **Coercion Site Completeness**: Type checkers and spec generators must treat `!` as a universal bottom type only at defined coercion sites and LUB unification points, not as an arbitrary subtype everywhere.
2. **Uninhabited vs. Coercible**: Do not conflate user-defined uninhabited types (`enum Empty {}`) with `!`; automatic coercion is a built-in property of `!`, not a general property of all uninhabited ADTs.
3. **Loop Divergence Analysis**: Determining whether a `loop` diverges requires inspecting every `break` targeting that specific loop label and verifying whether all reachable `break` operands diverge.

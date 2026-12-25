# Research Supplement: The Rust Reference -- `match` Expressions

- **Batch**: `21513-b359` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D475`-`D477`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _`match` expressions_ -- https://doc.rust-lang.org/reference/expressions/match-expr.html

## 1. Scrutinee Evaluation as a Place Expression and Binding Modes (D475)

A `match` expression evaluates its **scrutinee** in a **place expression context**, meaning matching on a place (such as a local variable or dereference) does NOT automatically move the scrutinee unless a matched arm's pattern binds by-value (`move`) to a non-`Copy` field:

- **Default Binding Modes (Match Ergonomics)**: When a non-reference pattern matches against a shared (`&T`) or mutable (`&mut T`) reference, the compiler automatically dereferences and shifts the default binding mode from `move` to `ref` (or `ref mut` when descending through `&mut` without crossing a `&`).
- **Temporary Lifetime Extension**: If the scrutinee is a value expression (e.g., `match foo() { ... }`), its temporary lives for the entire `match` expression (including all arm bodies) and is dropped at the end of the `match` (after the selected arm finishes).
- **Or-Patterns (`|`)**: An arm may combine multiple patterns (`A(x) | B(x) => ...`), provided every alternative binds the exact same set of variable names with identical types and binding modes.

## 2. Match Guards, Shared Bindings, and Exhaustiveness (D476)

- **Match Guards (`if expr`)**:
  - Evaluated **after** the arm's pattern matches; if the guard evaluates to `false`, matching continues sequentially to subsequent arms.
  - Because a guard may evaluate to `false` and fall through, by-value bindings in the pattern are accessible inside the guard as **shared references** (`&T`) rather than moved values (preventing the scrutinee from being partially moved before the arm is committed).
  - With an or-pattern (`P1 | P2 if guard`), the guard applies to the **entire** or-pattern (not only `P2`) and is evaluated once per matching alternative.
- **Exhaustiveness Checking**:
  - The compiler statically requires that the set of unguarded arms covers every inhabited value of the scrutinee type; **guarded arms are NOT counted toward exhaustiveness** because the compiler does not prove arbitrary boolean guards true.
  - Uninhabited types (e.g., `!` or `enum Empty {}`) allow an empty `match x {}` with zero arms (provided the scrutinee is known to be initialized/valid).

## 3. Spec-Gen Invariants and Test Targets (D477)

- **Arm Type Coercion**: All match arms must unify to a single result type (via LUB coercion); diverging arms (`return`, `break`, `panic!()`, type `!`) unify with any target type.
- **Rust Compiler & Type-System Test Targets**:
  1. Verify a `match` on an `enum` where all variants are covered ONLY by guarded arms (`if true`) fails exhaustiveness checking (`E0004`).
  2. Verify matching a non-`Copy` local variable with `match s { ref r => ..., }` or `match s { _ => ... }` does NOT move `s` out of scope.
  3. Verify `A(x) | B(y) => ...` (mismatched bindings across or-pattern branches) fails compilation cleanly (`E0408`).
  4. Verify an arm with `if guard` that returns `false` falls through to the next matching arm without moving or dropping the scrutinee prematurely.
- **Primary Source**: The Rust Reference, *`match` expressions* -- https://doc.rust-lang.org/reference/expressions/match-expr.html

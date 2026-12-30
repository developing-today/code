# Research Supplement: Rust Reference -- Loop Expressions

- **Batch / Track / Cells**: `21513-b437` / Track D / `D580-D582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference, "Loop expressions" (`https://doc.rust-lang.org/reference/expressions/loop-expr.html`)

## 1. The Four Loop Forms and Labeled Blocks

The Rust Reference defines four loop expression forms, plus labeled block expressions that participate in `break` targeting:

1. **Infinite `loop` (`loop { ... }`)**: Executes its body repeatedly until exited by `break`, `return`, panic, or another diverging control transfer.
2. **Predicate `while` (`while expr { ... }`)**: Evaluates a boolean condition before each iteration; exits with `()` when the condition evaluates to `false`.
3. **Pattern `while let` (`while let PAT = expr { ... }`)**: Repeatedly evaluates the scrutinee and matches against `PAT` (supporting `|` or-patterns), executing the body while the pattern matches and exiting with `()` on mismatch.
4. **Iterator `for` (`for PAT in expr { ... }`)**: Desugars via `IntoIterator::into_iter` and repeated `Iterator::next` calls, binding each `Some(val)` to `PAT` until `None` is returned.
5. **Labeled Block Expressions (`'label: { ... }`)**: Support targeted `break 'label value` to exit early with a value, but do **not** support `continue`.

## 2. Labels, `break`, and `continue`

- **Loop Labels**: Any loop (or block) may be prefixed with a lifetime-like label (`'outer: loop { ... }`). Inner loops may target an enclosing label via `break 'outer` or `continue 'outer`, provided the target does not cross a function, closure, or `async` block boundary.
- **`break` with Value**:
  - Permitted in `loop` expressions and labeled block expressions (`break expr` or `break 'label expr`).
  - **Not permitted** with a non-unit value in `while`, `while let`, or `for` loops; those loop forms always evaluate to the unit type `()`.
- **`continue`**: Skips the remainder of the current iteration and transfers control back to the loop header (re-evaluating the condition or advancing the iterator). Valid for all four loop forms, but rejected on labeled block expressions.

## 3. Type Checking and Divergence (`!`)

- **Infinite `loop` Without `break`**: A `loop` expression that contains no reachable `break` targeting it has the never type `!`, allowing it to coerce to any expected type.
- **Infinite `loop` With `break`**: Every `break` targeting the same `loop` (or labeled block) must have a type that unifies with the expression's result type; a bare `break;` supplies `()`.
- **Expression Types of `break` and `continue`**: Both `break` and `continue` expressions themselves have type `!` because control never continues normally past them.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.

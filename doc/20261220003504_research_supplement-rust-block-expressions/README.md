# Research Supplement: Rust Reference -- Block Expressions

- **Batch / Cell**: `21513-b419` / Track D (`D556-D558`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [The Rust Reference: Block expressions](https://doc.rust-lang.org/reference/expressions/block-expr.html)

## 1. Grammar and Evaluation Semantics

A Rust block expression has the form `{ InnerAttribute* Statements? }`, consisting of optional inner attributes, zero or more statements, and an optional trailing expression (the final operand):

- **Semicolon Rules**: Statements generally require a trailing semicolon, with two exceptions: item declaration statements do not require a semicolon, and expression statements whose outer expression is a flow-control expression do not require a trailing semicolon.
- **Value Expression Context**: Blocks are always value expressions and evaluate their final operand in value expression context (which can intentionally force a move out of a place expression).
- **No Final Operand vs. Diverging Blocks**: When a block has no final operand and does not diverge, its type and value are `()`. Importantly, having no final operand is distinct from having an explicit final operand of type `()` -- for example, `{ loop {}; }` diverges and has no final operand, whereas adding a trailing `()` gives the block type `()` rather than `!`.

## 2. Specialized Block Forms

- **`async` and `async move` Blocks**: Capture environment variables using closure capture semantics; `async { .. }` infers per-variable capture modes while `async move { .. }` moves all referenced variables into the resulting future. Control-flow operators such as `return <expr>` and `?` inside an `async` block act on the output of the future rather than the enclosing function.
- **`const` Blocks (`const { .. }`)**: Unlike free `const` items, `const` blocks can reference generic parameters in scope (desugaring similarly to associated constants without an owning trait or type). If a `const` block expression is not executed at runtime (for instance, inside `if false { const { panic!(); } }`), it may or may not be evaluated during compilation.
- **`unsafe` Blocks (`unsafe { .. }`)**: Permit unsafe operations inside the block scope.

## 3. Inner and Outer Attributes on Blocks

Inner attributes are permitted directly after `{` in function/method bodies, loop bodies (`loop`, `while`, `for`), block expressions used as statements, block expressions as elements of array/tuple/call/tuple-struct expressions, and block expressions as the tail expression of another block expression. Meaningful attributes on block expressions are `cfg` and lint check attributes.

## 4. Relevance to `developing-today/code`

Exact rules for value-expression context, diverging blocks, `const { .. }` generic evaluation, and `async` control-flow boundaries help prevent subtle borrow-checker, move-semantics, and dead-code `const` evaluation issues in Rust crates across `developing-today/code`.

## 5. Verification Checklist for Integrator

- Verify the Rust Reference URL resolves and matches `expressions/block-expr.html`.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).

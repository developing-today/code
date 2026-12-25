# Research Supplement: The Rust Reference -- Block Expressions

- **Batch**: `21513-b368` (`code-producer-seat`)
- **Track / Cells**: Track D (`D487`-`D489`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Block expressions_ -- https://doc.rust-lang.org/reference/expressions/block-expr.html

## 1. Value Expression Semantics, Tail Operands, and Divergence (D487)

A block expression (`{ InnerAttribute* Statement* ExpressionWithoutBlock? }`) introduces an anonymous lexical scope and evaluates sequentially:

- **Value Expression Context**: Blocks are always **value expressions** and evaluate their optional final operand in value expression context (so `{ s }` moves a non-`Copy` binding `s` out of its place).
- **Omitted Final Operand vs. Divergence**: When a block has no final operand and does not diverge, its type and value are `()`. When a block diverges (e.g., `{ loop {}; }`) with no final operand, its type is `!` (never), which is distinct from having an explicit trailing `()` expression.
- **Semicolon Exceptions**: Item declarations and outer flow-control expression statements do not require a trailing semicolon.

## 2. Specialized Block Forms: `async`, `const`, `unsafe`, and Labeled Blocks (D488)

1. **`async` / `async move` Blocks**: Construct an anonymous `Future` state machine whose output is the block's final operand. They capture environment variables using closure capture rules (`async move` moves all referenced bindings) and act as a control-flow boundary (`return` and `?` complete the future; `break`/`continue` cannot cross out of an `async` block).
2. **`const` Blocks (`const { ... }`)**: Evaluate at compile time and **can reference generic parameters in scope** (unlike free `const` items, desugaring similarly to an associated constant on a local generic type). If a `const` block is inside an unexecuted runtime branch, evaluation is not guaranteed.
3. **`unsafe` Blocks (`unsafe { ... }`)**: Opt into unsafe operations (raw pointer dereference, calling `unsafe fn`, accessing `static mut` or union fields) within a tightly scoped block.
4. **Labeled Blocks (`'label: { ... }`)**: Execute once and allow early exit with a value via `break 'label expr;`; unlike loops, `break` inside a labeled block MUST carry the label and `continue` is disallowed.

## 3. Spec-Gen Invariants and Test Targets (D489)

- **Block Expression Type & Control-Flow Test Targets**:
  1. Verify `{ x }` forces a move of a non-`Copy` local `x` into a temporary value, rejecting subsequent use of `x`.
  2. Verify `const { core::mem::size_of::<T>() + 1 }` compiles inside a generic function `fn f<T>()` where a free `const` item referencing `T` would fail.
  3. Verify `return` and `?` inside an `async` block resolve the future's `Output` without exiting the enclosing synchronous function, and `break` across an `async` block boundary fails to compile (`E0267`).
  4. Verify a labeled block `'b: { if cond { break 'b 1; } 2 }` unifies the type of all `break 'b` operands with the final operand.
- **Primary Source**: The Rust Reference, *Block expressions* -- https://doc.rust-lang.org/reference/expressions/block-expr.html

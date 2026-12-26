# Research Supplement: The Rust Reference -- Loop Expressions

- **Batch**: `21513-b363` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D481`-`D483`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Loop expressions_ -- https://doc.rust-lang.org/reference/expressions/loop-expr.html

## 1. Four Loop Forms and Desugaring Semantics (D481)

Rust defines four loop expression forms (`ExpressionWithBlock`):

1. **`loop { ... }`** (infinite loop): Repeats continuously until exited via `break` (or diverging control flow). Without any associated `break`, its type is the never type **`!`**. With associated `break` expressions, its type must unify with every `break` operand (bare `break;` yields `()`).
2. **`while cond { ... }`** and **`while let PAT = EXPR { ... }`**: Loops while the condition holds or pattern matches. `'label: while let PAT = EXPR { body }` desugars to `'label: loop { match EXPR { PAT => { body }, _ => break } }`. A `while` / `while let` expression always has type **`()`** (it cannot `break` with a non-unit value).
3. **`for PAT in iter_expr { ... }`**: Evaluates `IntoIterator::into_iter(iter_expr)` once, repeatedly matches `Iterator::next(&mut iter)` against `Some(PAT)` (where `PAT` must be irrefutable), and completes with type **`()`** on `None`.
4. **Labeled block expression (`'label: { ... }`)**: Executes its body **once** and permits early exit via `break 'label` or `break 'label EXPR` (unifying the `break` value type with the block's trailing expression).

## 2. Labels, Shadowing Hygiene, `break` / `continue`, and Divergence (D482)

- **Label Syntax & Shadowing**: A loop label is written `'label:` immediately before `loop`, `while`, `for`, or `{ ... }`. Labels follow local-variable hygiene and shadowing rules: an inner `'a: loop` shadows an outer `'a: loop`, so `break 'a` inside the inner loop targets the inner loop.
- **`break` and `continue` Scoping**:
  - Without a label, `break` and `continue` target the innermost enclosing `loop`, `while`, or `for` (NOT a labeled block, which always requires an explicit label).
  - `continue` is only permitted inside a loop body (never targeting a labeled block); in a `for` loop, `continue` jumps to the iterator `next()` head.
- **Divergence Rule for `loop` with `break`**: A `loop` with associated `break` expressions does NOT diverge if at least one `break` operand does not diverge; if **all** `break` operands themselves diverge (type `!`), the entire `loop` expression still has type `!`.

## 3. Spec-Gen Invariants and Test Targets (D483)

- **Rust Loop & Control-Flow Test Targets**:
  1. Verify `let x: i32 = loop { break 42; };` typechecks, while `while true { break 42; }` is rejected because `while` loops only accept unit `break` (`E0571`).
  2. Verify `let _: ! = loop { if cond { break return; } };` still has diverging type `!` because every associated `break` operand diverges.
  3. Verify shadowed labels (`'a: loop { 'a: loop { break 'a; } break 'a; }`) exit the inner loop first and then the outer loop without ambiguity.
  4. Verify `'blk: { if early { break 'blk 10; } 20 }` evaluates to `10` or `20` cleanly, and `continue 'blk` is rejected as invalid on a labeled block.
- **Primary Source**: The Rust Reference, _Loop expressions_ -- https://doc.rust-lang.org/reference/expressions/loop-expr.html

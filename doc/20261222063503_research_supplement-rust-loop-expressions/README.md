# Research Supplement: The Rust Reference -- Loop and Labeled Block Expressions

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track D (`D700-D702`)
- **Primary Standard**: The Rust Reference -- _Loop Expressions_ & _Block Expressions_ (Labeled Blocks, stabilized in Rust 1.65)
- **Related Sections**: Diverging Expressions (`!`), Temporary Lifetimes, `IntoIterator` Desugaring
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Taxonomy of Loop Forms

Rust defines four loop expression forms plus labeled block expressions that participate in `break` targeting:

| Form                           | Condition / Driver                           | Supports `break value`?             | Result Type                                                                                        |
| :----------------------------- | :------------------------------------------- | :---------------------------------- | :------------------------------------------------------------------------------------------------- |
| `loop { ... }`                 | Unconditional infinite loop                  | **Yes** (`break expr`)              | Unified type of all `break expr` targeting this `loop`; `!` (never) if no reachable `break` exists |
| `while cond { ... }`           | Boolean expression                           | **No** (only `break` with no value) | Always `()`                                                                                        |
| `while let pat = expr { ... }` | Refutable pattern match                      | **No** (only `break` with no value) | Always `()`                                                                                        |
| `for pat in iter { ... }`      | `IntoIterator::into_iter` + `Iterator::next` | **No** (only `break` with no value) | Always `()`                                                                                        |
| `'label: { ... }`              | Labeled block (non-looping)                  | **Yes** (`break 'label expr`)       | Unified type of tail expression and all `break 'label expr` targeting this block                   |

## 2. Normative Rules for `break`, `continue`, and Labels

1. **Label Syntax and Shadowing**: Loop and block labels use lifetime token syntax (`'outer: loop { ... }`). Labels live in their own namespace separate from variable bindings and lifetime parameters, and inner labels may shadow outer labels of the same name.
2. **Unlabeled `break` / `continue`**: Always targets the **innermost enclosing loop** (never a labeled block). `break` or `continue` outside a loop -- or `continue 'block_label` targeting a labeled block -- is a compile-time error.
3. **Labeled Block Restrictions**: Targeting a labeled block requires an explicit label (`break 'b value;`). Unlabeled `break` inside a labeled block inside a loop targets the enclosing **loop**, not the block.
4. **Type Unification for `loop` and Labeled Blocks**:
   - Every `break` targeting a `loop` (or `'label: { ... }`) must coerce to a common result type `T` (a bare `break;` is equivalent to `break ();`).
   - If a `loop` has **no** reachable `break` targeting it, the `loop` expression has type `!` (the never type), which coerces to any expected type.
   - `break` and `continue` expressions themselves always have type `!`.
5. **Control Flow Cannot Cross Function / Closure / `async` Boundaries**: A `break 'label` or `continue 'label` cannot jump out of a closure, `async` block, or `const` block into an enclosing loop or labeled block.

## 3. Desugaring and Temporary Lifetime Hazards

1. **`for` Loop Desugaring**:
   ```rust
   match IntoIterator::into_iter(iter_expr) {
       mut iter => loop {
           match Iterator::next(&mut iter) {
               Some(pat) => { /* body */ }
               None => break,
           }
       }
   }
   ```
   Because `iter_expr` is held in the outer `match` scrutinee, any temporary locks or borrows created inside `iter_expr` (e.g., `for x in mutex.lock().unwrap().iter()`) remain live for the **entire duration of the loop**.
2. **`while let` Temporary Lifetimes**: Temporaries created in the scrutinee of `while let pat = expr { body }` remain alive for the entire `body` iteration (dropped at the end of each iteration, NOT before entering `body`). In Rust 2021 and earlier, temporaries in `if let` / `while let` can hold `MutexGuard`s across the entire loop body, causing deadlocks if the body attempts to re-lock the same mutex.

## 4. Implementation & Audit Checklist for Spec-Gen

- Enforce that `break <expr>` with a non-`()` value is accepted ONLY on `loop` and labeled blocks `'label: { ... }`, and rejected on `while`, `while let`, and `for`.
- Reject `continue` targeting a labeled block and reject any `break`/`continue` crossing closure, `async`, or `const` block boundaries.
- Type `loop` expressions with zero reachable `break` targets as `!` (never type).
- Audit `while let` and `for` scrutinees for temporary `MutexGuard` / `RefCell::borrow` drops extending across the loop body.

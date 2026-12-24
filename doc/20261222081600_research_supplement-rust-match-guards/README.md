# Research Supplement: The Rust Reference -- Match Guards and Exhaustiveness

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track D (`D703-D705`)
- **Primary Standard**: The Rust Reference -- _Match Expressions_ (Match Guards)
- **Related Sections**: Patterns, Exhaustiveness Checking, Borrow Checker Fake Reads, `if let` Guards
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Syntax

A **match guard** is an optional `if <expr>` condition attached to a `match` arm after the pattern (and before `=>`):

```rust
match value {
    Some(x) if x > 10 => handle_large(x),
    A(x) | B(x) if is_valid(x) => handle_ab(x),
    _ => fallback(),
}
```

When a pattern matches the scrutinee, the guard expression is evaluated (must have type `bool`). If the guard evaluates to `true`, the arm body executes; if `false`, matching continues with the **next** arm (or next alternative in an or-pattern).

## 2. Normative Evaluation and Borrowing Rules

| Rule                                           | Normative Semantics                                                                                                                                                                                                                                                                                 |
| :--------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Or-pattern distribution                        | In `P1                                                                                                                                                                                                                                                                                              | P2 if cond => body`, the guard `cond` applies to **every** alternative (`P1`and`P2`). If `P1`matches and`cond`is`false`, `P2`is also tested (and if`P2`matches,`cond` is evaluated again). |
| Shared-reference binding in guards             | Pattern bindings created by move (`Some(s)`) are **not moved** before the guard runs; inside the guard expression they are exposed via an immutable shared reference (`&s` / deref-coerced read) so that if the guard returns `false`, the original value remains intact for subsequent match arms. |
| Mutating the scrutinee via interior mutability | Because the scrutinee is shared-borrowed while testing patterns and guards, mutating the scrutinee through an `&mut` reference inside a guard is forbidden by the borrow checker (enforced via MIR `FakeRead` statements).                                                                          |
| Exhaustiveness exclusion                       | The exhaustiveness checker **ignores** guarded arms completely (even `x if true => ...`) because guards can evaluate to `false` at runtime. A `match` must be exhaustive using unguarded arms alone.                                                                                                |
| Drop timing                                    | Moves out of the scrutinee happen **only after** the guard evaluates to `true` and right before entering the arm body.                                                                                                                                                                              |

## 3. Subtle Footguns and Edge Cases

1. **Double Evaluation with Or-Patterns**: If a scrutinee matches both `P1` and `P2` in `P1 | P2 if side_effect()` (e.g., overlapping patterns like `x @ 1..=5 | x @ 3..=7`), `side_effect()` runs once for `P1` and again for `P2` when the first guard returns `false`.
2. **`if true` Does Not Satisfy Exhaustiveness**: Writing `_ if true => ()` still causes `E0004: non-exhaustive patterns` because Rust does not perform constant-folding proof of guard truthiness in exhaustiveness analysis.
3. **`ref mut` Bindings in Guards**: While a pattern may bind `ref mut x`, inside the guard `x` is accessed through a shared reference to the mutable reference (`&&mut T`), preventing mutation of `*x` inside the guard until the guard succeeds and the arm body begins.
4. **Move-Out Inside Guard Rejected**: Attempting to move a non-`Copy` binding inside a guard (`Some(s) if consume(s) => ...`) fails to compile because moving `s` would leave the scrutinee partially moved if `consume(s)` returned `false`.

## 4. Implementation & Audit Checklist for Spec-Gen

- Treat every guarded `match` arm as non-contributing during exhaustiveness analysis.
- Model pattern bindings as shared borrows during guard evaluation and defer ownership moves until after the guard returns `true`.
- Warn on side-effecting expressions in guards attached to overlapping or-patterns (`P1 | P2 if cond`).
- Keep `FakeRead` borrow-checker invariants active across pattern matching + guard evaluation to prevent aliasing unsoundness.

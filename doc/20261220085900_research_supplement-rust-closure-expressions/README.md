# Research Supplement: Rust Reference -- Closure Expressions and Capture Precision

- **Batch**: `21513-b435` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D577-D579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/reference/expressions/closure-expr.html
  - https://doc.rust-lang.org/reference/types/closure.html

## 1. Anonymous Closure Types and Trait Implementations

Evaluating a closure expression produces a value of a unique, anonymous, unnameable type conceptually equivalent to a struct storing the closure's captured environment. Depending on how captured places are used inside the body, the compiler automatically implements one or more of `FnOnce`, `FnMut`, and `Fn` (and `Copy`/`Clone`/`Send`/`Sync` auto-traits based on the captured fields).

Non-capturing closures can also coerce to function pointers (`fn(...) -> ...`) and are permitted in constant expressions (`[const-eval.const-expr.closure]`).

## 2. Capture Modes and Disjoint Field Capture Precision (Rust 2021+)

Per The Rust Reference (`[type.closure.capture]`), a closure determines how each referenced environment place is captured:

- **Capture Modes**: Immutable borrow (`ImmBorrow`), unique immutable borrow, mutable borrow (`MutBorrow`), or move (`ByValue`, forced for all captured paths by `move || ...`).
- **Capture Paths & Precision**: A capture path begins at a local variable and follows zero or more place projections (e.g., field accesses `s.f1.1`). The compiler captures the narrowest disjoint field path actually read, mutated, or moved, allowing sibling fields of the same struct or tuple to remain independently usable outside the closure.
- **Wildcard and Non-Reading Patterns**: Binding a place with a wildcard (`let _ = x;`), empty tuple/struct destructuring (`let (..) = x;`, `let S = x;`), or single-variant enum destructuring that does not inspect a discriminant does **not** read the value and therefore does **not** capture `x`.
- **Unaligned / Packed Struct Truncation**: Taking a reference into a field of an unaligned (`#[repr(packed)]`) struct truncates the capture path to capture the entire struct so no unaligned reference is created.
- **Async Closures**: Async closures always capture all input arguments regardless of whether they are referenced inside the body.

## 3. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm primary Rust Reference URLs resolve and verify capture-precision rules against `[type.closure.capture.precision]`.

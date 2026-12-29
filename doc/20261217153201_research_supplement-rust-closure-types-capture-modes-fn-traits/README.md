# Rust Reference: Closure Types, Capture Modes, and `Fn`/`FnMut`/`FnOnce` Traits

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track D (`D403`-`D405`)
- **Primary Source**:
  - The Rust Reference, _Closure types_: https://doc.rust-lang.org/reference/types/closure.html

## 1. Anonymous Closure Structs & Trait Hierarchy

Every closure expression in Rust generates a **unique, unnameable anonymous type** whose fields hold the captured places from the enclosing environment. Two syntactically identical closures have distinct types.

All closures implement `FnOnce`, and the compiler automatically derives the most general callable traits supported by the closure body:

- **`FnOnce`**: Always implemented. Consumes the closure by value (`self`); required when the body moves out of a captured value.
- **`FnMut`** (subtrait of `FnOnce`): Implemented when the closure does not move out of captured values, even if it mutates captured places (`&mut self`).
- **`Fn`** (subtrait of `FnMut`): Implemented when the closure neither moves out of nor mutates captured values (`&self`).
- **Coercion to `fn` pointers**: Non-capturing closures coerce cleanly to plain function pointers (`fn(...) -> ...`).

## 2. Capture Modes & `move` Closures

By default, the compiler infers the **least restrictive capture mode** per captured place: immutable borrow (`&T`), then unique immutable borrow (for dereferencing behind `&mut` in match guards), then mutable borrow (`&mut T`), then by-value move (`T`).

- **`move` keyword**: Forces all captured places to be captured **by value** (moved or copied into the closure struct), detaching the closure's lifetime from stack borrows in the enclosing function (essential for spawning threads or returning `'static` futures).
- **`move` does NOT downgrade `Fn`/`FnMut`**: A `move` closure can still implement `Fn` or `FnMut` even though it owns its captured values -- the callable trait depends on how the closure _uses_ its captured fields inside its body, not on how it captured them.

## 3. Edition 2021 Disjoint Field Capturing

Starting in **Rust 2021**, closures capture **minimal disjoint place projections** (such as `s.a` instead of all of `s`) rather than the entire root variable:

- Two closures or a closure and outer code can borrow disjoint fields of the same struct simultaneously without borrow-checker conflicts.
- Captures stop at dereferences of raw pointers, `Deref` trait calls (except `Box`), or `Copy` paths where moving only the field avoids moving the entire struct.
- **Drop-order & `Send`/`Sync` subtlety**: Because only referenced fields are captured, drop timing and auto-trait (`Send`/`Sync`) derivation reflect the captured field types rather than the whole enclosing struct.

## 4. Verification Checklist for Rust API & Concurrency Reviews

- Use `FnOnce` for one-shot callbacks, `FnMut` for stateful iterators/accumulators, and `Fn` only when shared/concurrent invocation is required.
- Remember that `move || ...` still satisfies `Fn` when the body only reads owned captures; do not wrap captures in unnecessary `RefCell`/`Mutex` solely because `move` was needed for `'static`.
- Watch for Edition 2021 partial-field captures in `move` closures when an entire guard or `Drop` handle was intended to be moved into the closure (bind `let _ = &guard;` or `let guard = guard;` inside the body if full-object capture is required).
  - The Rust Reference, _Closure types_: https://doc.rust-lang.org/reference/types/closure.html
- **`move` does NOT downgrade `Fn`/`FnMut`**: A `move` closure can still implement `Fn` or `FnMut` even though it owns its captured values -- the callable trait depends on how the closure _uses_ its captured fields inside its body, not on how it captured them.

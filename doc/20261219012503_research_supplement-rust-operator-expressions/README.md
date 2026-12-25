# Research Supplement: Rust Reference Operator Expressions (`[expr.operator]`) (D493-D495)

- **Batch**: `21513-b372` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - The Rust Reference, _Operator expressions_, https://doc.rust-lang.org/reference/expressions/operator-expr.html
  - The Rust Reference, _Behavior not considered unsafe_ (Integer overflow), https://doc.rust-lang.org/reference/behavior-not-considered-unsafe.html

## 1. Integer Overflow Semantics (`[expr.operator.int-overflow.*]`)

Signed integers in Rust always use two's complement representation. Arithmetic overflow is considered a programmer error (not UB/unsafe): in debug builds (or with `-C overflow-checks=yes`) overflow panics; in release builds without overflow checks it wraps in two's complement. Callers requiring intentional wrapping should use `wrapping_*` methods or `std::num::Wrapping<T>`.

| Operation            | Overflow Condition                                                                       | Behavior with `-C overflow-checks=no`                                                      |
| -------------------- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| `+`, `*`, binary `-` | Result outside `[T::MIN, T::MAX]`.                                                       | Wraps in two's complement.                                                                 |
| Unary `-`            | Applied to `T::MIN` of a signed integer (except standalone/grouped literal expressions). | Leaves value unchanged (`T::MIN`).                                                         |
| `/` and `%`          | `T::MIN / -1` or `T::MIN % -1` for signed integers.                                      | **Still panics** even when `-C overflow-checks` is disabled (for legacy/CPU trap reasons). |
| `<<` and `>>`        | RHS `>= bit_width(LHS)` or negative RHS.                                                 | Masks shift count (in release) / panics (with overflow checks).                            |

## 2. Borrow, Raw Borrow, and Dereference Operators

- **Shared & Mutable Borrows (`&`, `&mut`)**: Non-overloadable unary prefix operators. On a place expression they create a reference to that location and place it in a borrowed state; on a value expression they materialize a temporary value. Even though `&&` lexes as a single token, in borrow position it parses as two nested borrows (`&(&expr)`).
- **Raw Borrow Operators (`&raw const expr`, `&raw mut expr`)**: Evaluate `expr` in place expression context and construct `*const T` / `*mut T` without creating an intermediate Rust reference (essential for unaligned or uninitialized places in `unsafe` code).
- **Dereference (`*`)**: Dereferencing `&mut T`, `*mut T`, or `Box<T>` on a mutable place yields an assignable memory location; additionally, dereferencing `Box<T>` produces a place that may be **moved out of**.

## 3. Question Mark (`?`) Propagation

- For `Result<T, E>`: `Ok(val)` evaluates to `val`; `Err(e)` returns early with `Result::Err(From::from(e))`.
- For `Poll<Result<T, E>>`: `Poll::Ready(Ok(val))` evaluates to `Poll::Ready(val)`; `Poll::Ready(Err(e))` returns `Poll::Ready(Err(From::from(e)))`; `Poll::Pending` evaluates to `Poll::Pending`.

## 4. Engineering Takeaways

1. **Never assume `-C overflow-checks=no` eliminates arithmetic panics**: signed `MIN / -1` and `MIN % -1` still panic unconditionally; guard divisor/dividend or use `checked_div`/`checked_rem`.
2. **Use `&raw const` / `&raw mut` instead of `&expr as *const _`** whenever taking pointers to packed struct fields or uninitialized memory to avoid UB from creating an invalid intermediate reference.
3. **Prefer `checked_*` / `saturating_*` / `wrapping_*` at protocol boundaries** so release-mode wrapping never silently corrupts lengths, sequence numbers, or offsets.

- The Rust Reference, _Operator expressions_, https://doc.rust-lang.org/reference/expressions/operator-expr.html
- The Rust Reference, _Behavior not considered unsafe_ (Integer overflow), https://doc.rust-lang.org/reference/behavior-not-considered-unsafe.html
  | Operation | Overflow Condition | Behavior with `-C overflow-checks=no` |
  | --- | --- | --- |
  | `+`, `*`, binary `-` | Result outside `[T::MIN, T::MAX]`. | Wraps in two's complement. |
  | Unary `-` | Applied to `T::MIN` of a signed integer (except standalone/grouped literal expressions). | Leaves value unchanged (`T::MIN`). |
  | `/` and `%` | `T::MIN / -1` or `T::MIN % -1` for signed integers. | **Still panics** even when `-C overflow-checks` is disabled (for legacy/CPU trap reasons). |
  | `<<` and `>>` | RHS `>= bit_width(LHS)` or negative RHS. | Masks shift count (in release) / panics (with overflow checks). |

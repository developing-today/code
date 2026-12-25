# Research Supplement: Rust `Option::zip` & `Option::unzip` -- Tupled Optional Combinators

- **Batch**: `21513-b181` (`code-producer-seat`)
- **Track / Cells**: Track D (`D238`-`D240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the Rust standard library documentation for [`std::option::Option`](https://doc.rust-lang.org/beta/std/option/enum.Option.html) (`Option::zip` and `Option::unzip`), covering how to combine and split optional values cleanly without nested `match` or `if let` boilerplate.

## 2. `Option::zip` Semantics (`D238`)

- **Signature**: `pub fn zip<U>(self, other: Option<U>) -> Option<(T, U)>`
- **Behavior**: Combines `self` and `other` into `Some((a, b))` if and only if _both_ are `Some`; if either operand is `None`, returns `None` and drops the other value if present.
- **Ergonomic chaining**: Replaces nested `if let (Some(a), Some(b)) = (opt_a, opt_b)` blocks when feeding into `.map(|(a, b)| ...)` or `.and_then(|(a, b)| ...)`, e.g., `x.zip(y).map(|(a, b)| Point { x: a, y: b })`.

## 3. `Option::unzip` Semantics (`D239`)

- **Signature**: `pub fn unzip(self) -> (Option<T>, Option<U>)` (defined on `Option<(T, U)>`).
- **Behavior**: Inverse of `zip` -- converts `Some((a, b))` into `(Some(a), Some(b))` and `None` into `(None, None)`.
- **Use cases**: Cleanly unpacks an optional pair returned by a lookup or parser into two independent optional fields or local bindings without manual `match` arms.

## 4. Eager Evaluation & Borrowing Nuances (`D240`)

- **Eager argument evaluation**: Because `other: Option<U>` is passed by value to `zip`, any expression computing `other` runs _before_ `zip` executes even if `self` is `None`. When computing `other` is expensive or side-effecting, prefer `self.and_then(|a| compute_b().map(|b| (a, b)))` so `compute_b()` is skipped on `None`.
- **Non-`Copy` ownership**: Both `zip` and `unzip` consume `self` by value; call `.as_ref()` first (`opt_a.as_ref().zip(opt_b.as_ref())`) when you only need borrowed references `Option<(&T, &U)>`.

## 5. Actionable Engineering Takeaways

1. **Use `a.zip(b).map(|(x, y)| ...)` when both `Option`s are already materialized**: Produces concise, single-expression combinator pipelines.
2. **Avoid `a.zip(expensive_call())` when `a` may be `None`**: Use `and_then` to preserve lazy short-circuiting.
3. **Use `opt_pair.unzip()` to split optional tuples into independent fields**: Eliminates repetitive `match` destructuring.

## 6. References

- [Rust Standard Library Documentation: `std::option::Option` (`zip` / `unzip`)](https://doc.rust-lang.org/beta/std/option/enum.Option.html)
- **Behavior**: Combines `self` and `other` into `Some((a, b))` if and only if *both* are `Some`; if either operand is `None`, returns `None` and drops the other value if present.
- **Eager argument evaluation**: Because `other: Option<U>` is passed by value to `zip`, any expression computing `other` runs *before* `zip` executes even if `self` is `None`. When computing `other` is expensive or side-effecting, prefer `self.and_then(|a| compute_b().map(|b| (a, b)))` so `compute_b()` is skipped on `None`.

# Rust Reference: Trait and Lifetime Bounds

- **Track**: Track D (`D772-D774`)
- **Batch**: `21513-b582` (`offset-producer-seat`)
- **Primary Source**: The Rust Reference, _Trait and lifetime bounds_ (`https://doc.rust-lang.org/reference/trait-bounds.html`).

## 1. Grammar and Bound Forms

Trait and lifetime bounds restrict the types and lifetimes permitted as arguments to generic items (`[bound.intro]`). They appear in `where` clauses, inline on generic parameter lists, as supertraits (`trait Circle: Shape {}` desugaring to `trait Circle where Self: Shape {}`), and when naming trait objects.

Grammar productions (`[bound.syntax]`):

- `Bounds` = `Bound ( + Bound )* +?`
- `Bound` = `Lifetime | TraitBound | UseBound`
- `TraitBound` = `( ? | ForLifetimes )? TypePath` (or parenthesized)
- `UseBound` = `use < UseBoundGenericArg, ... >` (precise capturing for `impl Trait` return types, accepting lifetimes, type/const identifiers, and `Self`).

## 2. Checking Rules, Trivial Bounds, and `?Sized`

- **Use-Site Satisfaction (`[bound.satisfaction]`)**: Generic item bounds must be satisfied at each use site; inside the item body, the type checker and borrow checker rely on those bounds to resolve trait methods and associated items.
- **Trivial Bounds (`[bound.trivial]`)**: Bounds that do not reference the item's generic parameters or higher-ranked lifetimes are checked immediately at definition time and are an error if false.
- **Special Generic Checks (`[bound.special]`)**: `Copy`, `Clone`, and `Sized` bounds are checked on certain generic shapes even before full monomorphization (for example, bounding a mutable reference, trait object, or slice by `Copy` or `Clone` is rejected).
- **Relaxing `Sized` (`[bound.sized]`)**: The `?` modifier is permitted **only** to relax the implicit `Sized` bound (`?Sized`) on type parameters and associated types; `?Sized` cannot be applied to arbitrary concrete types.

## 3. Lifetime Outlives Bounds, HRTBs, and Implied Bounds

- **Lifetime Outlives (`'a: 'b`)**: `'a` lasts at least as long as `'b`, meaning `&'a ()` is valid whenever `&'b ()` is valid (`[bound.lifetime.outlive-lifetime]`).
- **Type Outlives (`T: 'a`)**: Every lifetime parameter contained in `T` outlives `'a` (e.g., `i32: 'static` and `&'static str: 'a` hold for unconstrained `'a`, whereas `Vec<&'a ()>: 'static` does not) (`[bound.lifetime.outlive-type]`).
- **Higher-Ranked Trait Bounds (HRTB, `for<'a>`)**: Quantify universally over lifetimes (e.g., `for<'a> &'a T: PartialEq<i32>` requires the bound to hold for every possible lifetime `'a`) (`[bound.higher-ranked]`).
- **Implied Bounds (`[bound.implied]`)**: Well-formedness lifetime bounds implied by function parameter and return types are inferred automatically (e.g., `fn f<'a, T>(x: &'a T)` implies `T: 'a` without requiring an explicit `where T: 'a` clause).

## 4. Spec-Gen Invariants

- Never use `?` on traits other than `Sized`, and restrict `?Sized` strictly to type parameters and associated types.
- Account for implied bounds on function signatures when auditing API compatibility, since removing a reference parameter can drop an implied `T: 'a` bound and break callers or body code.

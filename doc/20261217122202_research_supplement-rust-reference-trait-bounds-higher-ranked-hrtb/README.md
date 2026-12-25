# Rust Reference: Trait Bounds, Lifetime Bounds, Implied Bounds, and Higher-Ranked Trait Bounds (HRTBs)

- **Track / Cells**: Track D (`D394`-`D396`)
- **Batch / Seat**: `21513-b298` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [The Rust Reference: Trait and Lifetime Bounds](https://doc.rust-lang.org/reference/trait-bounds.html)
  - [The Rustonomicon: Higher-Rank Trait Bounds](https://doc.rust-lang.org/nomicon/hrtb.html)
  - [Rust Compiler Development Guide: Higher-Ranked Trait Bounds](https://rustc-dev-guide.rust-lang.org/traits/hrtb.html)

## 1. Bound Taxonomy and Grammar

The Rust Reference defines bounds as restrictions on generic type and lifetime parameters (`Bounds -> Bound ( + Bound )* +?`, where `Bound -> Lifetime | TraitBound | UseBound`). Bounds appear inline on generic parameters, as supertraits (`trait Circle: Shape` desugars to `where Self: Shape`), on associated types (`type B: Copy` desugars to `where Self::B: Copy`), and in `where` clauses.

| Bound Form             | Meaning                                         | Key Compiler Rule                                                                       |
| ---------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------- |
| `T: Trait`             | `T` implements `Trait`                          | Enables method calls, associated constants, and associated types in generic bodies.     |
| `T: ?Sized`            | Relaxes the implicit `Sized` bound              | Permitted only for `Sized`; allows dynamically sized types (`[T]`, `str`, `dyn Trait`). |
| `'a: 'b`               | Lifetime `'a` outlives `'b`                     | A reference `&'a ()` is valid wherever `&'b ()` is valid.                               |
| `T: 'a`                | All lifetime parameters inside `T` outlive `'a` | `i32: 'static` and `&'static str: 'a` hold; `Vec<&'a ()>: 'static` does not.            |
| `for<'a> T: Trait<'a>` | Higher-Ranked Trait Bound (HRTB)                | Universal quantification: `T` satisfies the bound for **every** lifetime `'a`.          |
| `use<...>`             | Precise capturing bound                         | Controls which generic parameters are captured by `impl Trait` return types.            |

### Trivial and Special Bounds

- **Trivial bounds**: Bounds that do not reference the item's generic parameters or higher-ranked lifetimes are checked at item definition time; a false trivial bound is a compile-time error.
- **Special bounds**: `Copy`, `Clone`, and `Sized` bounds are checked for certain generic shapes even before monomorphization (for example, requiring `Copy` or `Clone` on `&mut T`, `[T]`, or `dyn Trait` is rejected).

## 2. Higher-Ranked Trait Bounds (`for<'a>`)

When a generic item needs to call a trait method with a lifetime that is created _inside_ the function body -- and therefore cannot be named as an outer generic lifetime parameter by the caller -- Rust uses universal lifetime quantification via `for<'a>`:

```rust
fn apply_to_local<F>(f: F) -> usize
where
    F: for<'a> Fn(&'a str) -> usize,
{
    let local = String::from("ephemeral");
    f(&local)
}
```

- **Fn Trait Sugar**: `F: Fn(&str) -> &str` automatically desugars to `F: for<'a> Fn(&'a str) -> &'a str` via lifetime elision in `Fn` trait syntax.
- **Equivalence**: `where for<'a> F: Fn(&'a T) -> &'a U` and `where F: for<'a> Fn(&'a T) -> &'a U` express the same universal obligation over all choices of `'a`.

## 3. Compiler Selection and Placeholder Leak Checking

As documented in `rustc-dev-guide`, proving an HRTB obligation such as `T: for<'a> Foo<&'a isize>` proceeds in three stages:

1. **Skolemization (Placeholder Substitution)**: Replace each late-bound region `'a` in the `ty::PolyTraitRef` with a fresh placeholder region `'0`, producing a plain `TraitRef`.
2. **Impl Matching**: Instantiate the candidate `impl` with fresh inference variables (e.g., `'$a`) and unify against the placeholder obligation, recording region constraints such as `'0 == '$a`.
3. **Placeholder Leak Check**: Traverse the constraint graph from `'0` to compute its **taint set**. The match succeeds ONLY if the taint set contains exclusively `'0` and inference variables introduced by the `impl`. If `'0` is related to `'static`, another placeholder, or any pre-existing outer region (for example, trying to satisfy `for<'a> Foo<&'a isize>` using `impl Foo<&'static isize>`), the leak check fails and the `impl` is rejected.

## 4. Implied Bounds and API Ergonomics

- **Well-Formedness Implied Bounds**: Function signatures automatically add implied outlives bounds for all parameter and return types. A signature `fn f<'a, T>(x: &'a T)` implies `T: 'a` inside the body without requiring an explicit `where T: 'a` clause.
- **Associated Type Normalization with HRTBs**: When combining `for<'a>` bounds with associated types or `async fn` futures, remember that `for<'a> F: Fn(&'a T) -> Fut` fixes `Fut` outside the `for<'a>` binder, preventing `Fut` from capturing `'a`. Use a helper trait with a GAT or `AsyncFn` (`Fn` + lifetime-parameterized output) when the returned future must borrow `'a`.
  | Bound Form | Meaning | Key Compiler Rule |
  | --- | --- | --- |
  | `T: Trait` | `T` implements `Trait` | Enables method calls, associated constants, and associated types in generic bodies. |
  | `T: ?Sized` | Relaxes the implicit `Sized` bound | Permitted only for `Sized`; allows dynamically sized types (`[T]`, `str`, `dyn Trait`). |
  | `'a: 'b` | Lifetime `'a` outlives `'b` | A reference `&'a ()` is valid wherever `&'b ()` is valid. |
  | `T: 'a` | All lifetime parameters inside `T` outlive `'a` | `i32: 'static` and `&'static str: 'a` hold; `Vec<&'a ()>: 'static` does not. |
  | `for<'a> T: Trait<'a>` | Higher-Ranked Trait Bound (HRTB) | Universal quantification: `T` satisfies the bound for **every** lifetime `'a`. |
  | `use<...>` | Precise capturing bound | Controls which generic parameters are captured by `impl Trait` return types. |
  When a generic item needs to call a trait method with a lifetime that is created _inside_ the function body -- and therefore cannot be named as an outer generic lifetime parameter by the caller -- Rust uses universal lifetime quantification via `for<'a>`:

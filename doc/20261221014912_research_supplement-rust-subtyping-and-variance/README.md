# Research Supplement: The Rust Reference -- Subtyping and Variance (D622-D624)

- **Batch / Track**: `21513-b469` / Track D (`D622-D624`)
- **Primary Sources**:
  - The Rust Reference: Subtyping and variance (`https://doc.rust-lang.org/reference/subtyping.html`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope of Subtyping in Rust

In Rust, subtyping is implicit and may occur at any point during type checking or inference, but it is strictly narrower than class-based OOP subtyping:

1. **Lifetime subtyping**: If lifetime `'a` outlives `'b` (`'a: 'b`), then `&'a T` is a subtype of `&'b T` (for example, `&'static str` is a subtype of `&'a str`). If lifetimes are erased from types, the only remaining subtyping relation is type equality.
2. **Higher-ranked subtyping**: Higher-ranked function pointers (`for<'a> fn(&'a i32) -> &'a i32`) and higher-ranked trait objects (`dyn for<'a> Fn(&'a i32) -> &'a i32`) are subtypes of concrete substitutions of their higher-ranked lifetimes (such as `fn(&'static i32) -> &'static i32`).

## 2. Variance Definitions

Variance describes how subtyping of a generic parameter `T` (or lifetime `'a`) propagates through a type constructor `F<T>`:

| Variance          | Rule (given `T <: U`)                     | Typical Rust Examples                                                    |
| ----------------- | ----------------------------------------- | ------------------------------------------------------------------------ |
| **Covariant**     | `F<T> <: F<U>` (subtyping passes through) | `&'a T` (over `'a` and `T`), `*const T`, `Box<T>`, `Vec<T>`, `fn() -> T` |
| **Contravariant** | `F<U> <: F<T>` (subtyping reverses)       | `fn(T) -> ()` (argument positions)                                       |
| **Invariant**     | No subtyping relation derived             | `&'a mut T` (over `T`), `*mut T`, `UnsafeCell<T>`, `Cell<T>`             |

For `fn(&'middle ()) -> &'middle ()`, argument and return positions are evaluated independently: the argument position is contravariant (can extend `'middle` to `'static`) while the return position is covariant (can shrink `'middle` to `'short`), so `fn(&'middle ()) -> &'middle ()` is a subtype of `fn(&'static ()) -> &'short ()`.

## 3. Composite Type Variance Derivation

For user-defined `struct`, `enum`, and `union` types, `rustc` derives variance automatically from the variances of all fields:

- If a type or lifetime parameter appears only in covariant positions, the composite is covariant in that parameter.
- If a parameter appears in positions with **conflicting variances** (for example, covariant in `&'a U` and invariant in `*mut U` or `UnsafeCell<U>`), the composite becomes **invariant** in that parameter.
- `PhantomData<T>` is the standard mechanism for constraining variance on raw-pointer or handle wrappers so unsafe abstractions do not accidentally become covariant over mutable or interior-mutable data.

## 4. Specification and Design Implications for `developing-today/code`

1. **Explicit `PhantomData` in Unsafe Wrappers**: Any custom pointer/arena/handle wrapper in Rust crates must specify `PhantomData` variance explicitly (e.g., `PhantomData<Cell<T>>` or `PhantomData<&'a mut T>` for invariance) and include compile-fail or lifetime-variance tests.
2. **API Evolution Hazard**: Adding an interior-mutable field (`UnsafeCell`, `Mutex`, `Atomic*`) or `*mut T` to a public generic struct can silently change a parameter from covariant to invariant, causing a SemVer-breaking change for callers.

# Research Supplement: The Rust Reference -- Implementations

- **Batch**: `21513-b350` (`code-producer-seat`)
- **Track / Cells**: Track D (`D463`-`D465`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Implementations_ -- https://doc.rust-lang.org/reference/items/implementations.html

## 1. Inherent vs. Trait Implementation Grammar and Ownership (D463)

Rust defines two distinct forms of `impl` blocks for attaching associated items (functions, methods, constants, and -- for traits -- associated types) to a nominal type:

1. **Inherent Implementations (`impl<T> Type<T> where ... { ... }`)**:
   - Must be defined in the **same crate** that defines the nominal type (struct, enum, union, or `dyn Trait` when the trait is local). Inherent `impl`s cannot be written for foreign types, primitive types, or bare type parameters (`impl<T> T`).
   - Multiple inherent `impl` blocks for the same type are permitted across different modules of the defining crate; items may carry explicit visibility (`pub`, `pub(crate)`, private).
   - Duplicate associated item names across overlapping inherent `impl` blocks (where two `impl`s could both apply to the same concrete instantiation) are rejected at compile time.
   - Inherent `impl`s cannot define associated types (without unstable `inherent_associated_types`).
2. **Trait Implementations (`unsafe? impl<T> Trait for Type where ... { ... }`)**:
   - Implement every required associated item of `Trait` and optionally override provided default methods/constants.
   - Associated items in a trait `impl` **cannot** carry visibility modifiers; they inherit the visibility of the trait itself.
   - `unsafe impl` is required if and only if the trait itself was declared `unsafe trait` (asserting the implementor upholds the trait's safety invariants).

## 2. Coherence, Orphan Rules, and Generic Parameter Rules (D464)

### Coherence & Orphan Rule (RFC 2451)

To guarantee that every `(Trait, SelfType, TraitTypeArgs)` tuple has at most one implementation across the entire dependency graph:

- **Overlap Check**: Two trait `impl`s for the same trait must not overlap for any possible type instantiation.
- **Orphan Rule**: Given `impl<P1..Pn> Trait<T1..Tm> for T0`, either `Trait` is a **local trait**, OR at least one of `T0, T1..Tm` is a **local type** not covered by an uncovered type parameter appearing before it (with `#[fundamental]` wrappers such as `&T`, `&mut T`, `Box<T>`, and `Pin<P>` transparently unwrapped).

### Generic Parameters and Unconstrained Type Parameters

- Every type parameter declared on an `impl` header MUST be **constrained** by appearing in `T0` (`Self`), one of the trait's type arguments `T1..Tm`, or an equality bound in a `where` clause referencing an already-constrained parameter (preventing ambiguous inference when selecting an `impl`).
- Lifetime parameters in `impl` blocks do not have the same unconstrained restriction in all positions unless they affect associated type projection.

## 3. Attributes, `Self` Semantics, and Spec-Gen Invariants (D465)

- **Inner Attributes on `impl` Blocks**: Inner attributes (`#![allow(...)]`, `#![cfg(...)]`) apply to the entire `impl` block; `#[cfg(...)]` on an `impl` or individual associated item gates conditional compilation cleanly.
- **`Self` Keyword**: Inside an `impl` block, `Self` is an alias for the implementing type (preserving its generic arguments) and can be used in method signatures, return types, and constructor expressions (for structs and enums).
- **Compiler & Spec-Gen Test Targets**:
  1. Verify inherent `impl` on a foreign type or bare type parameter `impl<T> T` is rejected.
  2. Verify overlapping inherent methods (`impl<T> S<T> { fn f() {} }` + `impl S<u32> { fn f() {} }`) fail duplicate-definition checks.
  3. Verify `impl ForeignTrait for Box<LocalType>` is accepted (due to `Box` being `#[fundamental]`), while `impl ForeignTrait for Vec<LocalType>` is rejected by the orphan rule.
  4. Verify `unsafe impl` on a safe trait triggers an error, and safe `impl` on an `unsafe trait` fails compilation.
- **Primary Source**: The Rust Reference, _Implementations_ -- https://doc.rust-lang.org/reference/items/implementations.html

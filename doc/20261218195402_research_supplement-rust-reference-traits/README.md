# Research Supplement: The Rust Reference -- Traits

- **Batch**: `21513-b361` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D478`-`D480`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Traits_ -- https://doc.rust-lang.org/reference/items/traits.html

## 1. Trait Items, Implicit `Self: ?Sized`, and Default Definitions (D478)

A `trait` defines an abstract interface of **associated items** that implementing types (`impl Trait for Type`) must provide or inherit:

- **Three Associated Item Kinds**:
  1. **Associated functions and methods** (with or without a `self` receiver); may include a default body that implementors can override.
  2. **Associated types** (`type Item: Bound;`), optionally with trait/lifetime bounds (and generic parameters for Generic Associated Types / GATs).
  3. **Associated constants** (`const MAX: usize = 10;`), optionally with a default initializer expression.
- **Implicit `Self: ?Sized`**: Unlike ordinary generic type parameters (which default to `T: Sized`), the implicit `Self` type parameter of a trait defaults to **`Self: ?Sized`** so traits can be implemented for dynamically sized types (`str`, `[T]`, `dyn Trait`) unless the trait explicitly adds a `Self: Sized` supertrait or method-level `where Self: Sized` bound.
- **Visibility**: Trait items inherit the visibility of the trait itself; individual items inside a `trait` block CANNOT carry `pub` or `pub(...)` visibility modifiers.

## 2. Supertraits, `unsafe trait`, and Coherence Basics (D479)

- **Supertraits (`trait Sub: Super1 + Super2`)**:
  - Desugars directly to `where Self: Super1 + Super2` on the trait definition.
  - Every type implementing `Sub` MUST also implement `Super1` and `Super2`, and generic code bounded by `T: Sub` automatically has all `Super1` and `Super2` items in scope (note: supertraits are NOT inheritance of fields or layout).
- **`unsafe trait`**:
  - Marks a trait whose contract includes safety invariants that the compiler cannot statically verify (e.g., `Send`, `Sync`, `GlobalAlloc`).
  - Implementing an `unsafe trait` requires `unsafe impl Trait for T`, shifting proof of those invariants to the implementor; calling safe methods on an `unsafe trait` does NOT require an `unsafe` block.
- **Orphan Rule (Trait Coherence)**: To guarantee at most one `impl Trait for Type` across the entire crate graph, either the `Trait` or the `Type` (subject to fundamental-type rules) must be local to the crate defining the `impl`.

## 3. Spec-Gen Invariants and Test Targets (D480)

- **Default Item Override & Missing-Item Diagnostics**: An `impl Trait for T` must supply every associated item that lacks a default definition; omitting any required item fails compilation (`E0046`).
- **Rust Compiler & Type-System Test Targets**:
  1. Verify `impl MyTrait for str` compiles when `trait MyTrait {}` has no `Sized` bound, and fails (`E0277`) when `trait MyTrait: Sized {}` is declared.
  2. Verify implementing `unsafe trait Marker {}` without the `unsafe` keyword on `impl` fails with `E0200`.
  3. Verify placing `pub fn foo(&self);` inside a `trait` definition is rejected as a syntax/visibility error (`E0449`).
  4. Verify implementing `trait Sub: Super {}` for a type `T` that does not implement `Super` fails compilation with a missing supertrait bound diagnostic.
- **Primary Source**: The Rust Reference, *Traits* -- https://doc.rust-lang.org/reference/items/traits.html

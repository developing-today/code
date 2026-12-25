# Rust Reference -- Special Types and Traits

- **Track / Cells**: Track D (`D442`, `D443`, `D444`)
- **Batch**: `21513-b334` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://doc.rust-lang.org/reference/special-types-and-traits.html

## 1. Compiler-Known Standard Library Types

Certain standard-library types carry compiler-enforced semantics beyond ordinary library definitions:

- **`Box<T>`**: Marked fundamental, allowing a local crate to implement a foreign trait for `Box<T>` when `T` is local (an exception to standard orphan rules for generic types).
- **`UnsafeCell<T>`**: Disables immutability-based compiler optimizations for interior-mutable values and ensures `static` items containing interior mutability are not placed in read-only memory segments.
- **`std::marker::PhantomData<T>`**: Zero-sized, minimum-alignment marker type treated by the compiler as owning a `T` for variance, drop check, and auto-trait propagation.

## 2. Marker, Operator, and Entry-Point Traits

- **Operator traits**: Traits in `std::ops` and `std::cmp` govern operator overloading, indexing expressions, and function-call expressions.
- **`Copy` and `Clone`**: `Copy` may only be implemented for types that do not implement `Drop` and whose fields (including all enum variant fields and all union variants) are all `Copy`. `Clone` is a supertrait of `Copy` with compiler-provided implementations for built-in types.
- **`Termination`**: Governs acceptable return types for `main` and test functions.

## 3. Auto Traits (`Send`, `Sync`, `Unpin`, `UnwindSafe`, `RefUnwindSafe`)

If no explicit or negative implementation (`impl !AutoTrait for T`) is provided, the compiler synthesizes auto-trait implementations structurally:

- Built-in composites `&T`, `&mut T`, `*const T`, `*mut T`, `[T; n]`, and `[T]` inherit auto traits from `T` unless overridden by a negative impl (for example, `*mut T` has a negative impl for `Send`).
- Function item types and function pointers automatically implement auto traits.
- Closures implement an auto trait if all of their captured value/reference types do.
- Any number of auto traits may be appended as additional bounds on a trait object (e.g., `Box<dyn Debug + Send + UnwindSafe>`).

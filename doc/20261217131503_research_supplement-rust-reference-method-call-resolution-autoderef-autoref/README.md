# Rust Reference: Method-Call Resolution, Autoderef Chains, Autoref, and Disambiguating Call Syntax

- **Track / Cells**: Track D (`D397`-`D399`)
- **Batch / Seat**: `21513-b300` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [The Rust Reference: Method-Call Expressions](https://doc.rust-lang.org/reference/expressions/method-call-expr.html)
  - [The Rust Reference: Call Expressions (Disambiguating Function Call Syntax)](https://doc.rust-lang.org/stable/reference/expressions/call-expr.html)

## 1. Two-Phase Method Lookup Algorithm

Unlike plain function calls (which require explicit borrowing/dereferencing of arguments), a method call `receiver.method(args...)` performs automatic dereferencing (`Deref`) and automatic borrowing (autoref) via a deterministic two-phase algorithm:

### Phase 1: Construct Candidate Receiver Type List

1. Start with the receiver's type `T` and repeatedly dereference it via `Deref` (including built-in reference deref) to form the deref chain `[T, *T, **T, ...]`.
2. If the final type in the chain is a fixed-size array `[U; N]`, append the unsized slice `[U]`.
3. For each type `U` in that chain, expand it into `[U, &U, &mut U]` in order (by-value, shared autoref, mutable autoref).

### Phase 2: Search Each Candidate Type in Order

For each candidate type `C` in the expanded list, search for a visible method matching the receiver `C`:

| Search Priority                       | Lookup Scope                                                                         | Tie-Breaking / Error Rule                                                               |
| ------------------------------------- | ------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------- |
| 1. Inherent methods                   | Methods implemented directly on `C` (`impl C { ... }`)                               | Inherent methods always win over trait methods at the same candidate step.              |
| 2. Trait bounds (for type parameters) | If `C` is a generic type parameter, methods from its trait bounds are searched first | Prevents outer in-scope traits from shadowing explicit generic bounds.                  |
| 3. Visible traits in scope            | Any visible trait implemented for `C`                                                | Multiple matching traits at the same candidate step produce an ambiguity compile error. |

## 2. Selection Before Borrow/Mutability/Safety Validation

A critical subtlety documented in `[expr.method.receiver-constraints]`: method resolution **ignores** receiver mutability, lifetime validity, and whether the method is `unsafe` during candidate selection.

- Once the compiler picks the first matching candidate method, it _then_ checks whether borrowing `&mut`, moving out of a shared reference, or calling an `unsafe` method is legal.
- If that check fails, compilation errors immediately -- the compiler does **not** backtrack to search later candidates in the deref/autoref list.

## 3. Disambiguating Function Call Syntax (Historically "UFCS")

When method lookup is ambiguous or autoderef targets the wrong layer (for example, invoking a method on `Arc<T>` or `Box<T>` rather than `T`, or resolving colliding trait methods), Rust provides explicit path call syntax:

- **Inherent / Smart Pointer Disambiguation**: `Arc::clone(&ptr)` instead of `ptr.clone()` to avoid accidentally calling `T::clone`.
- **Trait Disambiguation**: `<Type as Trait>::method(&value)` to select a specific trait implementation when multiple in-scope traits share a method name.
- **Trait Object Inherent Shadowing**: Avoid defining inherent methods on `dyn Trait` with the same name as a method on `Trait`, because disambiguating syntax invokes the trait method rather than the inherent method.
  | Search Priority | Lookup Scope | Tie-Breaking / Error Rule |
  | --- | --- | --- |
  | 1. Inherent methods | Methods implemented directly on `C` (`impl C { ... }`) | Inherent methods always win over trait methods at the same candidate step. |
  | 2. Trait bounds (for type parameters) | If `C` is a generic type parameter, methods from its trait bounds are searched first | Prevents outer in-scope traits from shadowing explicit generic bounds. |
  | 3. Visible traits in scope | Any visible trait implemented for `C` | Multiple matching traits at the same candidate step produce an ambiguity compile error. |
- Once the compiler picks the first matching candidate method, it _then_ checks whether borrowing `&mut`, moving out of a shared reference, or calling an `unsafe` method is legal.

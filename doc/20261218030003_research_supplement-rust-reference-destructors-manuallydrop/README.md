# Research Supplement: Rust Reference -- Destructors and `ManuallyDrop` Suppression

- **Track / Cells**: Track D (`D433`-`D435`)
- **Batch**: `21513-b327`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Destructors - The Rust Reference](https://doc.rust-lang.org/reference/destructors.html)

## 1. Composition of a Type's Destructor

According to the Rust Reference, the destructor (drop glue) of any type `T` consists of two stages executed automatically when an initialized value goes out of scope or is overwritten:

1. **Custom `Drop` Implementation**: If `T: Drop`, Rust invokes `<T as core::ops::Drop>::drop(&mut self)`.
2. **Recursive Field/Element Destruction**: After `Drop::drop` finishes (or immediately if `T` does not implement `Drop`), Rust recursively runs the destructors of `T`'s constituent fields or elements (struct fields, active enum variant fields, tuple elements, array/slice elements, and captured closure upvars).

Because `<T as Drop>::drop` receives `&mut self`, a `Drop` implementation cannot move fields out of `self` by value unless they are replaced or wrapped (for example, in `Option<U>` or `ManuallyDrop<U>`).

## 2. Suppressing Destructors (`[destructors.manually-suppressing]`)

Safe Rust does **not** guarantee that every value's destructor will run (memory leaks and reference cycles are considered safe). The Rust Reference documents explicit mechanisms for suppressing destructors:

- **`core::mem::ManuallyDrop<T>`**: A zero-cost wrapper type that prevents the compiler from automatically running `T`'s destructor when a variable or struct field goes out of scope. Callers can later invoke `ManuallyDrop::drop` (unsafe) or `ManuallyDrop::into_inner` when explicit lifecycle control is required (such as in FFI boundaries, custom allocators, or unions).
- **`core::mem::forget`**: Moves a value into `ManuallyDrop` and leaks it without running its destructor.

## 3. Temporary Lifetime Extension and Tuple Expressions

When a temporary value is created inside an extending expression (including arguments to an extending tuple struct or tuple enum variant constructor in a `let` binding), its drop scope can be extended to match the enclosing block rather than ending at the semicolon of the statement.

## 4. Engineering Takeaways for Unsafe and FFI Code

1. **Never Rely on `Drop` for Memory Safety**: Sound `unsafe` abstractions (such as scoped threads or arena guards) must remain memory-safe even if a caller passes a guard to `mem::forget` or places it inside `ManuallyDrop`.
2. **Use `ManuallyDrop` Inside `union`s**: Because Rust unions do not know which variant is active, non-`Copy` fields in a `union` must be wrapped in `ManuallyDrop<T>` and dropped manually in the enclosing type's `Drop` implementation.

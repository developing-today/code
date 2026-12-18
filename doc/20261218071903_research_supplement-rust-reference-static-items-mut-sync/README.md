# Rust Reference -- Static Items (`static`, `static mut`, `Sync`)

- **Track / Cells**: Track D (`D445`, `D446`, `D447`)
- **Batch**: `21513-b336` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://doc.rust-lang.org/reference/items/static-items.html

## 1. Allocation, Lifetime, and Initialization

A `static` item defines a single fixed memory allocation in the value namespace of its module or block, initialized by a compile-time constant expression.

- **Single address and `'static` lifetime**: All references and raw pointers to a `static` refer to the same allocation, which lives for the entire duration of the program and never runs `Drop` at program exit.
- **Read-only memory placement**: Non-`mut` statics whose types do not use interior mutability (`UnsafeCell`) may be placed in read-only memory segments.
- **Generics behavior**: A `static` declared inside a generic function or impl produces exactly one shared allocation across all monomorphizations (as if hoisted to module scope), never one copy per type parameter instantiation.

## 2. Thread Safety and `static mut`

- **Immutable statics**: Safe to read from any thread, so their type MUST implement `Sync`.
- **Mutable statics (`static mut`)**: Do not require `Sync`, and are useful for FFI bindings to C globals in `extern` blocks, but every read or write requires an `unsafe` block and manual synchronization to prevent data races.

## 3. Choosing Between `const` and `static`

Prefer `const` by default unless one of three requirements applies:

1. Storing large data where inlining copies at every use site is undesirable.
2. Requiring a single stable memory address across references.
3. Requiring interior mutability (e.g., atomic counters or synchronized singletons).

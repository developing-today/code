# Research Supplement: Rust Reference - Destructors and Drop Scopes

- **Batch / Track**: `21513-b518` / Track D (`D688-D690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: The Rust Reference, "Destructors - Drop scopes", https://doc.rust-lang.org/reference/destructors.html#drop-scopes

## 1. Deterministic Destruction Model

In Rust, every initialized value is associated with a lexical **drop scope**. When control exits a drop scope -- whether by normal fall-through, early exit (`return`, `break`, `continue`, `?`), or stack unwinding during a panic -- Rust deterministically runs the destructor of every still-initialized value owned by that scope.

A value's destructor executes in two phases:

1. If the type implements `Drop`, `Drop::drop(&mut self)` is invoked.
2. Recursively, the destructors of all owned fields or elements are invoked in their defined drop order.

## 2. Guaranteed Drop Order Rules

- **Local Variables**: Dropped in **reverse order of declaration** (LIFO) within their enclosing block. Function parameters are dropped after local variables declared in the function body, in reverse parameter order.
- **Structs, Tuples, and Enum Variants**: Fields are dropped in **declaration order** (first field first), after the enclosing type's own `Drop::drop` completes.
- **Arrays and Slices**: Elements are dropped in ascending index order (`0..len`).
- **Trait Objects (`dyn Trait`)**: Dispatched dynamically via the vtable drop glue to the concrete underlying type's destructor.

## 3. Temporaries, Drop Flags, and Suppression

- **Temporary Drop Scopes**: Temporary values created within an expression are normally dropped at the end of the innermost enclosing statement, unless **temporary lifetime extension** promotes the temporary to the enclosing block (for example, `let r = &Temp::new();`).
- **Dynamic Drop Flags**: When a binding is conditionally moved or initialized across branches, `rustc` inserts hidden stack-local boolean drop flags so each value is dropped at most once and uninitialized memory is never dropped.
- **Suppressing Drops**: `core::mem::forget` and `core::mem::ManuallyDrop<T>` prevent a destructor from running. Because leaking memory or resources is memory-safe in Rust, unsafe code MUST NOT rely on `Drop` always executing for memory soundness.

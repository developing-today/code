# Research Supplement: The Rust Reference -- Variables

- Batch: `21513-b557` (Track D, items `D739-D741`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Sources:
  - The Rust Reference, Variables (`[variable]`): `https://doc.rust-lang.org/reference/variables.html`
  - The Rust Reference, Notation: `https://doc.rust-lang.org/reference/notation.html`

## 1. Definition in the Rust Memory and Execution Model

In the Rust Reference (`[variable.intro]`), a **variable** is formally defined as a component of a stack frame belonging to one of three categories:

1. **Named function parameters** -- introduced by a function or closure parameter list pattern and initialized by the caller's argument values on entry.
2. **Anonymous temporaries** -- compiler-synthesized stack slots created to hold intermediate values produced by expressions (for example, the value referenced by `&expr` or the receiver of a method call).
3. **Named local variables** -- introduced by `let` statements, `match` arm patterns, `if let` / `while let` patterns, or `for` loop patterns.

Unlike `static` items (which occupy a fixed memory address for the entire program duration) or `const` items (which are inlined values without a guaranteed single memory address), variables live in the stack frame of their enclosing function call and are governed by lexical drop scopes and borrow-checker lifetimes.

## 2. Initialization, Definite Assignment, and Move Semantics

- **Definite Initialization**: Local variables declared via `let x: T;` without an initializer may remain uninitialized until every control-flow path reaching a read has initialized `x`. Reading an uninitialized variable is rejected statically at compile time.
- **Mutability (`mut`)**: Bindings are immutable by default; declaring `let mut x` allows reassignment and taking `&mut x`. Note that mutability is a property of the binding/place rather than the underlying type, except when interior mutability (`UnsafeCell<T>`) is involved.
- **Ownership Transfer (Move) and Partial Moves**: Reading a non-`Copy` variable by value moves ownership out of the stack slot, leaving the variable (or moved struct field) logically uninitialized until reassigned. Reassigning a mutable variable drops any previously initialized value before writing the new value.

## 3. Shadowing vs. Mutation and Drop Ordering

- **Shadowing**: Declaring a new `let x = ...;` in the same or inner block introduces a distinct stack variable that shadows the earlier identifier without mutating or immediately dropping the previous variable. The earlier variable remains alive until its own drop scope ends.
- **Drop Order**: Variables within a block are dropped in reverse order of declaration (LIFO), whereas anonymous temporaries are dropped at the end of the enclosing statement (unless extended by temporary lifetime extension rules when bound to a reference in a `let` statement).

## 4. Engineering Relevance for `developing-today/code`

- **Lock Guard Lifetime Hygiene**: Because shadowed variables and statement-scoped temporaries have distinct drop points, holding a `MutexGuard` or `RwLockWriteGuard` in an unused `_` binding drops it immediately, whereas binding `_guard` keeps the lock held until the end of the block.
- **Stack Frame Footprint**: Large stack-allocated local variables and anonymous temporaries in `async fn` state machines are captured into the generated `Future` struct; scoping temporaries tightly or boxing large buffers avoids bloated async state frames.

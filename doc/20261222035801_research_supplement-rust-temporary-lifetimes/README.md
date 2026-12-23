# Research Supplement: Rust Temporary Lifetimes and Lifetime Extension

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track D (`D691-D693`)
- **Batch**: `21513-b521` (`offset-producer-seat`)
- **Canonical Sources**:
  - The Rust Reference (Destructors -- Temporary Scopes & Temporary Lifetime Extension): https://doc.rust-lang.org/reference/destructors.html#temporary-scopes
  - The Rust Edition Guide (Rust 2024 -- Temporary scopes in `if let` and tail expressions): https://doc.rust-lang.org/edition-guide/rust-2024/temporary-if-let-scope.html

## Overview

In Rust, whenever a value expression is used in a place expression context (for example, borrowing `&foo()` or indexing `[1, 2][i]`) without being moved into a named binding, the compiler materializes a **temporary**. The temporary's drop scope determines when its destructor runs, which directly affects borrow-checker validity and lock/resource guard lifetimes (such as `MutexGuard` or `RefCell` borrows).

## Temporary Scopes and Extension Rules

1. **Default Temporary Scope**: By default, a temporary is dropped at the end of the innermost enclosing **statement** (expression statement or `let` statement) or at the end of a non-block control-flow condition/body.
2. **Temporary Lifetime Extension**: When a temporary is created inside the initializer of a `let` statement and its address is taken through an **extending expression** (shared or mutable borrow `&expr` / `&mut expr`, array/tuple/struct constructors, or block expressions whose tail is extending) and bound to a **extending pattern** (binding by reference or nested tuple/struct/slice patterns), the temporary's lifetime is extended to match the enclosing block of the `let` binding rather than ending at the semicolon.
3. **Constant Promotion vs. Lifetime Extension**: Certain pure, side-effect-free temporaries without interior mutability or `Drop` implementations may be promoted to `'static` read-only memory (`&42`), outliving the enclosing function; non-promotable temporaries rely strictly on syntactic lifetime extension.

## Rust 2024 Scope Narrowing Notes

- **`if let` Scruts**: Starting in Rust 2024, temporaries created in the scrutinee of an `if let` expression are dropped _before_ entering the `else` branch (whereas Rust 2021 kept them alive across the `else` branch, frequently causing unexpected `Mutex` deadlocks or `RefCell` panics).
- **Block Tail Expressions**: Rust 2024 also narrows tail-expression temporaries so they drop before local variables declared in the same block, preventing reverse-order borrow conflicts when returning values derived from local locks.

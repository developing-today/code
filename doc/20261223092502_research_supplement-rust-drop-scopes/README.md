# Rust Reference: Drop Scopes Research Supplement

- Story: `developing-today/code#21513` (Track D, cells `D781-D783`; parent `#18437`, epic `#20785`)
- Primary Source: The Rust Reference, "Destructors -- Drop scopes" (`https://doc.rust-lang.org/reference/destructors.html#drop-scopes`)
- Supporting Reference: The Rust Edition Guide (Rust 2024), "Temporary scopes" (`https://doc.rust-lang.org/edition-guide/rust-2024/temporary-tail-expr-scope.html`, `https://doc.rust-lang.org/edition-guide/rust-2024/temporary-if-let-scope.html`)

## 1. Drop Scope Hierarchy

Every variable binding and temporary value in Rust is associated with a **drop scope** that determines the exact lexical point at which its destructor (`Drop::drop` followed by recursive field drops) executes if the value has not been moved out.

Nested drop scopes from coarsest to finest:

1. **Function / Closure Body Scope**: Owns function parameters (dropped after the function body finishes, in reverse parameter order) and top-level block locals.
2. **Block Scope (`{ ... }`)**: Owns local `let` bindings declared directly inside the block. Local bindings are dropped in **reverse order of declaration (LIFO)** when control leaves the block (via fallthrough, `return`, `break`, `continue`, or unwind).
3. **Statement Scope**: Owns temporaries created during evaluation of a single statement (e.g., an expression statement `foo(Bar::new());` or a `let` initializer unless extended). Temporaries drop at the terminating `;`.
4. **Expression / Sub-Expression Scopes**: Control temporary lifetimes inside short-circuiting boolean operators (`&&`, `||`), loop conditions, `match` arms, and `if`/`while` conditions.

## 2. Composite Value Drop Order

When a composite value drops, Rust follows deterministic field rules:

- **Structs & Tuples**: `Drop::drop(&mut self)` runs first (if implemented), then fields drop in **declaration order** (top-to-bottom / tuple index `0, 1, ...`). Note that this is the _opposite_ of local variable LIFO order.
- **Enums**: Active variant's fields drop in declaration order.
- **Arrays & Slices**: Elements drop from index `0` to `len - 1`.
- **Closure Captures**: Captured values drop in an unspecified order (do not rely on capture drop ordering for lock release).

## 3. Temporary Lifetime Extension

Normally, temporaries created inside a `let` initializer drop at the semicolon `;`:

```rust
// Fails: temporary String drops at `;`, leaving `s` dangling.
// let s = String::from("hi").as_str();
```

However, Rust applies **temporary lifetime extension** when a temporary appears in an _extending expression_ (direct `&expr`, `&mut expr`, struct/tuple/array constructors containing `&expr`) on the right-hand side of a `let` binding. The temporary's drop scope is promoted to the enclosing block scope of the `let` binding, allowing idioms like:

```rust
let r: &String = &String::from("extended");
```

Note that method calls (`.as_str()`, `.borrow()`) break the extending expression chain, which is why `let guard = mutex.lock().unwrap();` works (the `MutexGuard` is bound by value, not a reference to a temporary), whereas `let x = mutex.lock().unwrap().field;` drops the `MutexGuard` at the semicolon.

## 4. Subtle Deadlock Trap & Rust 2024 Edition Changes

In Rust 2021 and earlier, temporaries created in a block's **tail expression** or an **`if let` scrutinee** lived until the _end of the enclosing block/statement_ rather than dropping before locals or before the `else` branch. This caused notorious `Mutex` / `RwLock` deadlocks:

```rust
// Rust 2021: read lock temporary in `if let` stays alive across `else`!
if let Some(v) = rwlock.read().unwrap().get(&k) {
    use_val(v);
} else {
    // Deadlock in Rust 2021; fixed in Rust 2024!
    rwlock.write().unwrap().insert(k, default);
}
```

**Rust 2024** narrows two key temporary scopes:

- **`if let` scrutinee temporaries** drop before entering the `else` branch.
- **Block tail-expression temporaries** drop _before_ the block's local variables, matching intuitive lock-release order.

## 5. Relevance to `developing-today/code`

Across Rust crates in `developing-today/code`, understanding drop scope boundaries prevents lock-ordering deadlocks (`MutexGuard` / `RwLockReadGuard` held across `else` or `.await` points) and clarifies why explicit `drop(guard)` or inner `{ ... }` scopes remain essential in async and concurrent code.

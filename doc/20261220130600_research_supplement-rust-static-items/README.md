# Research Supplement: The Rust Reference -- Static Items (`[items.static]`)

- **Batch**: `21513-b444` (`code-producer-seat`)
- **Cells**: `D589-D591` (Track D -- Rust Language Reference Semantics)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [Static items - The Rust Reference](https://doc.rust-lang.org/reference/items/static-items.html) (`[items.static]`)

## 1. Allocation Identity and Lifetime Semantics

Unlike a `const` item (which is inlined at each use site without guaranteeing a single memory address), a `static` item defines a single program-wide allocation in the **value namespace** of its enclosing module or block:

- **Single Allocation (`[items.static.intro]`)**: All references and raw pointers to the static refer to the same allocation.
- **Static Lifetime & No Drop (`[items.static.lifetime]`)**: Static items have the `'static` lifetime and **do not run `Drop`** at program termination.
- **Compile-Time Initialization (`[items.static.init]`)**: Initializer expressions are constant expressions evaluated at compile time; they may read from other statics (reading the initial value if reading a mutable static).
- **Read-Only Placement (`[items.static.read-only]`)**: Non-`mut` statics whose type lacks interior mutability may be placed in read-only memory (e.g., `.rodata`).

## 2. Safety, `Sync`, and `static mut` Rules

| Form                      | `Sync` Required?               | Access Safety                                                                                   | Notes                                                                                                          |
| ------------------------- | ------------------------------ | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `static X: T = ...;`      | Yes (`[items.static.sync]`)    | Safe                                                                                            | Use interior mutability (`Atomic*`, `Mutex`, `OnceLock`) for safe shared mutation.                             |
| `static mut X: T = ...;`  | No (`[items.static.mut.sync]`) | `unsafe` required for reads and writes (`[items.static.mut.safety]`)                            | Prone to data races and aliasing UB; prefer `&raw mut` over `&mut` when FFI or low-level code requires it.     |
| `extern { static X: T; }` | Follows mutability rule        | `safe`/`unsafe` qualifiers allowed only in `extern` blocks (`[items.static.safety-qualifiers]`) | Initializer must be omitted in `extern` blocks and provided for free statics (`[items.static.init-omission]`). |

## 3. When to Prefer `const` vs `static` (`[items.static.alternate]`)

The Rust Reference recommends preferring `const` over `static` unless at least one of three conditions holds:

1. Large amounts of data are being stored (avoiding repeated copies or stack pressure).
2. The single-address identity property of statics is required.
3. Interior mutability is required.

## 4. Verification & Design Takeaways for Spec-Gen

- Generated Rust libraries should default to `const` for small scalar values, use `static` with `OnceLock`/`LazyLock`/`Atomic*` for shared global state, and avoid `static mut` outside strictly bounded FFI bindings.

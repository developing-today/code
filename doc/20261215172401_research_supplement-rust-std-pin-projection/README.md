# Rust `std::pin`: Drop Guarantee, `Unpin`, and Structural Pinning Projections

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b215` / Track D (`D283`-`D285`)
- **Primary Reference**: Rust Standard Library Documentation, `std::pin` module (`https://doc.rust-lang.org/std/pin/index.html`).

## 1. Address-Sensitive State and the Drop Guarantee

A value is **pinned** once placed in a state guaranteed to remain at the same memory address until its `drop` runs. Address-sensitive types (such as compiler-generated `async` `Future` state machines and intrusive data structures) follow a three-phase lifecycle:

1. Constructed freely movable (before any self-referential pointer is established).
2. Pinned upon the first address-sensitive operation (e.g., first `Future::poll`).
3. Accessed subsequently through `Pin<&mut Self>` so internal `unsafe` code can rely on address stability.

- **The `Drop` Guarantee**: Pinned storage MUST NOT be deallocated or reused without invoking `drop` on the pinned value first; otherwise, neighboring elements or self-referential pointers could dangle.

## 2. Structural Pinning Requirements

Exposing a field of a pinned struct through a pinning pointer (`Pin<&mut Field>`) is **pin projection**; choosing which fields inherit pinning is **structural pinning**. Every type providing structural pinning projections MUST uphold four invariants:

1. **Structural `Unpin`**: The outer struct may implement `Unpin` **only** if all of its structurally pinned fields are also `Unpin`. Writing an unconditional `impl<T> Unpin for Struct<T> {}` while projecting `Pin<&mut T>` is unsound.
2. **Pinned Destruction (`Drop` Hygiene)**: Because `Drop::drop` takes `&mut self` (not `Pin<&mut Self>`), the destructor MUST be written as if its receiver were `Pin<&mut Self>` and MUST NOT move out of structurally pinned fields. Consequently, structs with structural pinning MUST NOT be `#[repr(packed)]`.
3. **Structural Notice of Destruction**: Once the outer struct is pinned, its storage cannot be reused without running destructors for all structurally pinned fields -- even if an earlier element's destructor panics (for example, `VecDeque<T>` does not provide structural pinning projections because a panicking element destructor can leave remaining elements undropped unless the container aborts).
4. **No Escape Hatches (`take` / Interior Mutability)**: No safe method may move a structurally pinned field out of a pinned struct (e.g., `Option::take`-like APIs) or expose `&mut Field` via shared-reference interior mutability (as `RefCell::borrow_mut` would allow if `RefCell` offered `Pin<&mut Self> -> Pin<&mut T>`).

## 3. Spec-Gen and Verification Implications

- Unsafe Rust specs implementing manual `Pin` projections must audit all four invariants (`Unpin` bounds, `Drop` non-movement, panic-safe destruction, and absence of `#[repr(packed)]` or `&mut` escape hatches) rather than checking only the projection accessor itself.

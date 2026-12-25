# Rust Reference: Visibility and Privacy (`pub`, Scoped Visibility, and `pub use` Re-exports)

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track D (`D400`-`D402`)
- **Primary Source**:
  - The Rust Reference, _Visibility and privacy_: https://doc.rust-lang.org/reference/visibility-and-privacy.html

## 1. Default Privacy & Exceptions

In Rust, visibility answers whether an item can be referenced from a given module location. By default, **all items are private** (accessible only within their defining module and its descendant submodules, including `#[cfg(test)] mod tests`), with exactly two exceptions:

1. **Associated items in a `pub trait`** are public by default (and cannot carry explicit visibility qualifiers).
2. **Variants of a `pub enum`** (and their fields) are public by default.

An item marked `pub` can be accessed from another module `m` only if `m` can also access every ancestor module along the path to that item, or if the item is re-exported along a visible path.

## 2. Scoped Visibility Modifiers

Rust supports five visibility forms:

- **`pub`**: Visible globally (including outside the defining crate, subject to ancestor module reachability or re-exports).
- **`pub(crate)`**: Visible anywhere within the current crate, but never outside it.
- **`pub(super)`**: Visible to the parent module and its descendants (equivalent to `pub(in super)`). Invalid at the crate root because no parent module exists.
- **`pub(self)`**: Visible only to the current module and its descendants (equivalent to `pub(in self)` or omitting `pub`).
- **`pub(in SimplePath)`**: Visible within the specified ancestor module path and its descendants. `SimplePath` MUST resolve directly to an ancestor module of the item being declared, and each path segment MUST refer directly to a module (not an alias introduced by a `use` statement).

### Restriction Semantics

Scoped visibility only **restricts** an item's visibility; it never overrides a private ancestor module. Even if an item is declared `pub(crate)`, callers in sibling modules still require access to all intermediate modules between the caller and the item unless a re-export bridges the path.

## 3. Re-Exporting (`pub use`) & Encapsulation Patterns

`pub use` re-exports an item at a new path, allowing crates to expose a flat public API while keeping internal module layouts private:

```rust
pub use self::implementation::api;

mod implementation {
    pub mod api {
        pub fn f() {}
    }
}
```

- External crates cannot name `implementation::api::f` (privacy error on private `mod implementation`), but `api::f` is valid and public.
- Re-exporting a private item with a wider visibility (e.g., `pub use private_mod::private_fn;`) is rejected by privacy checking (`E0365` / private-in-public rules); the target item itself must have at least the visibility of the `pub use` declaration.
- **Sealed traits** rely on this interaction: placing a `pub trait Sealed {}` inside a private module allows public traits to list `private::Sealed` as a supertrait while preventing downstream crates from implementing `Sealed`.

## 4. Verification Checklist for Rust API & Spec Design

- Prefer `pub(crate)` or `pub(super)` for internal cross-module helpers rather than `pub` inside private modules when the item is never meant to be re-exported.
- Verify `pub(in ...)` paths reference ancestor modules directly without `use` aliases.
- Audit `pub use` re-exports at crate boundaries to ensure internal implementation modules remain private without leaking unnameable types in public signatures.
  - The Rust Reference, *Visibility and privacy*: https://doc.rust-lang.org/reference/visibility-and-privacy.html

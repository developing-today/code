# Research Supplement: The Rust Reference -- Visibility and Privacy

- **Batch / Seat**: `21513-b451` (`offset-producer-seat`)
- **Cells**: `D598-D600` (Track D -- Rust Language Reference)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [Visibility and privacy - The Rust Reference](https://doc.rust-lang.org/reference/visibility-and-privacy.html)

## 1. Namespace Hierarchy & Default Privacy

Rust resolves names across a global module hierarchy and enforces privacy checks on every item access to answer whether a given item may be named at a specific location:

- **Default rule**: Every item is private to its declaring module by default.
- **Two exceptions**: Associated items inside a `pub trait` and variants inside a `pub enum` are public by default.
- **Access rule**: A private item is accessible within its declaring module and all descendant modules (including inline `#[cfg(test)] mod test` submodules). A public item is accessible externally from module `m` only if all ancestor modules along the path are accessible from `m`, or if the item is reachable via a public re-export.

## 2. Scoped Visibility Modifiers

Beyond private and unrestricted `pub`, Rust supports path-scoped visibility restrictions:

- `pub(crate)` -- visible anywhere within the current crate.
- `pub(super)` -- visible to the parent module (equivalent to `pub(in super)`).
- `pub(self)` -- visible only to the current module (equivalent to `pub(in self)` or omitting `pub`).
- `pub(in SimplePath)` -- visible within the specified ancestor module path and its descendants.

A scoped visibility modifier adds an upper bound on reachability; it never bypasses privacy on enclosing ancestor modules.

## 3. Re-Exporting (`pub use`) & Encapsulation

- A `pub use` directive publicly re-exports an item (such as `pub use self::implementation::api;`) so external callers can access `api::f` even when `mod implementation` remains private.
- Re-exports allow crate authors to maintain a stable public facade while keeping internal module layouts private and refactorable.

## 4. Engineering Takeaways for `developing-today/code`

- Prefer `pub(crate)` or `pub(super)` for internal cross-module helpers in workspace crates to minimize accidental public API surface area.
- Use `pub use` facades at crate roots to decouple internal file structure from external imports, while keeping implementation modules private.

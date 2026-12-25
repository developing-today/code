# Rust Reference: `use` Declarations, Path Trees, Glob Resolution, and Re-Exports

- **Track / Cells**: Track D (`D787-D789`)
- **Batch**: `21513-b594` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Reference -- Use declarations](https://doc.rust-lang.org/reference/items/use-declarations.html)

## 1. Scope and Purpose

A Rust `use` declaration creates one or more local name bindings synonymous with another path, shortening references to items across module and crate boundaries without duplicating definitions. Unlike C/C++ `#include` directives, `use` declarations operate strictly at the name-resolution layer across Rust's three namespaces (types, values, and macros) and respect item visibility rules at every segment of the resolved path.

## 2. Syntax and Path-Tree Forms

The Rust Reference defines `UseDeclaration` as `use UseTree ;`, where `UseTree` supports three recursive forms:

1. **Simple path with optional `as` rename**: `use a::b::c;` binds `c` in the current module scope, while `use a::b::c as d;` binds `d` instead.
2. **Unnamed (underscore) import**: `use a::b::Trait as _;` brings a trait's methods into scope for method resolution without introducing a name binding into the type namespace, avoiding name collisions while enabling trait method calls.
3. **Nested path trees**: `use a::b::{self, c, d as e, f::{g, h}};` expands recursively into individual `use` bindings. Within a braced list, `self` refers to the prefix path itself (`a::b`), and trailing commas are permitted.
4. **Glob imports**: `use a::b::*;` imports all public (or visible) items from module or enum `a::b` into the current scope.

### Path Anchors and Editions

- `crate::` anchors resolution at the current crate root.
- `self::` anchors at the current module; `super::` moves one level up the module hierarchy.
- Starting with Rust 2018, leading `::` paths (`::ext_crate::item`) strictly refer to external crates in the extern prelude, whereas bare leading paths check the current module, external crates, and standard preludes according to edition-specific uniform-path rules.

## 3. Namespace Binding, Shadowing, and Glob Precedence

Because a single path can identify items in multiple namespaces (for example, a unit struct `Foo` in both the type and value namespaces, or a module and a macro), `use path::Foo;` binds `Foo` in every namespace where a visible item exists at `path::Foo`.

Key resolution invariants:

- **Explicit beats glob**: An explicitly declared item or explicit `use` binding in a module shadows any identically named item brought in via a glob (`*`) import in the same module.
- **Glob ambiguity**: If two glob imports introduce the same name in the same namespace and no explicit binding shadows it, the name is not an error until it is actually referenced, at which point resolution fails with an ambiguity error.
- **No self-shadowing of explicit items**: Two explicit `use` declarations binding the same name in the same namespace within the same module produce a duplicate-definition error (except when one is in a different namespace).
- **Prelude interaction**: Items in the current module (both explicit and glob-imported) shadow items from the standard library prelude, and `macro_use` / textual macro scopes follow distinct macro-resolution precedence rules.

## 4. Re-Exports (`pub use`) and Visibility Constraints

Attaching a visibility modifier (`pub`, `pub(crate)`, `pub(super)`, or `pub(in path)`) turns a `use` declaration into a **re-export**, making the bound name visible to external callers as if it were defined in the re-exporting module:

- **Accessibility requirement**: The target item must be at least as accessible as the re-export's visibility, unless the target is reachable only through private modules while the item itself is `pub` (the classic "private-module facade" pattern).
- **Private-module facade**: A crate can keep internal modules private (`mod detail;`) while marking types inside `detail` as `pub` and exposing them via `pub use detail::PublicType;`. External callers can name `PublicType` through the re-export path without being able to traverse `detail`.
- **Enum variant and trait re-exports**: `pub use MyEnum::*;` re-exports all variants of `MyEnum` (which inherit the enum's visibility); `pub use some_mod::MyTrait as _;` is rejected because unnamed imports cannot be re-exported.

## 5. Design Relevance for `developing-today/code`

- **Clean facade boundaries**: Structuring crate APIs around private implementation modules with explicit `pub use` facades keeps internal refactoring decoupled from public module paths.
- **Collision-free trait ergonomics**: Preferring `use crate::traits::SomeExt as _;` in internal modules keeps method resolution explicit without polluting type namespaces or triggering unused-import ambiguity.
- **Deterministic lint and review hygiene**: Avoiding wildcard `use foo::*;` outside tightly scoped preludes or test modules prevents silent name-resolution ambiguity when upstream modules add new public items.

## 6. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and all links resolve (`https://doc.rust-lang.org/reference/items/use-declarations.html`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.

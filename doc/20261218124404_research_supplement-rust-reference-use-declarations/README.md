# Research Supplement: The Rust Reference -- Use Declarations

- **Batch**: `21513-b347` (`offset-producer-seat`)
- **Track / Cells**: Track D (`D460`-`D462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Use declarations_ -- https://doc.rust-lang.org/reference/items/use-declarations.html

## 1. Use-Tree Grammar and Multi-Namespace Binding (D460)

A `use` declaration creates one or more local name bindings synonymous with another path, valid inside modules, blocks, and functions:

```text
UseDeclaration :
    use UseTree ;

UseTree :
      ( SimplePath? :: )? *
    | ( SimplePath? :: )? { ( UseTree ( , UseTree )* ,? )? }
    | SimplePath ( as ( IDENTIFIER | _ ) )?
```

Key semantic rules from the Rust Reference:

- **All-Namespace Binding**: A single `use path::Item;` binds `Item` simultaneously in **every** namespace (type, value, and macro) in which `path::Item` exists. For example, importing a tuple struct `use m::S;` binds both the type `S` and its value-namespace constructor `S(...)`.
- **Nested Braced Trees and `self`**: Braced lists (`use a::{self, b::{c, d as e}};`) desugar into independent `use` declarations. `self` inside a braced list imports the parent path itself (`use a::{self, b}` -> `use a; use a::b;`).
- **Edition 2018+ Path Anchoring**: Paths in `use` declarations are anchored at the crate root or external crate prelude (`crate::`, `self::`, `super::`, or an external crate name); a leading `::` strictly forces lookup in the external crate prelude (`::std::fmt`).

## 2. Re-Exports, Underscore Imports, and Glob Precedence (D461)

### Visibility and Re-Exports (`pub use`)

A `use` declaration defaults to private visibility in its enclosing module. Adding a visibility modifier (`pub use`, `pub(crate) use`, `pub(super) use`) **re-exports** the target item under the new path. The target item itself must be visible at the site of the `use` declaration, and re-exporting a `pub` item through a private module (`mod private { pub struct S; } pub use private::S;`) is legal and commonly used to flatten crate APIs.

### Unnamed Trait Imports (`use Trait as _;`)

Renaming a trait to `_` (`use std::io::Write as _;`) brings the trait's methods into scope for method resolution **without binding the trait's name** into the type namespace. This prevents name collisions when multiple traits share a name or when only method dispatch is needed. Only traits can be meaningfully imported as `_` (non-trait items imported as `_` bind nothing, though they still check path validity).

### Glob Imports (`use path::*;`)

A glob import brings all visible items from a module or enum into scope, with strict conflict-resolution precedence:

1. **Explicit items and explicit `use` imports shadow glob imports** in the same module without error.
2. **Two glob imports introducing the same name** do not error on declaration, **only if the ambiguous name is actually referenced** in that scope.
3. Glob imports cannot import items from a `trait` (only modules and enums).

## 3. Restrictions and Spec-Gen Invariants (D462)

- **Self-Referential and Cyclic Imports**: `use` declarations cannot create circular alias chains (`use a as b; use b as a;`) without resolving to a concrete item.
- **Block-Scoped `use` Isolation**: A `use` declaration inside a function or block is visible only within that block and cannot be re-exported with `pub use` to outer modules.
- **Macro Namespace Interaction**: `use` can import macro_rules! macros (when exported) and procedural macros (`use serde::Serialize;`), binding the macro namespace independently of whether a type or value of the same name also exists.
- **Compiler & Spec-Gen Test Targets**:
  1. Verify `use m::TupleStruct;` binds both type and value namespaces simultaneously, whereas `use Trait as _;` enables method calls while rejecting `Trait` as a type path.
  2. Verify an explicit `use a::Foo;` silently shadows `use b::*;` (where `b::Foo` exists), whereas two globs `use a::*; use b::*;` fail only when `Foo` is referenced.
  3. Verify `use a::{self, b};` imports both `a` and `a::b` identically to separate declarations.
  4. Verify `pub use private_mod::PublicType;` exposes `PublicType` publicly while keeping `private_mod` inaccessible.
- **Primary Source**: The Rust Reference, *Use declarations* -- https://doc.rust-lang.org/reference/items/use-declarations.html

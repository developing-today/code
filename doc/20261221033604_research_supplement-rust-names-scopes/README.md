# Research Supplement: The Rust Reference -- Scopes (`names/scopes`)

- **Batch**: `21513-b473` (`offset-producer-seat`, Track D, cells `D628-D630`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Scopes_ (`https://doc.rust-lang.org/reference/names/scopes.html`)

## 1. Definition and Item Scopes

In Rust, a **scope** is the region of source text where a named entity may be referenced by its bare name. Scoping rules depend on the entity kind and where it is declared:

- **Module-level items**: An item declared directly in a module is in scope from the start of the module to the end of the module (order-independent within the module) and is a member of that module accessible via paths.
- **Statement-level items**: An item declared as a statement inside a block is in scope from the start of that block to the end of that block.
- **Nested modules**: Item names from outer modules are **not** automatically in scope inside a nested `mod` block; nested modules must reference outer items via paths (e.g., `super::...` or `crate::...`).
- **Associated items**: Associated items are **not** lexically scoped; they are referenced via paths leading from their type or trait (or via method-call syntax). Duplicate associated items in the same namespace within a trait or `impl` are an error.
- **Preludes**: Preludes bring entities into scope in every module without making them members of those modules; they are implicitly queried during name resolution.

## 2. Pattern Binding Scopes and Shadowing Restrictions

Local variable pattern bindings are scoped lexically by construct:

- **`let` statements**: From immediately after the `let` statement to the end of the enclosing block.
- **Function / closure parameters**: Within the function or closure body.
- **`for` loop bindings**: Within the loop body.
- **`match` arm bindings**: Within the match guard and the match arm expression.
- **Item boundary**: Local variable scopes **do not** extend into nested item declarations (`fn`, `struct`, `const`, `static`, etc.) defined inside a block.

Pattern bindings may shadow other names in scope **except** for the following, which are compile-time errors when shadowed by a pattern binding:

1. Const generic parameters
2. `static` items
3. `const` items
4. Constructors for structs and enums (e.g., unit/tuple struct or enum variant constructors)

## 3. Generic Parameters, Lifetimes, Loop Labels, and Derive Helpers

- **Generic parameters**: In scope throughout the item they are declared on, and **order-independent** within the generic parameter list itself (a parameter may reference a parameter declared later in the same list).
- **Higher-Ranked Trait Bounds (HRTBs)**: Lifetimes declared in `for<'a>` are in scope in the type and bounds of a `TypeBoundWhereClauseItem`, the bound type path of a `TraitBound`, or the parameters and return type of a `BareFunctionType`.
- **Const / static lifetime restriction**: `const` items, `static` items, and `const` contexts only allow `'static` lifetime references (though associated `const`s may reference lifetimes declared on their enclosing trait or `impl`). `impl Trait` types can only reference lifetimes declared on a function or implementation.
- **Loop labels**: Scoped from declaration to the end of the loop expression, and **do not** cross into items, closures, `async` blocks, const arguments, const contexts, or the iterator expression of the defining `for` loop.
- **Derive macro helper attributes**: In scope from immediately after the `#[derive(...)]` attribute to the end of the annotated item.

## 4. Relevance to Static Analysis and Spec Generation

For Rust name-resolution and AST-analysis tooling (`developing-today/code`):

- Model module/block item scopes as unordered across the enclosing scope while keeping `let` bindings strictly sequential.
- Enforce the four pattern-shadowing prohibitions (const generics, `static`, `const`, and struct/enum constructors) and loop-label barriers across closures and `async` blocks.

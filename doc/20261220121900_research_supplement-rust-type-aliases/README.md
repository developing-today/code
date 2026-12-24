# Research Supplement: The Rust Reference -- Type Aliases (`[items.type]`)

- **Batch**: `21513-b442` (`code-producer-seat`)
- **Cells**: `D586-D588` (Track D -- Rust Language Reference Semantics)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [Type aliases - The Rust Reference](https://doc.rust-lang.org/reference/items/type-aliases.html) (`[items.type]`)

## 1. Grammar and Namespace Binding

A Rust type alias is declared with the `type` keyword and binds a new identifier to an existing type within the **type namespace** of its enclosing module or block:

```text
TypeAlias ->
    type IDENTIFIER GenericParams? ( : Bounds? )? WhereClause? ( = Type WhereClause? )? ;
```

Unlike a newtype struct (`struct Wrapper(Inner);`), a type alias does **not** create a distinct nominal type; it is a transparent synonym for the underlying `Type`.

## 2. Context-Dependent Validity Rules

The Rust Reference distinguishes three syntactic contexts for `TypeAlias`:

| Context                                 | Rule ID                         | `= Type` Required?                                                           | `: Bounds` Allowed? |
| --------------------------------------- | ------------------------------- | ---------------------------------------------------------------------------- | ------------------- |
| Free / module / block type alias        | `[items.type.associated-type]`  | Required                                                                     | Forbidden           |
| Associated type in a `trait` definition | `[items.type.associated-trait]` | Forbidden (in standard reference grammar for non-defaulted associated types) | Allowed             |
| Associated type in a `trait impl` block | `[items.type.associated-impl]`  | Required                                                                     | Forbidden           |

## 3. Deprecated `where` Clause Placement (`[items.type.deprecated]`)

For associated type aliases inside trait implementations, placing a `where` clause **before** the equals sign is deprecated:

- **Deprecated**: `type TypeAlias<T> where T: Foo = Bar<T>;`
- **Preferred**: `type TypeAlias<T> = Bar<T> where T: Foo;`

Keeping `where` clauses after `= Type` aligns with Generic Associated Types (GATs) syntax and avoids ambiguity between bounds on the alias itself versus the aliased definition.

## 4. Verification & Design Takeaways for Spec-Gen

- Spec-gen Rust AST generators and code-quality linters should always emit trailing `where` clauses after `= Type` on associated type implementations.
- Remember that `use` paths cannot refer to enum variants through a type alias, and type aliases do not introduce new trait coherence boundaries (orphan rules see through the alias to the underlying type).

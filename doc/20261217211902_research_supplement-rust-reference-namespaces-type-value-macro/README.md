# Rust Reference: Namespaces (Type, Value, Macro, Lifetime, Label) and Sub-Namespaces

- **Track / Cells**: Track D (`D418`-`D420`)
- **Batch**: `21513-b316` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://doc.rust-lang.org/reference/names/namespaces.html>
- **Companion Source**: <https://doc.rust-lang.org/reference/names/name-resolution.html>

## 1. The Five Rust Namespaces

The Rust Reference segregates declared names into five distinct namespaces based on the kind of entity they denote, allowing identical identifiers in different namespaces to coexist without conflict:

1. **Type Namespace**: Module declarations, external crate declarations and prelude items, `struct`/`union`/`enum` and enum variant declarations, `trait` items, type aliases, associated types, built-in primitive types (`bool`, numeric types, `char`, `str`), generic type parameters, `Self` type, and tool attribute modules.
2. **Value Namespace**: Function declarations, `const` and `static` items, unit/tuple `struct` constructors, enum variant constructors, `Self` constructors, generic `const` parameters, associated constants and functions, local bindings (`let`, `if let`, `while let`, `for`, `match` arms, function/closure parameters), and captured closure variables.
3. **Macro Namespace**: `macro_rules!` declarations, built-in attributes, tool attributes, function-like procedural macros, derive macros, derive macro helpers, and attribute macros.
4. **Lifetime Namespace**: Generic lifetime parameters (`'a`).
5. **Label Namespace**: Loop labels and labeled block labels (`'outer: loop { ... }`).

Because these namespaces are disjoint, a single identifier such as `Foo` can simultaneously name a tuple struct in the type namespace, its constructor in the value namespace, a `macro_rules! Foo` in the macro namespace, a lifetime `'Foo` in the lifetime namespace, and a loop label `'Foo` in the label namespace.

## 2. Macro Sub-Namespaces

The macro namespace is subdivided into two independent sub-namespaces to prevent shadowing between different invocation syntaxes:

- **Bang-style macros**: Resolved when invoking `name!(...)` (such as `macro_rules!` and function-like procedural macros). Attribute macros in scope are ignored.
- **Attributes**: Resolved when applying `#[name]` (built-in attributes, tool attributes, attribute macros, derive macros/helpers). Bang-style macros in scope are ignored.

This split allows entities such as the `#[cfg(...)]` attribute and the `cfg!(...)` macro to share the same identifier unambiguously.

## 3. Named Entities Outside Any Namespace

Two categories of named constructs do not inhabit any of the five namespaces:

- **Fields**: Named fields of structs, enums, and unions belong solely to their enclosing type and are resolved only through field expressions or struct patterns targeting that specific type.
- **`use` declarations**: A `use` item does not reside in a single namespace; instead, it imports aliases into all applicable namespaces simultaneously (for example, `use m::Foo;` imports both `Foo` the type and `Foo` the tuple-struct constructor, and `Foo` the macro if present).

## 4. Relevance to Spec-Gen and Name-Resolution Verification

Formalizing Rust's namespace partition is essential for AST resolvers, macro-expansion tests, and import diagnostics:

- Multi-namespace `use` imports must preserve simultaneous bindings across type, value, and macro namespaces (including re-exports via `pub use`).
- Macro resolution tests must verify that bang-style and attribute sub-namespaces never shadow each other.
- Tuple and unit structs must register entries in both the type namespace and value namespace, whereas braced structs register only in the type namespace.

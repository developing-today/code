# Rust Reference: Type Parameters and Generic Parameter Scopes

## Scope and Context

- **Batch / Track**: `21513-b572` / Track D (`D760-D762`)
- **Primary References**:
  - [The Rust Reference: Type parameters (Section 10.1.18)](https://doc.rust-lang.org/reference/types/parameters.html)
  - [The Rust Reference: Scopes -- Generic parameter scopes (Section 12.2)](https://doc.rust-lang.org/reference/names/scopes.html)

## Type Parameters as Types (`[type.generic]`)

Within the body of an item that declares type parameters (such as functions, structs, enums, traits, or `impl` blocks), each declared type parameter name denotes a type in the type namespace:

```rust
fn to_vec<A: Clone>(xs: &[A]) -> Vec<A> {
    if xs.is_empty() {
        return vec![];
    }
    let first: A = xs[0].clone();
    let mut rest: Vec<A> = to_vec(&xs[1..]);
    rest.insert(0, first);
    rest
}
```

In this definition, `first` has type `A` (referring to `to_vec`'s type parameter `A`) and `rest` has type `Vec<A>`, parameterized by `A`. Trait bounds such as `A: Clone` determine which operations (here `.clone()`) are type-checked inside the generic body prior to monomorphization.

## Generic Parameter Scoping Rules (`[names.scopes.generic-parameters]`)

- **Item-Wide Scope**: Generic parameters declared in a `GenericParams` list are in scope throughout the declaring item (signature, `where` clauses, and body).
- **Order Independence**: Within a `GenericParams` list, all generic parameters are in scope regardless of declaration order, allowing a parameter or bound to reference another parameter declared later in the same list.
- **Const Contexts & Inner Items**: Unlike local variables, generic type parameters of an outer function are not automatically inherited by nested `fn`, `struct`, or `static` items declared inside the function body, and `const`/`static` items permit only `'static` lifetime references unless associated with a trait or `impl`.

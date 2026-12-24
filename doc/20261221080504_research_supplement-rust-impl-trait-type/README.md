# Research Supplement: The Rust Reference -- `impl Trait` Type

- **Track / Slice**: Track D (D640-D642)
- **Batch**: `21513-b482` (`code-producer-seat`)
- **Base Commit**: `716d6602fc3ade8bf8dd78af058a68f823f85df3`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Impl trait type_ (`[type.impl-trait]`) ([doc.rust-lang.org](https://doc.rust-lang.org/reference/types/impl-trait.html))

## 1. Overview and Bound Grammar

`impl Trait` specifies an unnamed, concrete type that implements a specified set of bounds (`ImplTraitType` / `ImplTraitTypeOneBound`).

Per `[type.impl-trait.bounds]`:

- There must be **at least one trait bound**.
- There may be **at most one `use<..>` precise-capturing bound**.
- There may be **at most one opt-out bound** (such as `?Sized`).

## 2. Argument Position (APIT) vs. Return Position (RPIT)

Although both positions share the `impl Trait` syntax, their type-theoretic roles are duals of each other:

| Aspect                             | Argument Position (`fn f(x: impl Trait)`)                                                                                   | Return Position (`fn f() -> impl Trait`)                                                                                                       |
| ---------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| **Who chooses the concrete type?** | **Caller** chooses the concrete type (universal quantification).                                                            | **Callee** chooses a single hidden concrete type (existential / opaque type).                                                                  |
| **Equivalence to generics**        | Syntactic sugar for an anonymous generic type parameter `<T: Trait>` that cannot be named via turbofish in `GenericParams`. | **Not** equivalent to `<T: Trait>() -> T`, where the caller would choose `T`.                                                                  |
| **Body constraint**                | Function body works generically for any `T: Trait`.                                                                         | Every return path in the function body MUST resolve to the **same** concrete type (`[type.impl-trait.return.constraint-body]`).                |
| **Allocation / dispatch**          | Static dispatch (monomorphized).                                                                                            | Unboxed static dispatch; avoids `Box<dyn Trait>` heap allocation and vtable indirection, especially for unnameable closure and iterator types. |

## 3. Return-Position `impl Trait` in Traits (RPITIT) and Precise Capturing (`use<..>`)

- **RPITIT desugaring (`[type.impl-trait.return-in-trait]`)**:
  - Associated functions in traits may use `impl Trait` in return position as syntax for an **anonymous associated type**.
  - The concrete return type in each trait `impl` determines the value of that anonymous associated type.
- **Precise capturing (`[type.impl-trait.generic-capture.precise.use]`)**:
  - A `use<..>` bound explicitly controls which in-scope generic parameters (lifetimes, types, consts) are captured by a return-position `impl Trait` opaque type; only the listed parameters are captured.
  - Inside an associated function in a trait definition, any `use<..>` bound MUST include all generic parameters of the trait, including the implicit `Self` type parameter (`[type.impl-trait.generic-capture.precise.constraint-in-trait]`).

## 4. Placement Limitations (`[type.impl-trait.constraint]`)

Per the Rust Reference, `impl Trait` is restricted to parameter and return types of **non-`extern` functions** (and trait methods). It cannot appear as:

- The type annotation of a `let` binding,
- A struct/enum/union field type, or
- Inside a `type` alias (without nightly TAIT).

## 5. Practical Guidance for Rust APIs in `developing-today/code`

1. **Prefer RPIT for unnameable iterators and closures**: Returning `impl Iterator<Item = ...>` or `impl Fn(...) -> ...` keeps public signatures concise while avoiding `Box<dyn ...>` overhead, provided all control-flow branches yield one concrete type.
2. **Watch turbofish ergonomics on APIT**: Because argument-position `impl Trait` creates an anonymous generic parameter, callers cannot supply explicit type arguments with `::<>`; use named generic parameters when explicit type specification is part of the API contract.
3. **Use `use<..>` to avoid over-capturing lifetimes**: When a method returns an iterator or future that does not borrow `&self` or a specific lifetime parameter, adding a precise `use<..>` bound decouples the returned opaque type from unrelated input lifetimes.

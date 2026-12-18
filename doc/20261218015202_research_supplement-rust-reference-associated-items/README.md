# Research Supplement: Rust Reference -- Associated Items

- **Track / Cells**: Track D (`D430`-`D432`)
- **Batch**: `21513-b325`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [Associated items - The Rust Reference](https://doc.rust-lang.org/reference/items/associated-items.html)

## 1. Taxonomy and Declaration vs. Definition

Associated items are items declared inside traits or defined inside `impl` blocks (inherent or trait implementations), logically bound to an associating type. Rust supports three kinds (`[items.associated.kinds]`):

1. **Associated functions** (including methods taking a `self` receiver)
2. **Associated types** (including Generic Associated Types / GATs)
3. **Associated constants**

Every associated item kind appears in two forms (`[items.associated.decl-def]`):

- **Declarations** (in traits): specify signatures that form the trait contract available on generic type parameters.
- **Definitions** (in `impl` blocks, or as default implementations in traits where permitted): provide the concrete implementation.

## 2. Associated Functions (`[items.associated.fn]`)

- A declaration replaces the function body with `;`.
- A trait implementation's associated function definition **must match** the declaration's generics, parameter list, return type, and `where` clause (`[items.associated.same-signature]`).
- Associated functions without a `self` receiver (such as constructors named `new`) are invoked via path syntax (`Type::new()`).

## 3. Associated Types and GATs (`[items.associated.type]`)

- Associated types act as type aliases bound to a type via a trait implementation.
- **Restrictions (`[items.associated.type.restrictions]`)**: Associated types **cannot** be defined in inherent implementations, nor can they be given a default type in stable traits.
- **Definitions (`[items.associated.type.def-restriction]`)**: Inside a trait `impl`, an associated type definition must supply a concrete `Type` and **cannot** contain trait bounds (bounds belong on the trait declaration).
- **Generic Associated Types (GATs)**: Associated types may include their own generic parameters (lifetime or type parameters) and `where` clauses (`[items.associated.type.generic]`), and can be projected on generic parameters as `Item::Assoc`.

## 4. Associated Constants (`[items.associated.const]`)

- Declared as `const IDENT: Type;` in traits (optionally with a default value, e.g., `const ID: i32 = 1;`, which trait `impl`s may inherit or override).
- **Evaluation Timing (`[items.associated.const.eval]`)**: Associated constant definitions undergo constant evaluation **only when referenced**. Definitions that depend on generic parameters are evaluated **after monomorphization**.

## 5. Engineering Takeaways

1. **Lazy Const Eval Hazard**: Because unreferenced generic associated constants are not evaluated until monomorphization, compile-time assertions inside generic associated constants only fire when the constant is actually referenced.
2. **Trait vs. Impl Placement**: Enforce that associated type bounds appear on the trait declaration and concrete type assignments appear on the `impl` definition, never vice versa.

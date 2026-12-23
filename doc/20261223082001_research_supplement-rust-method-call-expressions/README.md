# The Rust Reference: Method Call Expressions and Candidate Receiver Resolution

- **Batch**: `21513-b587` (`Track D`, cells `D778-D780`)
- **Primary Reference**:
  - The Rust Reference -- Method call expressions (`8.2.10`): `https://doc.rust-lang.org/reference/expressions/method-call-expr.html`

## Scope and Syntax

A method call expression in Rust consists of a **receiver expression**, followed by a single dot (`.`), an expression path segment naming the method (optionally with generic turbofish arguments), and a parenthesized argument list (`receiver.method::<T>(args...)`). Method calls resolve either to an inherent associated method or to an associated method on an in-scope trait, dispatching statically when the concrete receiver type is known or dynamically through a vtable when invoked on a trait object.

## Candidate Receiver Type Construction

The first step of method resolution is constructing an ordered list of **candidate receiver types** from the receiver's type `T`:

1. **Dereference Chain**: Starting from `T`, repeatedly dereference the type (applying built-in dereference and `Deref::deref` steps) to collect `T`, `U1`, `U2`, ... until no further dereference applies.
2. **Unsized Coercion**: If the final type in the dereference chain can undergo an unsized coercion (for example, `[T; N]` to `[T]`), append the unsized target type to the candidate list.
3. **Auto-Reference Augmentation**: For each candidate type `C` in the list, the lookup considers `C` by value, `&C` (shared reference), and `&mut C` (mutable reference) when matching method receiver types (`self`, `&self`, `&mut self`, or arbitrary self types such as `Box<Self>`, `Rc<Self>`, `Pin<&mut Self>`).

## Method Lookup Order and Disambiguation

For each candidate receiver type `C` in order:

| Priority Step | Search Target                             | Notes                                                                                                                     |
| ------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- |
| 1             | Inherent methods on `C`                   | Inherent `impl` methods always shadow trait methods on the same receiver step.                                            |
| 2             | Visible trait methods implemented for `C` | Only traits in scope at the call site are considered; multiple matching traits at the same step cause an ambiguity error. |

If no method matches at `C`, lookup advances to `&C`, then `&mut C`, and only then proceeds to the next dereferenced/unsized candidate in the chain.

## Disambiguating Ambiguous or Shadowed Calls

When an inherent method shadows a trait method, or when two in-scope traits define methods with the same name for the same receiver step, dot-call syntax cannot disambiguate them. Callers instead invoke the method using fully qualified path syntax (`Trait::method(&receiver, ...)` or `<Type as Trait>::method(&receiver, ...)`), bypassing automatic receiver lookup and specifying the exact target implementation.

# Research Supplement: Rust Trait Object Types (`dyn Trait`) and Dyn Compatibility

- **Track / Slice**: Track D (D643-D645)
- **Batch**: `21513-b485` (`offset-producer-seat`)
- **Base Commit**: `0b76babe884f7f9362155acf8bda78329afb481a`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Trait object types_ (`[type.trait-object]`, [doc.rust-lang.org/reference/types/trait-object.html](https://doc.rust-lang.org/reference/types/trait-object.html)) and _Traits -- Dyn compatibility_ (`[items.traits.dyn-compatible]`, [doc.rust-lang.org/beta/reference/items/traits.html](https://doc.rust-lang.org/beta/reference/items/traits.html))

## 1. Semantics and Wide-Pointer Representation

A **trait object type** (`dyn Trait`, optionally combined with auto traits and a lifetime bound such as `dyn Trait + Send + 'static`) is an **unsized (dynamically sized) type** representing an opaque concrete type `T` that implements `Trait`.

Because the size and alignment of `T` are erased at compile time, trait objects are always accessed behind a pointer or smart pointer (`&dyn Trait`, `&mut dyn Trait`, `Box<dyn Trait>`, `Rc<dyn Trait>`, `Arc<dyn Trait>`). Each pointer to a trait object is a **wide pointer** composed of two components:

1. **Data pointer**: points to the concrete value of type `T`.
2. **Virtual method table (`vtable`) pointer**: points to a compiler-generated table containing `T`'s size, alignment, destructor (`drop_in_place`), and function pointers for all dispatchable methods of `Trait`, enabling runtime **dynamic dispatch**.

## 2. Dyn Compatibility Rules (`[items.traits.dyn-compatible]`)

Not every trait can be used as `dyn Trait`. A trait is **dyn-compatible** (historically called "object-safe") only if **all** of its supertraits are dyn-compatible and every associated function satisfies one of two categories:

| Associated Function Category                           | Requirements                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dispatchable** (callable via `dyn Trait`)            | Must have no type parameters (lifetime parameters are permitted); must have a receiver whose type is `&Self`, `&mut Self`, `Box<Self>`, `Rc<Self>`, `Arc<Self>`, or `Pin<P>` where `P` is one of those; must not reference `Self` anywhere outside the receiver type; must not have an opaque return type (such as `async fn` or return-position `impl Trait`); must not carry a `where Self: Sized` bound; and must not be C-variadic (`...`). |
| **Explicitly non-dispatchable** (excluded from vtable) | Must include a `where Self: Sized` bound on the method. Such methods remain callable on concrete `Sized` types `T: Trait` but are omitted from the `vtable` and cannot be invoked through `dyn Trait`.                                                                                                                                                                                                                                          |

## 3. Architectural Tradeoffs in Rust Codebases

1. **Dynamic dispatch vs. monomorphization**: Using `dyn Trait` avoids generic code-size bloat and supports heterogeneous collections (for example, `Vec<Box<dyn Handler>>`), at the cost of indirect calls through the `vtable` and pointer indirection/heap allocation when owned.
2. **Preserving dyn compatibility deliberately**: When designing plugin, transport, or storage traits intended for heterogeneous dispatch, keep generic helpers or `async fn` conveniences behind `where Self: Sized` bounds (or extension traits) so the core trait stays dyn-compatible without leaking `Sized` requirements onto `dyn Trait`.
3. **Explicit lifetime bounds**: Remember that default trait-object lifetime bounds depend on the enclosing pointer type (`Box<dyn Trait>` defaults to `'static`, while `&'a dyn Trait` defaults to `'a`); spelling bounds explicitly clarifies ownership across async or threaded boundaries.

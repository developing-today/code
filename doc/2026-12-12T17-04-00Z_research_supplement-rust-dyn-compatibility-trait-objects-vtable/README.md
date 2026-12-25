# Track D Supplement (D91-D93): Rust Dyn Compatibility, Trait Objects & Fat-Pointer Vtable Layout

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language & Memory/Type Semantics) -- `D91`, `D92`, `D93`
- **Created**: 2026-12-12T17:04:00Z

## 1. Scope & Motivation

Dynamic dispatch in Rust uses trait objects (`&dyn Trait`, `Box<dyn Trait>`)
to erase concrete types behind a uniform interface without monomorphization
code bloat. However, only _dyn-compatible_ traits (formerly called _object
safe_ prior to Rust 1.84.0) can be turned into `dyn Trait`. Understanding the
fat-pointer representation and the exact compiler rules prevents late-stage API
refactors when designing plugin or registry traits.

## 2. Fat-Pointer & Vtable Representation (`D91`)

- **Two-Word Fat Pointer**: A trait object pointer (`&dyn Trait`,
  `&mut dyn Trait`, `Box<dyn Trait>`, `Arc<dyn Trait>`) consists of two machine
  words:
  1. **Data pointer**: points to the concrete value in memory.
  2. **Vtable pointer**: points to a compiler-generated static virtual dispatch
     table containing the concrete type's destructor (`drop_in_place`), size,
     alignment, and function pointers for each dispatchable trait method.
- **Single Principal Trait + Auto Traits**: A trait object may name at most one
  non-auto trait, plus zero or more auto traits such as `Send`, `Sync`, or
  `Unpin` (e.g., `Box<dyn Handler + Send + Sync>`).

## 3. Dyn-Compatibility Rules (Formerly Object Safety) (`D92`)

| Requirement                                                | Why the Compiler Enforces It                                                                           | Disallowed Example                                                                              |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------- |
| **No `Self: Sized` supertrait**                            | `dyn Trait` is unsized (`!Sized`), so `dyn Trait` could not implement `Trait`                          | `trait Foo: Sized`                                                                              |
| **No generic type parameters on dispatchable methods**     | A vtable has a fixed slot per method and cannot store infinitely many monomorphizations                | `fn parse<T>(&self, x: T)`                                                                      |
| **No `Self` by value in args or return (except receiver)** | Caller does not know concrete size or layout of `Self` across the vtable boundary                      | `fn clone_val(&self) -> Self`                                                                   |
| **No `async fn` or return-position `impl Trait` (RPITIT)** | Each concrete implementor returns a distinct opaque future/type whose size is unknown at the call site | `async fn run(&self)` (stabilized in 1.75 for static dispatch, not yet natively dyn-compatible) |
| **No associated constants or unconstrained GATs**          | Vtables do not carry arbitrary constant payloads or generic associated type projections                | `const ID: u32;`                                                                                |

## 4. `where Self: Sized` Opt-Outs & Design Patterns (`D93`)

- **Selective Method Opt-Out**: Individual associated functions, generic
  methods, or GATs (supported since Rust 1.72) can remain on a dyn-compatible
  trait by adding `where Self: Sized`. Those methods are excluded from the
  vtable and callable only on concrete `Sized` types.
- **Erased Helper / `Any` Downcasting**: When dynamic dispatch requires
  cloning or type recovery, pair the trait with a `fn clone_box(&self) -> Box<dyn Trait>`
  helper or expose `std::any::Any` (for `'static + Sized` types) to downcast at
  runtime.
- **Static vs Dynamic Trade-Off**: Prefer generics (`impl Trait`) for hot inner
  loops where inlining matters, enums when the variant set is closed, and
  `dyn Trait` for open extension points or compile-time/binary-size reduction.

## 5. Primary References

- The Rust Reference -- Dyn Compatibility:
  https://doc.rust-lang.org/nightly/reference/items/traits.html#dyn-compatibility
- Corrode Rust Consulting -- Understanding Dyn Compatibility (history through Rust 1.84.0):
  https://corrode.dev/blog/dyn-compatibility/
- Ferrous Systems Rust Training -- Dynamic Dispatch & Trait Objects:
  https://rust-training.ferrous-systems.com/latest/slides/dynamic-dispatch
  code bloat. However, only _dyn-compatible_ traits (formerly called _object
  safe_ prior to Rust 1.84.0) can be turned into `dyn Trait`. Understanding the
  | Requirement | Why the Compiler Enforces It | Disallowed Example |
  | --- | --- | --- |
  | **No `Self: Sized` supertrait** | `dyn Trait` is unsized (`!Sized`), so `dyn Trait` could not implement `Trait` | `trait Foo: Sized` |
  | **No generic type parameters on dispatchable methods** | A vtable has a fixed slot per method and cannot store infinitely many monomorphizations | `fn parse<T>(&self, x: T)` |
  | **No `Self` by value in args or return (except receiver)** | Caller does not know concrete size or layout of `Self` across the vtable boundary | `fn clone_val(&self) -> Self` |
  | **No associated constants or unconstrained GATs** | Vtables do not carry arbitrary constant payloads or generic associated type projections | `const ID: u32;` |

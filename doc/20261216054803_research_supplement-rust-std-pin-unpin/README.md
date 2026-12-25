# Research Supplement: Rust `std::pin::Pin<P>` and `Unpin` (D313-D315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track D (`D313`-`D315`)
- **Batch / Seat**: `21513-b237` (`offset-producer-seat`)
- **Primary Source**:
  - Rust Standard Library Documentation (`std::pin`): https://doc.rust-lang.org/std/pin/index.html

## 1. The Pinning Invariant and the Drop Guarantee

In Rust, values are freely movable by default (`std::mem::swap`, `std::mem::replace`). Self-referential types (such as compiler-generated `async fn` `Future` state machines and intrusive linked lists) require an address-stability guarantee once pointers into their own fields exist.

`Pin<P>` wraps a pointer type `P` (such as `&mut T`, `Box<T>`, or `Rc<T>`) and establishes two core invariants for any `!Unpin` pointee `T`:

1. **Address stability**: Once pinned, the pointee `T` will never be moved out of its memory location and will remain valid at that address until it is dropped.
2. **The Drop guarantee**: The memory storing a pinned value MUST NOT be invalidated, deallocated, or repurposed without first running `T::drop` (until `drop` returns or panics). Without this guarantee, intrusive structures holding pointers to neighboring nodes would be left with dangling pointers if a node's storage were silently reused.

## 2. `Unpin` Auto-Trait Semantics

`Unpin` is a safe auto-trait implemented automatically for almost all types (types whose fields are all `Unpin`). If `T: Unpin`, pinning imposes no address-stability restriction: safe code can obtain `&mut T` from `Pin<&mut T>` and freely move `T`. Types that opt out of `Unpin` (via `PhantomPinned` or compiler-generated async futures) prevent safe code from extracting `&mut T` from `Pin<&mut T>`.

## 3. Structural vs. Non-Structural Pinning Projections

When defining a wrapper `Struct<T>` containing a field `field: T`, library authors must choose for each field whether pinning is **structural** (`Pin<&mut Struct<T>> -> Pin<&mut T>`) or **non-structural** (`Pin<&mut Struct<T>> -> &mut T`) -- never both. Structural pinning requires four strict soundness obligations:

1. **Structural `Unpin`**: `Struct<T>` may implement `Unpin` only if all of its structurally-pinned fields are `Unpin` (never write an unconditional `impl<T> Unpin for Struct<T> {}` while projecting `Pin<&mut T>`).
2. **Pinned destruction**: `Drop::drop(&mut self)` receives `&mut self` even when `Self` was pinned, so `drop` must treat `self` as if it were `Pin<&mut Self>` and must not move out of structurally-pinned fields. Consequently, a structurally-pinned struct MUST NOT be `#[repr(packed)]`.
3. **Structural notice of destruction**: Storage for structurally-pinned fields must not be reused without calling their destructors. For example, `VecDeque<T>` cannot offer structural pinning because a panicking element destructor during `VecDeque::drop` can skip dropping remaining elements.
4. **No conflicting move/mutable-access APIs**: A type offering structural pinning to a field must not also provide `take`-like extraction or interior-mutability backdoors (for instance, a hypothetical `RefCell::get_pin_mut` would be unsound because `into_ref().get_ref().borrow_mut()` could still yield `&mut T` to the same pinned value).

## 4. Spec-Gen Design Implications

1. **Prefer safe projection crates**: Specs for custom Rust `Future` or `Stream` combinators should avoid hand-rolled `unsafe` pin projections in favor of audited proc-macros (such as `pin-project-lite`) or standard `core::pin::pin!` stack pinning.
2. **Audit `Drop` and `Unpin` impls together**: Every `unsafe` call to `Pin::new_unchecked` or `map_unchecked_mut` must document all four structural-pinning obligations in its `// SAFETY:` comment.

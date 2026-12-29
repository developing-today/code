# Research Supplement: Rust `std::mem::MaybeUninit<T>`

- **Batch**: `21513-b235` | **Track**: `D` (`D310`-`D312`)
- **Primary Source**: [Rust std::mem::MaybeUninit Documentation](https://doc.rust-lang.org/std/mem/union.MaybeUninit.html)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. D310 -- Validity Invariants and Uninitialized Memory Representation

In Rust, creating a value of type `T` whose bytes violate `T`'s validity invariant (for example, a null or dangling `&i32`, a `bool` whose byte is not `0` or `1`, or an enum with an invalid discriminant) is **immediate undefined behavior (UB)** -- even if the value is never read -- because the compiler relies on validity invariants for niche optimizations and check elision.

- **Purpose of `MaybeUninit<T>`**: A `#[repr(transparent)]` union wrapper signaling to the compiler that the contained memory may be uninitialized or invalid. It behaves conceptually like `Option<T>` without any runtime tag or automatic drop tracking.
- **Construction**:
  - `MaybeUninit::uninit()` (`const fn`): Creates an uninitialized slot safely for any `T` (including `&i32` or `bool`).
  - `MaybeUninit::new(val)` (`const fn`): Wraps an already-initialized value.
  - `MaybeUninit::zeroed()`: Creates a zero-filled slot; calling `assume_init()` on it is ONLY sound if the all-zero bit pattern is valid for `T` (valid for `(u8, bool)`, immediate UB for `&T`, `NonNull<T>`, or an enum lacking a `0` discriminant).

## 2. D311 -- Safe Initialization, Extraction, and Drop Discipline

- **Writing Without Reading Old Garbage**: Always initialize via `slot.write(val)` (which overwrites the slot without running `Drop` on uninitialized bytes and returns `&mut T`) or `slot.as_mut_ptr().write(val)`. Never create `&mut T` to an uninitialized `MaybeUninit<T>`!
- **Extraction Methods (`unsafe`)**:
  - `assume_init(self) -> T`: Consumes the wrapper and returns `T`; UB if not fully initialized.
  - `assume_init_read(&self) -> T`: Performs a bitwise copy out without moving `self` (caller must ensure non-`Copy` types are not double-dropped).
  - `assume_init_ref(&self) -> &T` / `assume_init_mut(&mut self) -> &mut T`: Borrows initialized contents directly.
- **Manual Drop Responsibility**: Dropping a `MaybeUninit<T>` **NEVER** runs `T::drop`. Overwriting an already-initialized `MaybeUninit<String>` via `write()` leaks the previous `String`, and dropping an initialized `MaybeUninit<T>` without calling `assume_init()` or `unsafe { assume_init_drop() }` leaks owned resources.

## 3. D312 -- Pointer Aliasing and Spec-Gen Invariants

- **Raw Pointer Rules**: `as_ptr(&self) -> *const T` and `as_mut_ptr(&mut self) -> *mut T` obtain pointers without asserting initialization, making them safe to pass to FFI out-parameters. Writing through `as_ptr()` (non-transitively) is UB except inside `UnsafeCell<T>`.
- **Partial-Init Panic Safety**: When initializing an array `[MaybeUninit<T>; N]` element-by-element in a loop, if element `k` panics, elements `0..k` must be dropped by a drop guard to avoid leaks (while never dropping `k..N`, which would be UB).
- **Spec-Gen Invariants**: Any unsafe Rust audit or code generator using `MaybeUninit<T>` MUST verify: (1) zero `&T`/`&mut T` references formed before full initialization, (2) `zeroed()` paired with `assume_init()` strictly restricted to zero-valid types, (3) explicit drop guards for partial array/struct initialization, and (4) `assume_init_drop()` or `assume_init()` called on every initialized slot to prevent leaks without double-drops.

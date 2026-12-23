# Track D Supplement (D70-D72): Rust MaybeUninit<T> -- Validity Invariants, Initialization & Drop Rules

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust, Systems Programming, Concurrency & Memory Models) -- `D70`, `D71`, `D72`
- **Created**: 2026-12-12T09:11:00Z

## 1. Scope & Motivation

In Rust, the compiler assumes every value of type `T` satisfies `T`'s validity
invariant at all times -- even inside `unsafe` blocks and even if the value is
never read. Creating an uninitialized `bool`, `&T`, `NonZeroUsize`, or even an
uninitialized `i32` via `mem::uninitialized()` or premature `assume_init()` is
instantaneous undefined behavior (UB). `std::mem::MaybeUninit<T>` is the
sound primitive for out-parameters, FFI buffers, and incremental array/struct
initialization without paying zero-fill or `Option<T>` tag overhead.

## 2. Core Operations & Validity Rules (`D70`)

| API / Concept               | Semantics                                                             | Soundness Rule                                                                                                                                                              |
| --------------------------- | --------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`MaybeUninit::uninit()`** | Allocates storage that may hold uninitialized bytes                   | Safe to create for any `T` (including `&T`, `bool`, enums); compiler makes no validity assumptions on the payload                                                           |
| **`MaybeUninit::zeroed()`** | Allocates all-zero bytes                                              | Calling `assume_init()` is ONLY sound if the all-zero bit pattern is valid for `T` (valid for `(u8, bool)`, UB for `&T`, `NonNull<T>`, or enums without a `0` discriminant) |
| **`x.write(val)`**          | Writes `val` without dropping the prior contents and returns `&mut T` | Safe; prevents the classic `*ptr = val` bug that tries to `drop` uninitialized garbage                                                                                      |
| **`x.assume_init()`**       | Extracts `T` from `MaybeUninit<T>`                                    | `unsafe`: caller MUST guarantee all non-padding bytes of `T` are initialized to a valid representation                                                                      |
| **Drop semantics**          | Dropping a `MaybeUninit<T>` NEVER runs `T::drop`                      | Prevents dropping uninitialized memory, but means initialized slots leak unless `assume_init()` or `assume_init_drop()` is called                                           |

Primary references:

- Rust Standard Library -- `std::mem::MaybeUninit` Documentation: https://doc.rust-lang.org/std/mem/union.MaybeUninit.html

## 3. Common `MaybeUninit` Pitfalls (`D71`)

- **Uninitialized Integers Are Still UB**: Uninitialized memory does not have a
  fixed bit pattern; materializing an uninitialized `i32` (even without reading
  it) via `MaybeUninit::<i32>::uninit().assume_init()` is UB.
- **Creating `&mut T` Before Initialization**: Calling `assume_init_mut()` to
  write fields into an uninitialized struct is UB; write fields through raw
  pointers (`core::ptr::addr_of_mut!` / `&raw mut` + `ptr::write`) instead.
- **Panic-Safety Leaks in Partial Array Initialization**: If initializing an
  array `[MaybeUninit<T>; N]` panics midway at index `k`, elements `0..k` will
  NOT be dropped automatically unless guarded by a drop-guard tracking the
  initialized prefix.

## 4. Unsafe-Memory Guidelines for ID (`D72`)

1. **Ban `mem::uninitialized()` and Restrict `mem::zeroed()` to Plain C-ABI
   Pods**: Use `MaybeUninit<T>` with `.write(...)` or raw-pointer field writes
   and validate all unsafe initialization routines under Miri.
2. **Use Safe High-Level Builders First**: Prefer `std::array::from_fn`,
   `Vec::with_capacity` + `push`, or `Box::write` before dropping down to manual
   `MaybeUninit` loops.
3. **Track Initialized Prefixes with a Drop Guard**: Whenever filling a
   `[MaybeUninit<T>; N]` where `T: Drop` and construction can panic, pair the
   loop with a small drop guard that calls `assume_init_drop()` on `0..initialized`.

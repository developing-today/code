# Track D Supplement (D85-D87): Rust Drop Order, ManuallyDrop<T> & Unwinding Safety

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track D (Rust Language, Memory Safety & Systems Internals) -- `D85`, `D86`, `D87`
- **Created**: 2026-12-12T14:48:00Z

## 1. Scope & Motivation

Rust guarantees deterministic, well-defined destruction order without a garbage
collector, enabling RAII resource management for file descriptors, locks, and
FFI handles. However, when a type wraps raw pointers, FFI handles, or arena-
backed fields with ordering dependencies, developers often reach for
`std::mem::ManuallyDrop<T>` or `unsafe` `Drop` implementations prematurely.
Understanding Rust's guaranteed drop order and the exact soundness hazards of
`ManuallyDrop<T>` prevents double-frees, use-after-drop UB, and panic-unwinding
leaks.

## 2. Guaranteed Drop Order vs. `ManuallyDrop<T>` (`D85`)

| Construct                      | Guaranteed Rust Drop Order                                                                                           | Design Guidance                                                                                                          |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| **Local variables in a block** | Reverse order of declaration (LIFO)                                                                                  | Later locals can safely borrow from earlier locals in the same scope                                                     |
| **Struct & tuple fields**      | **Declaration order** (top to bottom), _after_ the struct's own `Drop::drop(&mut self)` body runs                    | Place dependent child handles _before_ their parent context field so children drop first without `unsafe`                |
| **Arrays & slices**            | Element index `0` to `len - 1`                                                                                       | Predictable forward destruction                                                                                          |
| **`ManuallyDrop<T>`**          | Compiler never calls `T`'s destructor automatically; zero-cost wrapper with identical layout and bit validity to `T` | Use only when explicit `unsafe` ownership transfer (`ManuallyDrop::take` / `drop`) or union storage is strictly required |

Key rule from `std::mem::ManuallyDrop`:

- Prefer **reordering struct fields** over `ManuallyDrop<T>` whenever you only
  need field A to drop before field B. Reordering requires zero `unsafe` code
  and remains sound even if a field destructor panics during unwinding.

## 3. Soundness Hazards of `ManuallyDrop<T>` (`D86`)

- **Same Bit-Validity Assumptions as `T`**: `ManuallyDrop<T>` does **not** relax
  validity invariants. Initializing `ManuallyDrop<&mut T>` with `mem::zeroed()`
  is immediate Undefined Behavior; use `MaybeUninit<T>` for uninitialized
  memory.
- **Safe Access After Manual Drop**: Because `Deref` and `DerefMut` on
  `ManuallyDrop<T>` are **safe**, exposing a `ManuallyDrop<T>` whose inner value
  has already been dropped via `ManuallyDrop::drop` (outside `Drop::drop`) lets
  safe callers read dangling/dropped memory.
- **Derived Trait Trap**: If a public struct or enum stores a `ManuallyDrop<T>`
  (outside a `union`) and any safe method can drop it before the enclosing
  type's `Drop` runs, deriving `Debug`, `Clone`, `PartialEq`, `PartialOrd`,
  `Ord`, or `Hash` can be **unsound** because those derived impls dereference
  the field.
- **Double-Drop on Unwinding**: If `Drop::drop` manually drops field 1 via
  `ManuallyDrop::drop` and then panics before dropping field 2, field 2 leaks;
  conversely, dropping a `ManuallyDrop` outside `Drop` without tracking state
  causes a double-drop when `Drop` runs during unwinding.

## 4. Leak Safety & `mem::forget` Invariant (`D87`)

- **Destructors Are Not Guaranteed to Run in Safe Rust**: Safe code can always
  prevent `Drop` via `std::mem::forget`, `ManuallyDrop::new`, or `Rc`/`Arc`
  reference cycles.
- **Never Rely on `Drop` for Memory Soundness**: Any `unsafe` abstraction (such
  as scoped threads or `Vec::drain`) must remain memory-safe even if its guard
  object is leaked via `mem::forget` (e.g., pre-truncating length before
  yielding elements or using closure-scoped APIs like `std::thread::scope`).

## 5. Primary References

- Rust Standard Library -- `std::mem::ManuallyDrop` (drop order & safety hazards):
  https://doc.rust-lang.org/beta/std/mem/struct.ManuallyDrop.html
- Rust Core Source -- `core/mem/manually_drop.rs`:
  https://doc.rust-lang.org/src/core/mem/manually_drop.rs.html
  | Construct | Guaranteed Rust Drop Order | Design Guidance |
  | --- | --- | --- |
  | **Local variables in a block** | Reverse order of declaration (LIFO) | Later locals can safely borrow from earlier locals in the same scope |
  | **Struct & tuple fields** | **Declaration order** (top to bottom), _after_ the struct's own `Drop::drop(&mut self)` body runs | Place dependent child handles _before_ their parent context field so children drop first without `unsafe` |
  | **Arrays & slices** | Element index `0` to `len - 1` | Predictable forward destruction |
  | **`ManuallyDrop<T>`** | Compiler never calls `T`'s destructor automatically; zero-cost wrapper with identical layout and bit validity to `T` | Use only when explicit `unsafe` ownership transfer (`ManuallyDrop::take` / `drop`) or union storage is strictly required |

# Rust Reference: Behavior Considered Undefined

Refs #21513, #18437, #20785

## Primary Source

- [The Rust Reference: Behavior Considered Undefined](https://doc.rust-lang.org/reference/behavior-considered-undefined.html)

## Whole-Program Scope & Non-Exhaustive Status

- **Whole-program impact**: Undefined behavior (UB) affects the entire program, including across FFI boundaries. Calling a C function that triggers C UB invalidates the surrounding Rust execution, and UB in Rust can corrupt code executed across FFI calls.
- **Non-exhaustive list**: Rust does not yet have a complete formal memory model for `unsafe` code; the Reference list may grow or shrink, and some currently undefined behaviors may become defined in future Rust versions.

## Memory, Alignment & Allocation Bounds

- **Allocation size bound**: The dynamic size of any Rust value (`size_of_val`) must never exceed `isize::MAX`, because no single allocation may exceed `isize::MAX` bytes.
- **Zero-sized accesses**: If the accessed size is `0`, the pointer is trivially never dangling (even if null).
- **Dangling / misaligned access**: Loading from or storing to a place based on a dangling or misaligned pointer is UB. However, merely taking a raw pointer via `&raw const` or `&raw mut` on a misaligned place is allowed without triggering UB.

## Pointer Aliasing Rules (`&T`, `&mut T`, `UnsafeCell`)

While Rust's exact aliasing model is still being finalized, the core principles are:

- `&T` must point to memory that is not mutated while the reference is live, except for bytes inside an `UnsafeCell<U>`.
- `&mut T` must point to memory that is neither read nor written by any pointer not derived from that reference, and no other reference may point to it while live (no exceptions).
- A reference or `Box` is live whenever passed to or returned from a function; a reference (unlike `Box`) remains live for at least the duration of that function call (except inside `UnsafeCell<U>`).
- Any write of more than `0` bytes overlapping relevant bytes counts as a mutation, even if it writes the exact same byte values.

## Calling Conventions, Target Features & Value Validity

- **ABI & unwinding**: Calling a function with the wrong ABI, or unwinding across a stack frame that forbids unwinding (e.g., calling a `"C-unwind"` function imported or transmuted as `"C"`), is UB.
- **Target features**: Executing instructions compiled with platform `target_feature` flags unsupported by the current CPU is UB unless the platform explicitly documents it as safe.
- **Immediate validity UB**: Producing an invalid value (assigning, reading, passing, or returning it) is immediate UB:
  - `bool` must be `0` (`false`) or `1` (`true`).
  - `char` must not be a UTF-16 surrogate (`0xD800..=0xDFFF`) and must be `<= char::MAX`.
  - `!` (the never type) must never exist.
  - Integers (`i*`/`u*`), floats (`f*`), and raw pointers must be initialized (never obtained from uninitialized memory).

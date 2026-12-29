# Track D Research Supplement: Rust `std::panic::AssertUnwindSafe` and Unwind Safety

- **Cells**: `D271`, `D272`, `D273`
- **Batch**: `21513-b206` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. `UnwindSafe` and `RefUnwindSafe` Auto-Traits (D271)

In Rust's standard library (`std::panic`), `UnwindSafe` and `RefUnwindSafe` are safe auto-traits (structurally composed like `Send` and `Sync`) that act as an advisory "speed bump" on `std::panic::catch_unwind<F: FnOnce() -> R + UnwindSafe, R>(f: F)`:

- **Why `&mut T` and `&RefCell<T>` Opt Out**: Any mutable state shared across a `catch_unwind` boundary -- notably `&mut T` (not `UnwindSafe`) and `UnsafeCell<T>` (not `RefUnwindSafe`, propagating to `&RefCell<T>`, `&Cell<T>`) -- could be left in a logically inconsistent intermediate state if a panic unwinds mid-mutation and the caller later observes that state.
- **Why `&Mutex<T>` Is `UnwindSafe`**: `std::sync::Mutex<T>` implements poisoning on panic, providing its own explicit check before callers can inspect potentially broken invariants.

## 2. Logical Invariants vs. Memory Safety (D272)

- **Safe, Not `unsafe`**: Neither `UnwindSafe` nor `AssertUnwindSafe<T>` is `unsafe`. In safe Rust, unwinding cannot introduce memory unsafety or uninitialized memory; broken unwind safety can only cause **logical** invariant violations.
- **Soundness Rule for `unsafe` Code**: Library authors writing `unsafe` abstractions MUST remain memory-safe even when panics unwind and callers observe the type afterward (e.g., via `AssertUnwindSafe` or unpoisoning a `Mutex`), and MUST NOT rely on `UnwindSafe` for memory soundness.
- **Abort Panics**: `catch_unwind` only intercepts unwinding panics; binaries compiled with `panic = "abort"` or double-panicking during drop will still abort the process.

## 3. Using `AssertUnwindSafe<T>` Correctly (D273)

`pub struct AssertUnwindSafe<T>(pub T)` (implementing `Deref`, `DerefMut`, `FnOnce`, and `UnwindSafe` unconditionally) lets callers explicitly acknowledge that captured mutable state is handled safely across `catch_unwind`:

- **Discard-on-`Err` Pattern**: If `catch_unwind(AssertUnwindSafe(|| ...))` returns `Err(_)`, either discard/reset the mutated state or ensure every mutation step maintains valid logical invariants before any fallible/panicking call.
- **Granular Wrapping**: Wrap only the specific captured reference or closure rather than broadly suppressing invariants across large stateful subsystems.

## Sources

- Rust Standard Library Documentation, _`std::panic::AssertUnwindSafe`_: https://doc.rust-lang.org/std/panic/struct.AssertUnwindSafe.html
- Rust Standard Library Documentation, _`std::panic::UnwindSafe`_: https://doc.rust-lang.org/std/panic/trait.UnwindSafe.html
- Rust Standard Library Documentation, _`std::panic::RefUnwindSafe`_: https://doc.rust-lang.org/std/panic/trait.RefUnwindSafe.html
- Rust Standard Library Documentation, _`std::panic::AssertUnwindSafe`_: https://doc.rust-lang.org/std/panic/struct.AssertUnwindSafe.html
- Rust Standard Library Documentation, _`std::panic::UnwindSafe`_: https://doc.rust-lang.org/std/panic/trait.UnwindSafe.html
- Rust Standard Library Documentation, _`std::panic::RefUnwindSafe`_: https://doc.rust-lang.org/std/panic/trait.RefUnwindSafe.html

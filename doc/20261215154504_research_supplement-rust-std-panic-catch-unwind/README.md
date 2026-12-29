# Rust `std::panic::catch_unwind`: Unwind Boundaries, `UnwindSafe`, and FFI Semantics

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b212` / Track D (`D280`-`D282`)
- **Primary References**:
  - Rust Standard Library Documentation: `std::panic::catch_unwind` (`https://doc.rust-lang.org/std/panic/fn.catch_unwind.html`).
  - Rust Standard Library Module: `std::panic` (`https://doc.rust-lang.org/std/panic/index.html`).

## 1. Signature and Core Semantics

Stabilized in Rust `1.9.0`, `std::panic::catch_unwind` executes a closure and intercepts an unwinding panic before it propagates past the call boundary:

```rust
pub fn catch_unwind<F: FnOnce() -> R + UnwindSafe, R>(f: F) -> Result<R>
```

- Returns `Ok(R)` if `f` completes without panicking.
- Returns `Err(Box<dyn Any + Send>)` containing the opaque panic payload if `f` triggers an unwinding panic.
- Intended for isolation boundaries (thread pools, plugin/FFI boundaries, test harnesses), **not** as a general-purpose replacement for `Result<T, E>` error handling.

## 2. `UnwindSafe` and `AssertUnwindSafe`

- **Exception-Safety Guard**: The `UnwindSafe` auto-trait prevents closures from capturing mutable references (`&mut T`) or interior-mutability types (`RefCell`, `Cell`) whose invariants could be left half-updated if a panic interrupts a multi-step mutation.
- **Explicit Opt-Out**: When the caller guarantees that captured state remains valid or will be discarded after an unwind, wrapping the closure or reference in `std::panic::AssertUnwindSafe` satisfies the trait bound.

## 3. Critical Operational Caveats

1. **`panic=abort` Is Not Catchable**: `catch_unwind` ONLY catches unwinding panics. If a binary is compiled with `-C panic=abort` (or encounters a double panic / aborting panic), the process terminates immediately and `catch_unwind` never returns.
2. **Payload Drop Safety**: Dropping the returned `Err(Box<dyn Any + Send>)` payload runs its `Drop` implementation outside the `catch_unwind` frame; if the payload's `Drop` itself panics, that panic will escape unless handled separately.
3. **FFI Boundaries (`extern "C"`)**: Unwinding across a non-unwinding `extern "C" fn` ABI boundary automatically converts the unwind into a process abort; libraries exposing C APIs that wish to return error codes instead of aborting must wrap Rust entry points in `catch_unwind`.
4. **Re-Throwing Without Re-Hooking**: `std::panic::resume_unwind(payload)` resumes unwinding with a captured payload **without** invoking the global panic hook a second time.

## 4. Spec-Gen and Verification Implications

- Specifications that rely on `catch_unwind` for worker isolation must explicitly document the required cargo profile (`panic = "unwind"`), avoid assuming panics are catchable under `panic = "abort"`, and pair any `AssertUnwindSafe` usage with a state-reset or poison-flag invariant.

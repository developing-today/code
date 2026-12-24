# Rust Reference: The `#[panic_handler]` Attribute

- **Track / Cells**: Track D (`D790-D792`)
- **Batch**: `21513-b596` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [The Rust Reference -- The panic_handler attribute](https://doc.rust-lang.org/reference/runtime.html#the-panic_handler-attribute)

## 1. Purpose and Scope

In Rust, panicking is the language-level mechanism for handling unrecoverable runtime errors (such as out-of-bounds slice indexing, failed `unwrap()`, or explicit `panic!()`). When a crate links against `std`, the standard library supplies the default panic handler. In `#![no_std]` environments (kernels, firmware, embedded microcontrollers, WebAssembly minimal runtimes, and custom OS targets), no default handler exists; the dependency graph must provide exactly one function annotated with `#[panic_handler]`.

## 2. Required Function Signature and Constraints

The Rust Reference specifies strict syntactic and type constraints on any `#[panic_handler]` item:

```rust
use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}
```

Key requirements:

1. **Exact signature**: The function must take a single parameter of type `&core::panic::PanicInfo` (or `&PanicInfo<'_>`) and return the never type `!` (diverging -- it must never return to the caller).
2. **Non-generic free function**: It cannot be a method, closure, `async fn`, or generic function (no type or const parameters).
3. **Single-definition linkage rule**: Every final binary, `dylib`, `cdylib`, or `staticlib` artifact must link **exactly one** `#[panic_handler]` across its entire crate dependency graph. Zero handlers yields a missing-panic-handler error; two handlers (for example, linking both `std` and a `#![no_std]` crate that defines its own `#[panic_handler]`) yields a duplicate `#[panic_handler]` error.
4. **Library hygiene**: Reusable `#![no_std]` library crates must **not** define a `#[panic_handler]` (except optionally behind a dedicated binary/example target or `cfg(not(test))` binary gate) so downstream consumers remain free to choose their own panic strategy (`panic-halt`, `panic-abort`, `panic-probe`, or `std`).

## 3. Interaction with `PanicInfo` and Panic Strategies

- **`core::panic::PanicInfo`**: Exposes `.location()` (file, line, column when `panic_immediate_abort` is not active and location tracking is enabled) and `.message()` (formatted `PanicMessage` payload) for serial logging, semihosting, or crash-dump ring buffers.
- **`-C panic=abort` vs. `-C panic=unwind`**:
  - Under `panic=abort`, a panic invokes the `#[panic_handler]` directly, which typically logs diagnostics and halts, resets, or executes an illegal/trap instruction (`core::intrinsics::abort` / hardware breakpoint).
  - Under `panic=unwind`, `std` uses its own unwinding runtime (`panic_unwind`) to walk the stack and run destructors (`Drop`); custom `#![no_std]` panic handlers almost always pair with `panic = "abort"` in `Cargo.toml` profiles because stack unwinding requires target-specific DWARF/SEH unwinder support.
- **`cargo test` interaction**: Running host unit tests on a `#![no_std]` crate links `std`'s test harness, which already supplies a `#[panic_handler]`; guarding custom handlers with `#[cfg(not(test))]` prevents duplicate-handler link errors during host testing.

## 4. Verification Notes (Integrator Side)

- Confirm Markdown renders cleanly and the primary Rust Reference URL resolves (`https://doc.rust-lang.org/reference/runtime.html#the-panic_handler-attribute`).
- Confirm `git apply --check` and `sha256sum -c SHA256SUMS` pass cleanly on the target commit.

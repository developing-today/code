# Research Supplement: Rust Reference -- The `no_main` Crate-Level Attribute

- **Track / Cells**: Track D (`D799-D801`)
- **Batch**: `21513-b604` (`offset-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - The Rust Reference, _Crates and source files_ (`[crate.no_main]`, `[crate.main.executable]`, `[crate.main.restriction]`): https://doc.rust-lang.org/reference/crates-and-source-files.html

## 1. Purpose and Entry-Point Semantics

In standard Rust binary compilation, a crate containing a `main` function can be compiled into an executable binary (`[crate.main.executable]`). When present, a standard `main` function must take no arguments, must not declare any trait or lifetime bounds, must not have any `where` clauses, and must have a return type implementing the `Termination` trait (`[crate.main.restriction]`). The compiler emits the platform `main` entry-point symbol that initializes the Rust runtime and invokes the crate's `main` function.

Applying the crate-level `#![no_main]` inner attribute (`[crate.no_main]`) disables emission of that `main` entry-point symbol for an executable binary.

## 2. Syntax and Scope

- **Position**: Crate level only (written as an inner attribute `#![no_main]` at the crate root).
- **Syntax**: Word-style attribute (`#![no_main]`) taking no arguments.
- **Interaction with `fn main`**: When `#![no_main]` is active, the compiler does not require a `fn main()` item in the crate root and does not emit the standard `main` shim symbol.

## 3. Primary Use Cases and Linking Behavior

The Rust Reference notes that `#![no_main]` is useful when another linked object defines the `main` symbol (`[crate.no_main]`). Typical engineering patterns include:

1. **Foreign or C-driven startup**: Linking a Rust executable or static object alongside a C/C++ or assembly object that supplies `main` (or platform-specific entry points such as `WinMain` or `DllMain`), while Rust exports `#[no_mangle] pub extern "C"` symbols.
2. **Embedded, OS kernel, and bare-metal targets**: Environments using custom startup vectors (e.g., reset handlers, UEFI entry points, or bootloader stubs) where no hosted C runtime invokes `main`.
3. **Custom runtime / freestanding binaries**: Binaries compiled with `#![no_std]` and `#![no_main]` that define their own low-level entry symbol (such as `_start`) and panic handler.

## 4. Operational and Safety Considerations for Spec-Gen and Toolchain Audits

- **Uncaught foreign unwinding**: In mixed-language binaries where a foreign object owns `main`, uncaught unwinding across FFI boundaries can trigger an abort in which `Drop` calls are not guaranteed to execute and diagnostics may be less informative than a native Rust panic.
- **Link-time verification**: Because `#![no_main]` suppresses the compiler-generated `main` symbol, linking an executable without an alternative entry symbol (or custom linker script entry point) fails at link time with an undefined reference to `main` (or the target's configured entry symbol).
- **Spec-to-code distinction**: `#![no_main]` is orthogonal to `#![no_std]`; a crate can use `#![no_main]` while still linking `std` (e.g., when a C harness supplies `main` and calls into Rust), or combine both `#![no_std]` and `#![no_main]` for freestanding targets.

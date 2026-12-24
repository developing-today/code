# Rust Reference: Inline Assembly (asm!, global_asm!, clobber_abi, and AsmOptions)

- **Track / Cells**: Track D (`D421`-`D423`)
- **Batch**: `21513-b318` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://doc.rust-lang.org/reference/inline-assembly.html>
- **Companion Source**: <https://doc.rust-lang.org/core/arch/macro.asm.html>

## 1. `asm!` and `global_asm!` Structure

The Rust Reference defines inline assembly via `core::arch::asm!` (inside an `unsafe` block) and module-level assembly via `core::arch::global_asm!`:

- **Template strings**: One or more string literals formatted with `{}` placeholders referencing positional or named operands (concatenated with newlines).
- **Operand directions**: Inputs (`in`), outputs (`out`, `lateout`), read-modify-write (`inout`, `inlateout`), compile-time constants (`const`), and symbol references (`sym`), each bound to either an explicit register (`"rax"`) or a register class (`reg`, `xmm_reg`, etc.).
- **`clobber_abi(...)`**: Declares that the assembly invokes a function following one or more calling conventions (for example, `clobber_abi("C")` or `clobber_abi("sysv64")`), causing the compiler to mark all caller-saved registers of those ABIs as clobbered. When `clobber_abi` is used, all outputs must specify explicit registers.

## 2. `options(...)` Safety and Optimizer Contracts

`AsmOption` flags inside `options(...)` communicate invariants to LLVM; violating any declared option is Undefined Behavior:

1. **`pure`**: The assembly has no side effects and its outputs depend solely on its direct inputs (and memory if `nomem` is not set), allowing the compiler to deduplicate or eliminate unused invocations. Requires `nomem` or `readonly`.
2. **`nomem`**: The assembly does not read from or write to any memory accessible from Rust.
3. **`readonly`**: The assembly does not write to any memory accessible from Rust (reads are permitted).
4. **`preserves_flags`**: The assembly does not modify architecture status flags (such as `EFLAGS` on x86 or `NZCV` on AArch64).
5. **`noreturn`**: The assembly never falls through to the following Rust instruction; the `asm!` expression has type `!` (never) and cannot have output operands.
6. **`nostack`**: The assembly does not push data onto the stack or write to the stack red zone.
7. **`att_syntax`**: Switches x86/x86-64 template parsing from default Intel syntax to AT&T syntax.
8. **`raw`**: Treats the template string literally without `{}` format-string interpolation (no operands allowed).

## 3. Register Allocation and Early/Late Clobbers

- **`out` vs. `lateout`**: By default, `out` operands are treated as early-clobbered (allocated to a different register than any `in` operand) so writing an output before reading all inputs cannot corrupt an input. `lateout` permits sharing a register with an `in` operand only when the assembly guarantees all inputs are read before the output is written.
- **Reserved registers**: Stack pointer, frame pointer (when enabled), and LLVM-reserved base registers cannot be clobbered or used as arbitrary inputs/outputs without restoring them before exiting the `asm!` block.

## 4. Relevance to Spec-Gen and Unsafe Audit Rules

Static analyzers and unsafe-code verification specs for `asm!` blocks should check:

- `pure` requires either `nomem` or `readonly`; `noreturn` forbids output operands; `raw` forbids operands; `clobber_abi` requires explicit output registers.
- Flag-clobbering instructions (arithmetic, `cmp`, `syscall`) must never be paired with `preserves_flags`.
- Stack-mutating instructions (`push`, `call`) must never be paired with `nostack`.

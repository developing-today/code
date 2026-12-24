# Rust Unstable Book: -Z retpoline (Indirect Branch Mitigation)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b567` (`code-producer-seat`)
- **Cells**: `I751`, `I752`, `I753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

The unstable `rustc` compiler flag **`-Z retpoline`** (default: disabled) instructs the compiler backend to enable the `retpoline-indirect-branches` and `retpoline-indirect-calls` target features, replacing vulnerable indirect jump and call sequences with return-trampoline ("retpoline") sequences to mitigate Spectre Variant 2 (branch target injection) speculative execution attacks.

## Mechanics & Related Flags

- **Enabled Target Features**: Passing `-Z retpoline` enables both `retpoline-indirect-branches` and `retpoline-indirect-calls` in LLVM code generation so dynamic dispatch (trait object vtables, function pointers, and jump tables) avoids speculative indirect branch prediction on affected CPUs.
- **Companion External Thunk Flag**: In the Rust Unstable Book, `-Z retpoline` sits alongside `-Z retpoline-external-thunk`, which allows kernels and low-level runtimes (such as Linux kernel Rust modules) to call externally supplied retpoline thunks rather than emitting inline thunks per compilation unit.
- **Stability Status**: As noted in the Rust Unstable Book, `-Z retpoline` has no dedicated stabilization tracking issue and remains an unstable nightly `-Z` codegen option primarily used in security-sensitive, kernel, or hypervisor builds.

## Operational Considerations

- **Performance Trade-Off**: Retpoline sequences intentionally defeat indirect branch prediction and therefore introduce measurable overhead on indirect-call-heavy workloads; modern CPUs with hardware mitigations (such as Enhanced IBRS) may prefer hardware-assisted defenses depending on deployment threat model.
- **Full-Dependency Coverage**: Enabling `-Z retpoline` only mitigates indirect branches in crates compiled with the flag (including `core`/`std` when rebuilt via `-Z build-std` or matching target specs).

## Primary Sources

- [The Rust Unstable Book: -Z retpoline](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/retpoline.html)

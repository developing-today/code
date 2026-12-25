# Research Supplement: rustc `-Z sanitizer-kcfi-arity`

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track I (`I694-I696`)
- **Batch**: `21513-b524` (`code-producer-seat`)
- **Canonical Sources**:
  - Rust Unstable Book (`-Z sanitizer-kcfi-arity`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer-kcfi-arity.html
  - Rust Unstable Book (Sanitizer Support -- KCFI): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/sanitizer.html

## Overview

The unstable `rustc` flag `-Z sanitizer-kcfi-arity` enables **arity encoding** in LLVM Kernel Control Flow Integrity (`-Z sanitizer=kcfi`) function preambles. Alongside the standard 32-bit KCFI type hash embedded before indirectly callable functions, enabling KCFI arity emits function parameter-count metadata (used by Linux kernel FineIBT / KCFI-arity hardening on x86_64) so runtime exception handlers or hardware-assisted indirect-branch checks can enforce both type-hash and argument-count invariants.

## Codegen and Kernel Integration Mechanics

1. **KCFI Preamble Extension**: Under `-Z sanitizer=kcfi`, LLVM places a 32-bit type identifier immediately preceding each address-taken function entry point so callers can verify the callee's hash before executing an indirect call.
2. **Arity Indicator Emission**: Adding `-Z sanitizer-kcfi-arity` sets LLVM's `kcfi-arity` module flag (mirroring Clang's `-fsanitize-kcfi-arity`), instructing the backend to record the register-argument arity of each address-taken function in the KCFI preamble/metadata.
3. **Linux Kernel FineIBT Hardening**: On x86_64 systems combining Intel CET Indirect Branch Tracking (IBT) with FineIBT, arity metadata enables tighter mitigations against speculative or confused-deputy indirect call gadgets where unused argument registers could otherwise be abused.

## Operational Constraints

- **Dependency on KCFI**: `-Z sanitizer-kcfi-arity` requires `-Z sanitizer=kcfi` and is supported on targets whose LLVM backend implements KCFI arity emission (primarily `x86_64` Linux kernel targets).
- **Toolchain Parity**: As with `-Z sanitizer-cfi-normalize-integers`, mixed Rust/C kernel builds must pass matching KCFI and arity flags to both `rustc` and Clang across all compilation units.

# Research Supplement: `rustc -Z cf-protection` Unstable Compiler Flag

- **Track / Cells**: Track I (`I541-I543`)
- **Batch**: `21513-b409` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [The Rust Unstable Book: `cf-protection`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/cf-protection.html)

## Overview

The unstable `-Z cf-protection` compiler flag instructs `rustc` to emit Intel Control-Flow Enforcement Technology (CET) instrumentation on supported x86/x86_64 targets. CET hardens compiled binaries against control-flow hijacking attacks such as Return-Oriented Programming (ROP) and Jump/Call-Oriented Programming (JOP/COP).

## Supported Modes

- **`none`** (default): Disables CET instrumentation completely.
- **`branch`**: Enables Indirect Branch Tracking (IBT), emitting landing-pad markers at valid indirect branch targets so hardware can fault on unintended indirect jumps or calls.
- **`return`**: Enables Shadow Stack (SHSTK) support so return addresses are validated against a hardware-protected shadow stack.
- **`full`**: Enables both Indirect Branch Tracking (`branch`) and Shadow Stack (`return`).

## Specification and Toolchain Takeaways

1. **Whole-Binary Consistency**: Hardware CET enforcement on Linux/ELF requires compatible markings across linked object files, C/C++ FFI dependencies, and runtime libraries; mixing unprotected objects can disable enforcement at load time.
2. **Architecture Specificity**: `-Z cf-protection` targets Intel CET on x86/x86_64 and complements AArch64 `-Z branch-protection` (PAC/BTI) in cross-platform hardening matrices.
3. **Unstable Flag Hygiene**: Because `-Z` flags are nightly-only and subject to change, build specifications should isolate `-Z cf-protection` behind explicit hardening profiles and record exact toolchain versions.

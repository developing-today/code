# Research Supplement: rustc -Z ehcont-guard (Windows EH Continuation Guard)

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track I (`I688-I690`)
- **Batch**: `21513-b520` (`code-producer-seat`)
- **Canonical Sources**:
  - Rust Unstable Book (`-Z ehcont-guard`): https://doc.rust-lang.org/beta/unstable-book/compiler-flags/ehcont-guard.html
  - Microsoft Learn (EH Continuation Metadata / `/guard:ehcont`): https://learn.microsoft.com/en-us/cpp/build/reference/guard-enable-eh-continuation-metadata

## Overview

The unstable `rustc` flag `-Z ehcont-guard` enables Windows Exception Handling Continuation (EHCont) Guard metadata generation for MSVC targets (`x86_64-pc-windows-msvc` and `aarch64-pc-windows-msvc`). EHCont Guard hardens structured exception handling (SEH) and C++ / Rust unwinding against control-flow hijacking by recording a linker-emitted table of valid exception-handling continuation targets inside the PE Load Configuration directory (`GuardEHContinuationTable` and `GuardEHContinuationCount`).

## Compiler and Linker Mechanics

1. **Codegen Metadata Emission**: Passing `-Z ehcont-guard` instructs LLVM to emit `.gehcont` section entries identifying every legitimate instruction address to which `RtlUnwindEx` or the Windows exception dispatcher may transfer control during stack unwinding.
2. **Linker Integration**: On Windows MSVC targets, the linker (`/GUARD:EHCONT` in `link.exe` or `lld-link`) merges `.gehcont` tables from object files, sorts the RVA list, populates the PE Load Config fields, and sets the `IMAGE_GUARD_EH_CONTINUATION_TABLE_PRESENT` flag in `GuardFlags`.
3. **Runtime Enforcement**: On Windows 10 20H1+ and Windows 11 with Intel CET Shadow Stack or OS-enforced EHCont validation enabled, the OS kernel verifies that the target RIP/PC of `NtContinue` / exception dispatch is present in the sorted `GuardEHContinuationTable` before resuming execution.

## Constraints and Verification Notes

- **Target Scope**: Meaningful only on Windows MSVC targets; requires Control Flow Guard (`-C control-flow-guard`) or compatible CET/EHCont linker flags (`/CETCOMPAT`, `/GUARD:EHCONT`) for end-to-end enforcement across linked crates, including `std` via `-Z build-std` when full binary coverage is required.
- **Interaction with Unwinding**: Applies to `panic=unwind` builds; `panic=abort` eliminates Rust unwinding frames, though FFI boundaries using SEH still benefit from EHCont metadata.
- **Static Auditability**: Integrators can verify presence of EHCont metadata on Windows binaries with `dumpbin /loadconfig <binary>` or `llvm-readobj --coff-load-config <binary>`, confirming non-zero `GuardEHContinuationCount` and `IMAGE_GUARD_EH_CONTINUATION_TABLE_PRESENT`.

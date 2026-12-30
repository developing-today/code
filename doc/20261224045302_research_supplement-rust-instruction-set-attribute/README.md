# Rust `#[instruction_set(...)]` Code Generation Attribute

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Track / Cells: Track D (`D814-D816`)
- Batch: `21513-b616` (`offset-producer-seat`)

## Overview

The `#[instruction_set(...)]` attribute is a code generation attribute documented in The Rust Reference (`attributes/codegen.html`, alongside `naked`, `no_builtins`, `target_feature`, and `track_caller`). It directs `rustc` and its backend to emit machine code for an individual function using a specific target instruction set encoding rather than the target triple's default instruction set.

## Semantics & Target Support

1. **Per-Function ISA Selection**:
   - On dual-ISA architectures such as 32-bit ARM (AArch32), the target triple determines the default instruction set emitted for the crate (for example, T32/Thumb-2 vs. A32/ARM).
   - Annotating a function with `#[instruction_set(arm::a32)]` or `#[instruction_set(arm::t32)]` overrides the default encoding for that specific function while letting the linker and backend generate appropriate interworking veneers/transitions (`BX`/`BLX`) across call boundaries.
2. **Typical Embedded & Systems Use Cases**:
   - **Exception & Interrupt Vector Entry Points**: Hardware vector tables on ARMv7-A/R or ARM7TDMI/ARM9 devices frequently require A32 instructions at fixed vector offsets even when the rest of the firmware compiles as compact T32 (Thumb) code.
   - **Code-Size vs. Performance Tuning**: Firmware running from constrained flash or TCM memory can compile most functions in dense T32 mode while selectively marking hot inner loops or low-level boot routines with `#[instruction_set(arm::a32)]`.
3. **Target Gating & Portability**:
   - Because valid instruction-set identifiers are architecture-specific, `#[instruction_set(...)]` is typically guarded with `#[cfg_attr(target_arch = "arm", instruction_set(arm::a32))]` in multi-architecture crates so non-ARM builds remain warning- and error-free.

## Engineering Guidance

- Keep `#[instruction_set(...)]` scoped strictly to functions with hardware-mandated ISA requirements (boot stubs, vector handlers, verified hot paths) and wrap it in `cfg_attr` when sharing code with host test targets.
- Audit inlining interactions carefully when combining `#[instruction_set(...)]` with `#[inline(always)]` or LTO, since cross-ISA boundaries require explicit mode transitions.

## Primary Sources

- The Rust Reference -- Code Generation Attributes (`instruction_set`): https://doc.rust-lang.org/reference/attributes/codegen.html

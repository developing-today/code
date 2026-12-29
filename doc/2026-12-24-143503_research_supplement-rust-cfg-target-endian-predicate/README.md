# Research Supplement: Rust `cfg(target_endian = "...")` Predicate

- Batch: `21513-b647` (`code-producer-seat`)
- Track / Cells: Track D (`D856-D858`)
- References: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: https://doc.rust-lang.org/reference/conditional-compilation.html

## Overview

In the Rust Reference, `target_endian` is a compiler-set key-value conditional
compilation predicate set exactly once per compilation target to reflect the
byte order of the target CPU.

## Core Specification Points

1. **Exhaustive Value Domain**: `rustc` sets `target_endian` to either
   `"little"` or `"big"` depending on the target CPU's endianness.
2. **Single-Valued Guarantee**: Unlike multi-valued predicates such as
   `target_feature`, `target_endian` is always set once with a single value, so
   `cfg(target_endian = "little")` and `cfg(target_endian = "big")` partition
   all supported targets cleanly.
3. **Compile-Time Evaluation**: Because `target_endian` is resolved during
   conditional compilation (or `cfg!(target_endian = "big")`), inactive
   byte-order branches are eliminated before code generation.

## Implementation Notes for Rust Wire-Format & FFI Specs

- Prefer explicit integer conversion methods (`to_be_bytes`, `from_be_bytes`,
  `to_le_bytes`, `from_le_bytes`) for portable network and file serialization
  rather than branching on `cfg(target_endian = "...")`.
- Reserve `cfg(target_endian = "...")` for zero-copy memory-mapped layouts,
  SIMD lane-ordering intrinsics, or C ABI bitfield structs where in-memory
  representation directly depends on host byte order.

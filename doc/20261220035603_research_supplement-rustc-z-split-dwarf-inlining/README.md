# Research Supplement: rustc -Z split-dwarf-inlining

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b425` / Track I / `I562-I564`
- Primary Source: https://doc.rust-lang.org/unstable-book/compiler-flags/split-dwarf-inlining.html

## Overview

The unstable `rustc` compiler flag `-Z split-dwarf-inlining` controls whether
minimal DWARF inlining information is emitted into the main object files
(`.o`) in addition to split DWARF `.dwo` files when Split DWARF debug info is
enabled. The Rust Unstable Book notes that this flag has no public tracking
issue and is intended primarily as an internal compiler/toolchain control.

## Operational Trade-Offs

- **With split-dwarf inlining enabled**: Skeleton debug units in `.o` files
  retain enough inlined-subroutine metadata for crash symbolizers and stack
  unwinders to reconstruct inlined frames even when `.dwo` / `.dwp` files are
  unavailable at runtime, at the cost of larger linked binaries and slightly
  more linker I/O.
- **With split-dwarf inlining disabled**: Inlining debug records stay solely in
  the split `.dwo` files, minimizing `.o` and linked executable size while
  requiring full `.dwo`/`.dwp` debug packages for symbolized inline frames.

## Spec-Gen Takeaways

- Treat `-Z split-dwarf-inlining` as a nightly/internal toolchain knob paired
  with Split DWARF (`-C split-debuginfo=unpacked` or `packed`), never as a
  stable compiler flag.
- Verify symbolization behavior in CI debug-profile specs under both `.dwo`
  present and `.dwo` stripped conditions when toggling this flag.

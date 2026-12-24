# `rustc` `-Z inline-mir-preserve-debug` Compiler Flag

- **Track / Cells**: Track I (`I826-I828`)
- **Batch**: `21513-b626`
- **Primary Sources**:
  - [The Rust Unstable Book: `inline_mir_preserve_debug`](https://doc.rust-lang.org/unstable-book/compiler-flags/inline-mir-preserve-debug.html)
  - [`rustc_session/options.rs`](https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html)

## Overview

`-Z inline-mir-preserve-debug=<val>` is an internal, nightly-only `rustc` compiler flag (no stabilization tracking issue) that controls whether the MIR inlining pass preserves debug information (`VarDebugInfo`) for callee local variables when inlining a function body into its caller.

## Option Definition and Behavior

- **Session option**: Declared in `rustc_session::options::UnstableOptions` as `inline_mir_preserve_debug: Option<bool>` using `parse_opt_bool` and marked `[TRACKED]` so incremental compilation caches account for changes to the flag.
- **Default behavior**: Per `rustc -Z help`, callee variable debug info is preserved by default whenever `debuginfo != None`, and omitted otherwise.
- **Override semantics**:
  - `-Z inline-mir-preserve-debug=yes`: Forces preservation of callee variable debug info during MIR inlining even when testing reduced debuginfo settings.
  - `-Z inline-mir-preserve-debug=no`: Drops callee variable debug info during MIR inlining to measure compile-time, MIR size, or DWARF/PDB debuginfo overhead.

## Relevance to `developing-today/code`

Documents MIR-level debuginfo retention controls when diagnosing debugger visibility of inlined locals or benchmarking debuginfo size impacts on nightly toolchains.

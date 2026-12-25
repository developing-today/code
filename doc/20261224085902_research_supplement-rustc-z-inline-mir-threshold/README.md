# `rustc` `-Z inline-mir-threshold` Compiler Flag

- **Track / Cells**: Track I (`I823-I825`)
- **Batch**: `21513-b624`
- **Primary Sources**:
  - [The Rust Unstable Book: `inline_mir_threshold`](https://doc.rust-lang.org/unstable-book/compiler-flags/inline-mir-threshold.html)
  - [`rustc_mir_transform/src/inline.rs`](https://github.com/rust-lang/rust/blob/master/compiler/rustc_mir_transform/src/inline.rs)
  - [`rustc_session/options.rs`](https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html)

## Overview

`-Z inline-mir-threshold=<val>` is an internal, nightly-only `rustc` compiler flag (no stabilization tracking issue) that overrides the default cost threshold used by the Mid-level Intermediate Representation (MIR) inlining pass (`rustc_mir_transform::inline`).

## Option Definition and Behavior

- **Session option**: Defined in `rustc_session::options::UnstableOptions` as `inline_mir_threshold: Option<usize>` using `parse_opt_number`, marked `[TRACKED]` so changes to the flag invalidate incremental compilation caches cleanly.
- **Default value**: `50` (as reported by `rustc -Z help`: `inline-mir-threshold=val -- a default MIR inlining threshold (default: 50)`).
- **Cost evaluation**: For each eligible callsite considered by the MIR inliner, `checker.cost()` computes an estimated MIR inlining cost and inlines the callee when `cost <= threshold`.
- **Companion flags**: Works alongside `-Z inline-mir` (enabling/disabling MIR inlining), `-Z inline-mir-hint-threshold` (threshold for `#[inline]`-hinted functions), `-Z inline-mir-forwarder-threshold`, and `-Z mir-opt-level`.

## Practical Use Cases and Caveats

1. **Compiler diagnostics and benchmarking**: Useful when profiling compile-time vs. runtime trade-offs of MIR inlining, since aggressive MIR inlining can increase codegen unit size and slow compilation even for `#[inline(always)]` candidates.
2. **Not for production stability**: Because this flag has no tracking issue and is marked internal to `rustc`, its cost model units and default value (`50`) can shift across nightly toolchains without deprecation notice.

## Relevance to `developing-today/code`

Documents MIR inlining cost-threshold controls and incremental-tracking behavior for compiler-performance experiments and nightly benchmark harnesses.

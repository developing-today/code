# Research Supplement: `rustc -Z cross-crate-inline-threshold` Unstable Compiler Flag (I538-I540)

- **Batch**: `21513-b407` (`offset-producer-seat`)
- **Track**: Track I (`I538-I540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `ca5c4c043eddb3e0bc8ce1591fc29586c9536c2a`
- **Primary Sources**:
  - The Rust Unstable Book, `cross_crate_inline_threshold`: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/cross-crate-inline-threshold.html
  - Rust Issue #142646 (`rustc -Z help` output for `-Z cross-crate-inline-threshold` and `-Z always-encode-mir`): https://github.com/rust-lang/rust/issues/142646

## 1. Specification Summary

The unstable nightly compiler flag **`-Z cross-crate-inline-threshold=val`** configures the heuristic threshold that `rustc` uses to decide whether non-generic functions without an explicit `#[inline]` attribute are eligible for **cross-crate inlining** (by encoding their MIR into crate metadata so downstream crates can inline them without requiring full LTO).

## 2. Compilation-Speed vs. Runtime-Performance Trade-Offs

1. **Relationship to Crate Metadata & MIR Encoding**: Cross-crate inlining of a non-generic function requires its MIR to be serialized into the upstream `.rlib` metadata. Raising or lowering `-Z cross-crate-inline-threshold` directly trades off `.rlib` metadata size and downstream codegen work against runtime call-overhead elimination across crate boundaries (complementing the coarser `-Z always-encode-mir` flag).
2. **Interaction with `#[inline]` and LTO**: Functions explicitly annotated with `#[inline]` or generic functions already encode MIR for downstream instantiation; `-Z cross-crate-inline-threshold` specifically governs automatic cross-crate inlining of ordinary functions when ThinLTO/FatLTO is not enabled.
3. **Unstable-Flag Scope**: Documented in The Rust Unstable Book under compiler flags, `-Z cross-crate-inline-threshold` is a nightly-only tuning knob suitable for compiler/workspace benchmarking rather than stable production defaults.

## 3. Relevance to `developing-today/code`

- **Multi-Crate Workspace Profiling**: In modular Rust workspaces (such as `pkgs/id` and simulation/protocol crates), benchmarking with `-Z cross-crate-inline-threshold` helps identify hot small helper functions crossing crate boundaries that warrant explicit `#[inline]` annotations on stable toolchains without enabling full LTO for every profile.

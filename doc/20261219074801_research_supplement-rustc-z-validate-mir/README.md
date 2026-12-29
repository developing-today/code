# Research Supplement: `rustc -Z validate-mir`

- Track: Track I (`I508-I510`)
- Batch: `21513-b385`
- Primary Source: The Rust Unstable Book, `compiler-flags/validate-mir.html`, and `rustc_session::options` (`validate_mir: bool`).
- Reference URL: https://dev-doc.rust-lang.org/stable/unstable-book/compiler-flags/validate-mir.html
- Compiler Options Source: https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/options.rs.html

## 1. Purpose and Stability Status

`-Z validate-mir` is an internal, nightly-only `rustc` compiler option (`validate_mir: bool`, default `false`, no stabilization tracking issue) that runs the MIR validator after every MIR transformation pass rather than only at selected pipeline boundaries.

## 2. Diagnostic Role in the MIR Pipeline

- **Pinpointing Misbehaving Passes**: Because MIR optimization and lowering passes run sequentially, a malformed CFG, invalid operand/place typing, or broken alias/normalization invariant introduced by an early pass might otherwise surface only during codegen or a much later pass. Enabling `-Z validate-mir` halts compilation immediately after the offending pass with an Internal Compiler Error (ICE) identifying the broken MIR invariant.
- **Interaction with Shims and `PostAnalysis`**: Compiler internals (such as `rustc_mir_transform::shim`) distinguish between initial validation and `PostAnalysis` parameter environments, since generated shims can produce MIR that is only valid under `PostAnalysis` assumptions.
- **Fuzzing and Regression Reduction**: Compiler contributors and automated reducers (e.g., `treereduce-rust`) routinely pass `-Zvalidate-mir` in `//@compile-flags:` UI tests to catch soundness and normalization bugs in MIR passes early.

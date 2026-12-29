# Starter Synthesis: Rust Polonius Alpha & `-Znext-solver` Impact on `id` Async & FFI Crates

- **Slug**: `rust-polonius-alpha-and-next-solver-impact-on-id-async-and-ffi-crates-2026`
- **Category**: `languages-apps-runtimes`
- **Lane**: Lane 3 — Languages, Apps & Runtimes
- **Status**: `r1` (starter synthesis)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Rust Polonius Alpha & Next-Gen Trait Solver Deep Dive](./rust-polonius-alpha-and-next-gen-trait-solver-2026-project-goals-pin-ergonomics-and-formality-2026.md)
  - [`rustc` 2026 Compiler Speedups & Cranelift/GCC Backends](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
  - [Miri, Tree Borrows & BorrowSanitizer](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)

## Key Takeaways

- **Polonius Alpha** and **`-Znext-solver`** are two flagship 2026 Rust Project Goals (`RFC 3935`), backed by formal `a-mir-formality` modeling and CI testing.
- Adding a non-blocking nightly CI check with `-Znext-solver` against `developing-today/code` catches any accidental reliance on legacy trait-solver unsoundness early, while tracking Polonius Alpha prepares us to simplify `HashMap`/cache borrow workarounds once stabilized.

## Open Gaps

- Run a one-off `RUSTFLAGS="-Znext-solver"` workspace check on `developing-today/code` to verify zero breakage.

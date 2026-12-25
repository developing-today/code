# Starter Draft: Rust `1.100.1` Cargo `min-publish-age`, Unused Deps & `extern "C"` Variadics for `id` and `fleet`

- **Category**: `languages-apps-runtimes`
- **Lane**: `research-library-lane3` (`lane3-b051`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [Rust `1.95`–`1.100.1` Refresh](./rust-195-to-1100-1-2026-refresh-never-type-cargo-publish-age-c-variadics-algebraic-fp-and-parallel-frontend-2026.md)

## Action Checklist

1. **Toolchain Bump**: Target Rust `1.100.1` (skipping `1.100.0` due to the `const Iterator` inference regression).
2. **Cargo Security & Hygiene**: Enable `min-publish-age` (e.g., 3–7 days) in Cargo configuration to mitigate newly published malicious crate takeovers, and clean up warnings from `1.100`'s new unused-dependency lint.
3. **API Cleanups**: Replace `itoa` with `std` `format_into(&mut NumBuffer<Self>)` (`1.98+`), audit `Box::leak` FFI sites to use `Box::into_non_null` (`1.99+`), and forbid `algebraic_*` FP calls inside deterministic ROC Arcade simulation loops.

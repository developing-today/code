# Verus vs. Kani & Miri for `id`, `fleet` & Roc Runtime Safety

- **Slug**: `verus-vs-kani-miri-starter`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`)
- **Status**: `r1` (Starter Synthesis)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Verus (`0.2026.12.19`, 2025–Dec 2026) Deep Dive](./verus-2025-2026-rust-smt-deductive-verification-ghost-tracked-z3-kverus-and-refinedrust-2026.md)
  - [`rust-bindgen 0.73.2` & `cbindgen 0.29.3` FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)

## Layered Rust Assurance Strategy

| Tool      | Technique                                     | Proof Strength                   | Effort                        | Best Target in `developing-today/code`                                           |
| :-------- | :-------------------------------------------- | :------------------------------- | :---------------------------- | :------------------------------------------------------------------------------- |
| **Miri**  | Dynamic UB interpreter (Stacked/Tree Borrows) | Concrete test inputs only        | Very low                      | Every `unsafe` FFI/allocator test suite in CI                                    |
| **Kani**  | Bounded model checking (CBMC/SAT)             | Exhaustive up to unwind bound    | Low–medium                    | Wire parsers, QUIC/Cap'n Proto bounds, state-machine panic freedom               |
| **Verus** | Deductive SMT verification (Z3 + ghost state) | Unbounded functional correctness | High (shrinking via `KVerus`) | Core lock-free data structures, capability/AuthZ kernels, Roc runtime allocators |

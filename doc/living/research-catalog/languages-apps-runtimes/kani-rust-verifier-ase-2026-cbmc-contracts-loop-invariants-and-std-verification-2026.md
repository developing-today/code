# Kani Rust Verifier (`0.67+` & ASE '26, 2026): Bit-Precise CBMC Verification, Function/Loop Contracts & Rust `std` Proofs

- **Slug**: `kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`kani-contracts-vs-miri-tree-borrows-for-id-and-roc-unsafe-ffi-starter.md`](./kani-contracts-vs-miri-tree-borrows-for-id-and-roc-unsafe-ffi-starter.md), [`miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md`](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Kani (`model-checking/kani`, developed by AWS / Amazon Science) is a bit-precise bounded model checker for Rust that translates Rust MIR (`kani-compiler`) into CBMC `goto-program` IR to mathematically prove absence of undefined behavior, panics, arithmetic overflows, and assertion violations across **all possible inputs** (`kani::any()`) ([Kani AGENTS.md](https://github.com/model-checking/kani/blob/main/AGENTS.md), [Kani ASE '26 Paper](https://cdn.amazon.science/05/be/d3a0c9c241e1b6ffbf5b2e6eddb4/scipub-approval152129-47347564-kani-a-model-checker-for-rust.pdf)). In 2026—highlighted by its **ASE '26** paper (arXiv:2607.01504, October 2026)—Kani demonstrated production CI scale by verifying **over 16,000 proof harnesses per code change** in the Rust standard library verification campaign, uncovering **11 bugs missed by unit tests and fuzzing** across industrial Rust projects including `Hifitime` and `Firecracker` ([arXiv:2607.01504](https://arxiv.org/abs/2607.01504), [Kani ASE '26 Paper](https://cdn.amazon.science/05/be/d3a0c9c241e1b6ffbf5b2e6eddb4/scipub-approval152129-47347564-kani-a-model-checker-for-rust.pdf)). Crucially, Kani's Floyd-Hoare **function contracts**, **inductive loop invariants** (`#[kani::loop_invariant]`), and **verified stubbing** (`#[kani::stub_verified]`) lift Kani from bounded loop unrolling to unbounded compositional functional proofs.

## Architecture & 2026 Capabilities

1. **Compiler-to-CBMC Pipeline**:
   - `kani-driver` (`cargo kani`) invokes `kani-compiler` (a `rustc` plugin tracking nightly toolchains—upgraded through `nightly-2026-12-18` in late 2026) to lower Rust MIR via `cprover_bindings` into CBMC `goto-program`s ([Kani AGENTS.md](https://github.com/model-checking/kani/blob/main/AGENTS.md), [Kani PRs](https://github.com/model-checking/kani/pulls)).
2. **Function Contracts, Inductive Loop Invariants & Verified Stubbing**:
   - **Inductive loop contracts (`#[kani::loop_invariant]`)**: Rather than unrolling loops to a fixed bound, Kani verifies the invariant inductively by executing the loop body exactly twice in a single BMC query, independent of input size.
   - **Compositional abstraction (`#[kani::stub_verified(fn)]`)**: Once a callee's contract is verified (e.g., `gcd` in Firecracker's `TokenBucket::new`), callers replace `gcd` with its precondition assertion + nondeterministic postcondition assumption, finishing verification over all 64-bit inputs in seconds without unrolling ([Kani ASE '26 Paper](https://cdn.amazon.science/05/be/d3a0c9c241e1b6ffbf5b2e6eddb4/scipub-approval152129-47347564-kani-a-model-checker-for-rust.pdf)).
3. **Late-2026 Soundness & FFI Hardening**:
   - Active late-2026 PRs expanded valid-value checks across multi-variant enums, function items, vtables, trait objects, references, and `Box` (`#5216`), added `panics_only_if` / `panics_if` contract clauses (`#4230`), tightened uninitialized-memory checks across unresolved calls (`#5172`), fixed C-FFI `void` return declarations (`#5171`), and disabled MIR inlining when stubbing is active (`#5095`) ([Kani Benchmarks CI](https://github.com/model-checking/kani/actions/workflows/bench-pr.yml)).

## Design Trade-Offs & Failure Modes

| Dimension             | Kani (CBMC Model Checker)                                                              | Miri (Tree Borrows Interpreter)                            | Trade-Off                                                                                                |
| :-------------------- | :------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :------------------------------------------------------------------------------------------------------- |
| Coverage              | Exhaustive symbolic proof over all inputs (`kani::any()`)                              | Concrete single-path execution                             | Kani catches rare bit-level edge cases (`i64::MIN`, overflow) that fuzzing/tests miss                    |
| Aliasing / Provenance | Stronger on bit-exact arithmetic, bounds, and contracts; less complete on Tree Borrows | Gold standard for Stacked/Tree Borrows & strict provenance | Best used **together**: Miri for aliasing/provenance, Kani for symbolic safety & contracts               |
| Toolchain coupling    | Pins a specific `rustc` nightly (e.g. `0.67.0` shipped with `1.93-nightly`)            | Ships with `rustup` nightly                                | Crate dependencies requiring newer `rustc` (e.g. `sqlx 0.9` on `>= 1.94`, `#4603`) can lag Kani releases |
| Scalability           | State explosion on unbounded loops/hash maps without contracts/stubs                   | Linear in test runtime                                     | Requires small bounded harnesses or `#[kani::stub_verified]` decomposition                               |

### Key Failure Modes

- **Toolchain Lag vs. Workspace MSRV**: Because Kani bundles a pinned nightly `rustc`, workspace crates bumping MSRV (such as `sqlx 0.9` requiring `rustc >= 1.94.0` against Kani `0.67.0`'s `1.93-nightly`, `#4603`) can block `cargo kani` until Kani's toolchain roll lands ([Issue #4603](https://github.com/model-checking/kani/issues/4603)).
- **Unbounded Loop Timeout**: Without `#[kani::unwind(N)]` or an inductive `#[kani::loop_invariant]`, CBMC unrolls data-dependent loops indefinitely and times out.
- **FFI Opacity**: External C/Zig functions linked across FFI cannot be symbolically analyzed directly unless modeled with Kani stubs or C-side CBMC harnesses.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - Over 16,000 Kani harnesses run per code change in the Rust `std` verification campaign; Kani uncovered 11 bugs missed by testing/fuzzing in industrial Rust projects ([arXiv:2607.01504](https://arxiv.org/abs/2607.01504)).
  - Inductive loop invariants execute the loop body twice per BMC query; `#[kani::stub_verified]` verified Firecracker `TokenBucket::new` over all 64-bit inputs in seconds ([Kani ASE '26 Paper](https://cdn.amazon.science/05/be/d3a0c9c241e1b6ffbf5b2e6eddb4/scipub-approval152129-47347564-kani-a-model-checker-for-rust.pdf)).
- **Gaps**:
  - Measure CI wall-clock time for running Kani proof harnesses on our `id` wire-codec and `Roc` ABI slice-bounds helpers in Nix/GitHub Actions.

## Cross-Platform, Wasm & Android Implications

- Kani runs on Linux/macOS CI hosts against `no_std` and pure-Rust crates—making it ideal for proving parser, fixed-point math, and ABI-marshaling crates shared across Linux, macOS, Windows, Android, and `wasm32`.

## Relevance to `developing-today/code`

- **High-Leverage Proof Targets**: Wire-format decoders (`id` sync frames, Negentropy ranges), fixed-point deterministic math (`Roc` Arcade), and `unsafe` slice/FFI wrappers (`Roc` host ABI) are small, self-contained, and prone to edge-case overflow/panics—exact sweet spots for Kani contracts alongside Miri.
- **Next Action**: See starter CI design [`kani-contracts-vs-miri-tree-borrows-for-id-and-roc-unsafe-ffi-starter.md`](./kani-contracts-vs-miri-tree-borrows-for-id-and-roc-unsafe-ffi-starter.md).

## Primary Sources

- [Kani: A Model Checker for Rust — arXiv:2607.01504 (ASE '26)](https://arxiv.org/abs/2607.01504)
- [Kani ASE '26 Full Paper — Amazon Science](https://cdn.amazon.science/05/be/d3a0c9c241e1b6ffbf5b2e6eddb4/scipub-approval152129-47347564-kani-a-model-checker-for-rust.pdf)
- [model-checking/kani — AGENTS.md](https://github.com/model-checking/kani/blob/main/AGENTS.md)
- [Kani Issue #4603 — Nightly toolchain lag](https://github.com/model-checking/kani/issues/4603)
- [Kani Benchmarks & Late-2026 PRs](https://github.com/model-checking/kani/actions/workflows/bench-pr.yml)

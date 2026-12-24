# Verus (`0.2026.12.19`, 2025–Dec 2026): SMT-Backed Deductive Verification for Systems Rust, Ghost/Tracked Modes, `KVerus` & RefinedRust

- **Slug**: `verus-2025-2026-rust-smt-verification`
- **Lane**: Lane 3 — Languages, Apps & Runtimes (`languages-apps-runtimes`)
- **Batch**: `lane3-b047` (`research-library-lane3-b047-v1`)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: 2026-12-23
- **Next Refresh**: 2027-06-23
- **Tracking**: `Refs #20785`
- **Related Catalog Items**:
  - [Verus vs. Kani & Miri for `id`, `fleet` & Roc Runtime Safety](./verus-vs-kani-and-miri-for-id-fleet-and-roc-runtime-safety-2026.md)
  - [`rust-bindgen` (`0.71`–`0.73.2`) & `cbindgen` (`0.28`–`0.29.3`) FFI Soundness](./rust-bindgen-071-to-0732-and-cbindgen-028-to-0293-2025-2026-rust-2024-c23-abi-and-dll-ffi-soundness-2026.md)

## 1. Executive Summary & Dec 2026 State

**Verus** (`verus-lang/verus`) is a Rust-native deductive verification tool for low-level systems code that lets engineers write mathematical specifications, proofs, and executable Rust in the same source file, discharging proof obligations via the **Z3** SMT solver while erasing all ghost/proof code at compile time for zero runtime overhead ([Verus Guide](https://verus-lang.github.io/verus/guide/), [`verus/source/CODE.md`](https://github.com/verus-lang/verus/blob/main/source/CODE.md)).

Verus ships on a continuous rolling-release cadence — reaching **`0.2026.12.19`** in December 2026 ([`verus-lang/verus` Releases](https://github.com/verus-lang/verus/releases)) — and has become the focal point of 2026 automated proof-synthesis research, including Microsoft's [Verus Proof Synthesis Leaderboard](https://microsoft.github.io/verus-proof-synthesis/) (849 tasks; top score **93.9%** as of Jan 2026) and `KVerus` ([`arXiv:2605.03822`](https://arxiv.org/pdf/2605.03822)).

## 2. Architecture: Three Modes, Linear Ghost State & Parallel Z3 Buckets

- **`rustc_driver` Integration & Two-Phase Erasure**: Verus hooks into `rustc_driver::Callbacks` (`after_expansion`), parsing `verus! { }` blocks via forked `syn`/`prettyplease` crates, lowering HIR to **VIR (Verus Intermediate Representation)**, and running two passes: (1) full verification with ghost code intact, and (2) `--compile` with all `Spec`/`Proof`/`Ghost<T>`/`Tracked<T>` erased before `rustc` codegen ([`verus/source/CODE.md`](https://github.com/verus-lang/verus/blob/main/source/CODE.md)).
- **Three Modes**:
  - `spec`: Pure mathematical definitions (unbounded integers, `Seq`, `Set`, `Map` in `vstd`).
  - `proof`: Lemmas and ghost state manipulations checked by Z3 and erased at compile time.
  - `exec`: Standard executable Rust code verified against `requires`/`ensures`/`decreases` contracts.
- **Separation Logic via Rust's Own Borrow Checker**: Rather than encoding a heavy separation-logic heap inside Z3, Verus leverages Rust's linear ownership to represent memory permissions (`simple_pptr`, `raw_ptr`), resource-algebra ghost state (`ResourceAlgebra`), and Iris-style openable `AtomicInvariant` namespaces — allowing verification of low-level `Rc`, `Arc`, `RefCell`, `RwLock`, and concurrent OS primitives with small, fast SMT queries ([Iris Workshop — Hance](https://iris-project.org/workshop-2024/slides/hance.pdf)).
- **Parallel Verification Buckets**: Functions are partitioned into buckets (`buckets::get_buckets()`, or explicit `#[spinoff_prover]`), each running its own Z3 process in parallel.

## 3. 2026 Ecosystem: `KVerus` Proof Synthesis vs. Foundational `RefinedRust`

- **LLM-Assisted Proof Synthesis**: Proof-annotation burden has historically been Verus's biggest barrier; 2026 frameworks like **`KVerus`** construct dependency graphs across Verus/Rust specs, lemmas, and traits to synthesize and repair proofs scalably ([`arXiv:2605.03822`](https://arxiv.org/pdf/2605.03822), [Verus Proof Synthesis Leaderboard](https://microsoft.github.io/verus-proof-synthesis/)).
- **Foundational Counterpart (`RefinedRust`, OOPSLA 2026)**: For teams unwilling to trust an SMT solver or custom VIR lowering in their Trusted Computing Base (TCB), **RefinedRust** (OOPSLA Oct 2026) builds foundational refinement-type verification on top of Iris/Coq for idiomatic unsafe Rust ([RefinedRust OOPSLA 2026](https://iris-project.org/pdfs/2026-oopsla-refinedrust2.pdf)) — trading Z3 automation speed for machine-checked foundational soundness.

## 4. Failure Modes & Practical Limitations

1. **Verifier Soundness & ICE Churn**: Verus is fast-moving research/production tooling; late 2026 saw both a `by(compute)` soundness fix (`#3227` for `#3198`) and active compiler ICEs on edge-case traits (`#3794`, Dec 19, 2026) ([Issue #3527](https://github.com/verus-lang/verus/issues/3527), [Issue #3794](https://github.com/verus-lang/verus/issues/3794)).
2. **CI Release Fragility**: Rolling releases stalled for two weeks in Nov 2026 when GitHub retired `macos-14` runners (`#3527` → fixed `#3532`), underscoring the need to pin explicit `verus` release tags in Nix flakes.
3. **Unsupported Rust Subset & Proof Brittle Triggers**: Complex async/closures, arbitrary `unsafe` aliasing, and SMT quantifier trigger instability still require careful structuring inside `verus! { }` modules.

## 5. Concrete Relevance to `developing-today/code`

- **Targeted Kernel/Protocol Invariants (`id` / `fleet`)**: Don't try to verify whole applications in Verus; isolate small, critical state machines — such as lock-free ring buffers, capability-token parsers, or authorization/replication invariant kernels — into `no_std`-friendly modules verified with `cargo-verus` pinned in Nix, while relying on **Kani** (bounded model checking) and **Miri** (UB detection) for broader crate coverage.

## 6. Primary Citations

- [`verus-lang/verus` Releases (`0.2026.12.19`)](https://github.com/verus-lang/verus/releases)
- [`verus/source/CODE.md` — Architecture, VIR & Ghost Erasure](https://github.com/verus-lang/verus/blob/main/source/CODE.md)
- [Verus Tutorial & Reference Guide](https://verus-lang.github.io/verus/guide/)
- [Iris Workshop — Verifying Rust Code with Ghost State & Invariants (Hance)](https://iris-project.org/workshop-2024/slides/hance.pdf)
- [Verus Issue #3527 — Nov 2026 CI Runner & `#3227` `by(compute)` Soundness Fix](https://github.com/verus-lang/verus/issues/3527)
- [Verus Issue #3794 — `0.2026.12.13` `ExecSpecType` ICE (Dec 19, 2026)](https://github.com/verus-lang/verus/issues/3794)
- [Microsoft Verus Proof Synthesis Leaderboard (Jan 2026)](https://microsoft.github.io/verus-proof-synthesis/)
- [`KVerus` — Scalable Formal Verification Proof Generation for Rust (`arXiv:2605.03822`)](https://arxiv.org/pdf/2605.03822)
- [RefinedRust — Bringing Foundational Verification to Real-World Rust Code (OOPSLA Oct 2026)](https://iris-project.org/pdfs/2026-oopsla-refinedrust2.pdf)

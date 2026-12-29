# Kani Contracts & Stubs vs. Miri Tree Borrows for `id` and `Roc` `unsafe`/FFI Crates

- **Slug**: `kani-contracts-vs-miri-tree-borrows-for-id-and-roc-unsafe-ffi-starter`
- **Lane**: `languages-apps-runtimes` (Lane 3)
- **Status**: `r2` (Deep Research & Two-Layer CI Gate Design)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Related Items**:
  - [Kani Rust Verifier (`0.67+` & ASE '26): CBMC Contracts, Loop Invariants & `std` Verification](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)
  - [Miri Tree Borrows & BorrowSanitizer (2025–2026): Rust Aliasing, Provenance & Cross-Language FFI UB](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)
- **Tracking**: `Refs #20785`

## 1. Architecture: Why Kani and Miri Are Strictly Complementary

A single verification tool cannot cover both **exhaustive input-space safety** and **Rust aliasing/provenance semantics** in `unsafe` and FFI crates:

- **Kani (`cargo kani` → CBMC → SAT/SMT)**: Compiles Rust MIR into CBMC `goto-program`s, translates bounded or contracted code to SSA, and proves via CaDiCaL (default SAT), Kissat, or Z3/Bitwuzla/CVC5 SMT solvers that **no input** (`kani::any()`) can trigger panics, arithmetic overflow, undefined shifts, out-of-bounds indexing, or contract violations ([Kani ASE '26 Paper, arXiv:2607.01504](https://arxiv.org/html/2607.01504v1), [Kani Attributes Reference](https://model-checking.github.io/kani/reference/attributes.html)). However, Kani relies on CBMC's C-level pointer memory model and explicitly **does not track Rust reference lifetimes or Stacked/Tree Borrows aliasing rules** ([kani#2629](https://github.com/model-checking/kani/issues/2629)).
- **Miri (`cargo +nightly miri test` with `-Zmiri-tree-borrows`)**: Executes concrete test cases on an interpreter that enforces **Tree Borrows** aliasing, pointer provenance, alignment, and uninitialized reads at runtime—catching `unsafe` aliasing UB that Kani silently misses, while lacking symbolic all-input coverage ([Kani Companion Deep Dive](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)).

## 2. Two-Layer Verification Matrix

| Dimension                 | Layer 1: Kani (`contracts` + `stubs`)                                                                                           | Layer 2: Miri (`-Zmiri-tree-borrows`)                           | Combined Gate Coverage                                                                                     |
| :------------------------ | :------------------------------------------------------------------------------------------------------------------------------ | :-------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------- |
| **Input Space**           | Exhaustive symbolic (`kani::any::<T>()`)                                                                                        | Concrete unit & proptest inputs                                 | Symbolic edge cases (`i64::MIN`, boundary lengths) + realistic execution traces                            |
| **Loop Handling**         | `#[kani::loop_invariant]` + `#[kani::loop_modifies]` + `#[kani::loop_decreases]` (2-step inductive BMC) or `#[kani::unwind(N)]` | Executes concrete loop iterations directly                      | Unbounded loop invariants without state explosion                                                          |
| **FFI & System Calls**    | `#[kani::stub]` / `#[kani::stub_verified]` replaces C/Zig FFI or clocks with sound contracts                                    | Cannot execute foreign C/Zig code directly (isolation boundary) | Isolate pure-Rust ABI marshaling helpers for both Kani & Miri; pair with C-side sanitizers/BorrowSanitizer |
| **Aliasing & Provenance** | Not tracked (`kani#2629`); assumes aliasing closure of `modifies` for `unsafe`                                                  | Full runtime Tree Borrows & strict provenance checks            | Zero blind spot between arithmetic/bounds safety and Rust aliasing UB                                      |
| **Toolchain Coupling**    | Bundled pinned nightly `rustc` (can lag workspace MSRV, e.g., `sqlx 0.9` vs. `0.67.0` `#4603`)                                  | Standard `rustup` nightly component                             | Keep Kani harnesses in minimal `no_std`/leaf crates decoupled from heavy workspace deps                    |

## 3. Mechanics: Compositional Contracts, Quantifiers & Solver Selection

Per the [Kani ASE '26 specification](https://arxiv.org/html/2607.01504v1) and [Kani Attributes Reference](https://model-checking.github.io/kani/reference/attributes.html):

1. **Side-Effect-Free Contracts**: `#[kani::requires]`, `#[kani::ensures]`, and `#[kani::modifies]` must be deterministic and side-effect-free (no I/O, mutation, or heap allocation; enforced via MIR traversal at compile time). Mutual recursion is rejected at compile time.
2. **Termination Proof Obligation**: Omitting `#[kani::loop_decreases(d)]` proves only partial correctness (and emits a Kani warning); supplying a well-founded decreasing measure `d` proves termination alongside invariant preservation in two loop-body executions.
3. **Solver Selection (`#[kani::solver(...)]`)**: Default SAT (`cadical`, bundled with `kissat`) eagerly expands `kani::forall!` / `kani::exists!` quantifiers (warning above `1,000` values). For 64-bit quantified invariants (such as Firecracker's `gcd` + `TokenBucket::new` verified in seconds via `#[kani::stub_verified(gcd)]`), switch the harness to `#[kani::solver(z3)]` (requires `z3` on `PATH`—not bundled in Kani's default release archive) ([Kani Attributes Reference](https://model-checking.github.io/kani/reference/attributes.html)).

## 4. Workspace Isolation, Toolchain Pinning & Nix Caching Strategy

To prevent workspace MSRV drift (like `kani#4603`) from breaking `cargo kani` in `developing-today/code`:

1. **Leaf-Crate Boundary**: Place verifiable `id` wire-codec parsers, Negentropy range encoders, `Roc` fixed-point math kernels, and `unsafe` slice-marshaling shims in **zero-IO, `no_std`-compatible leaf crates** with minimal dependencies—decoupled from async runtimes (`tokio`), `sqlx`, or network stacks.
2. **Nix Derivation Caching (`Fleet` / Cloudflare Nix Cache)**: Package `kani-verifier` (`kani-driver` + `kani-compiler` + bundled CBMC/CaDiCaL/Kissat + optional `z3`) as a pinned Nix derivation cached in the Cloudflare Nix binary cache so Linux CI runners skip multi-minute Kani setup downloads on every PR.
3. **CI Runtime Budget**: Run 5–10 targeted harnesses (`id` frame headers, `Roc` ABI slice bounds/alignment) per PR with `#[kani::unwind(N)]` or `#[kani::stub_verified]` so total PR verification stays under ~60–120 seconds; run heavier Z3/contract suites nightly.

## 5. Failure Modes & Limitations

- **Sequential-Only Soundness Envelope**: Kani proofs assume sequential execution (no threads/async), user-guaranteed termination for recursive functions, and aliasing closure of `modifies` in `unsafe` code ([arXiv:2607.01504](https://arxiv.org/html/2607.01504v1)).
- **Malloc Address Reuse**: CBMC's memory model cannot detect all `malloc` address-reuse subtleties (`diffblue/cbmc#2117`, [kani#2629](https://github.com/model-checking/kani/issues/2629)).
- **Tree Borrows Permissiveness vs. Future Rust**: Tree Borrows is intentionally more permissive than Stacked Borrows (allowing pointer movement across threads without writes, trading away some write-hoisting optimizations); passing both Stacked and Tree Borrows in Miri provides maximum future-proofing for `unsafe` FFI wrappers.

## 6. Cross-Platform, Wasm & Android Implications

- Because Kani and Miri verify host-independent MIR on Linux CI, proving `no_std` leaf crates once secures shared logic compiled to **Linux**, **macOS**, **Android (`arm64-v8a`)**, and **`wasm32`** (`ROC Arcade` / `Launchpad`) without needing device-specific emulators for symbolic safety.

## 7. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Kani's MIR-to-CBMC pipeline, 16,000+ Rust `std` harnesses per code change, 11 bugs found in industrial Rust projects (`Firecracker`, `s2n-quic`, `Hifitime`), `loop_invariant`/`loop_modifies`/`loop_decreases` 2-execution inductive rule, `#[kani::stub_verified]`, `cadical`/`kissat` bundling vs. external `z3` requirement, and lack of reference-lifetime/borrows tracking (`kani#2629`) are verified from `arxiv.org/html/2607.01504v1`, `model-checking.github.io/kani/reference/attributes.html`, and `github.com/model-checking/kani/issues/2629`.
- **Speculation / Pending In-Repo Measurement**: Exact compile compatibility of specific `developing-today/code` crates under Kani's latest pinned nightly and actual wall-clock seconds for 5–10 starter harnesses on our `Fleet` CI runners must be measured when the Nix derivation is wired up.

## 8. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id`**: Prove wire-frame decoders, CBOR/DRISL parsers, and key-derivation bounds with Kani contracts; run Miri Tree Borrows on any `unsafe` UniFFI/Android buffer shims.
- **`Roc` & `Launchpad`**: Verify fixed-point arcade physics math (`no_std` overflow/panic-freedom) with Kani and prove `unsafe` Roc-host slice/pointer marshaling under Miri Tree Borrows.
- **`Fleet` & `Super`**: Cache the pinned `cargo-kani` + CBMC + `z3` Nix derivation on the Cloudflare Nix binary cache to keep two-layer verification fast across all CI runners.

## 9. Primary Citations

- [Kani: A Model Checker for Rust — arXiv:2607.01504 (ASE '26)](https://arxiv.org/html/2607.01504v1)
- [Kani Attributes Reference (`proof`, `unwind`, `solver`, `stub_verified`, `loop_invariant`)](https://model-checking.github.io/kani/reference/attributes.html)
- [model-checking/kani Issue #2629 — CBMC Memory Model & Reference Lifetime Limitations](https://github.com/model-checking/kani/issues/2629)
- [Kani Companion Deep Dive (`0.67+` & ASE '26)](./kani-rust-verifier-ase-2026-cbmc-contracts-loop-invariants-and-std-verification-2026.md)

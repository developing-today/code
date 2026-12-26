# Research Supplement: `rustc -Z next-solver` Next-Generation Trait Solver (I505-I507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b382` / `I505-I507` (Track I)
- **Primary Sources**:
  - Rust Blog, _Enabling the next-generation trait solver on nightly_ (August 21, 2026): https://blog.rust-lang.org/2026/08/21/enabling-next-solver-on-nightly/
  - Rust Compiler Development Guide, _Next-gen trait solving_: https://rustc-dev-guide.rust-lang.org/solve/trait-solving.html
  - Rust Nightly Compiler Docs, `rustc_next_trait_solver::solve`: https://doc.rust-lang.org/stable/nightly-rustc/rustc_next_trait_solver/solve/index.html
  - Rust Nightly Compiler Docs, `rustc_type_ir`: https://doc.rust-lang.org/beta/nightly-rustc/rustc_type_ir/index.html

## 1. Architecture and Shared Type IR

The next-generation trait solver (`rustc_next_trait_solver::solve`, enabled by default on nightly in August 2026 after ~4 years of development) replaces the legacy selection/fulfillment/evaluation split for proving `where`-clauses and normalizing associated types:

- **Shared `rustc_type_ir`**: Built over the `rustc_type_ir` abstraction layer shared between `rustc` and `rust-analyzer`, eliminating duplicated trait-solving and inference logic across the compiler and IDE.
- **Canonical Goals and Responses**: A `Goal` pairs a predicate with its `ParamEnv` assumptions and returns a `CanonicalResponse` indicating certainty (success), ambiguity, or error (`NoSolution`) together with inference and region constraints.
- **Alias Normalization & Coinduction**: Uses `NormalizesTo` goals with unconstrained output inference variables and principled coinductive proof rules to handle recursive types and implied bounds cleanly.

## 2. Compiler Flag Controls and Behavioral Changes

- **Opt-In / Opt-Out Flags**: On toolchains where the next solver is enabled globally on nightly, crates can temporarily revert to coherence-only mode via `-Znext-solver=coherence` (or opt in globally on older nightlies via `-Znext-solver=globally`).
- **Opaque Type & Inference Improvements**: Fixes longstanding legacy limitations such as recursive functions returning opaque `impl Trait` types (for example, `fn foo(b: bool) -> impl Sized { if b { foo(false) + 1 } else { 0 } }`), while enforcing stricter type-system invariants (such as `in_hir_typeck` avoiding reliance on region identity during body typechecking).

## 3. Architecture and Verification Notes

- Run CI smoke checks against nightly with the next-generation trait solver (and compare with `-Znext-solver=coherence` on regressions) to catch subtle inference or recursion-depth (`recursion_depth_exceeding_limit`) changes before stabilization.
- Avoid relying on accidental region-equality assumptions inside generic function bodies, as both `-Z next-solver` and `-Z polonius` enforce cleaner separation between HIR typechecking and MIR borrow checking.
  - Rust Blog, _Enabling the next-generation trait solver on nightly_ (August 21, 2026): https://blog.rust-lang.org/2026/08/21/enabling-next-solver-on-nightly/
  - Rust Compiler Development Guide, _Next-gen trait solving_: https://rustc-dev-guide.rust-lang.org/solve/trait-solving.html

# Rust `Polonius` Alpha & Next-Gen Trait Solver (`-Znext-solver`, 2026 Project Goals): Borrow Checker, Formal Modeling & Pin Ergonomics

- **Slug**: `rust-polonius-alpha-and-next-gen-trait-solver-2026-project-goals-pin-ergonomics-and-formality-2026`
- **Category**: `languages-apps-runtimes`
- **Lane**: Lane 3 — Languages, Apps & Runtimes
- **Status**: `r2` (deep-dive complete)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Rust Polonius Alpha & Next-Solver Impact on `id` Async & FFI Crates](./rust-polonius-alpha-and-next-solver-impact-on-id-async-and-ffi-crates-2026.md)
  - [`rustc` 2026 Compiler Speedups & Cranelift/GCC Backends](./rustc-2026-compiler-speedups-64b-ast-nodes-rustc-codegen-gcc-cross-lto-and-cranelift-backends-2026.md)
  - [Miri, Tree Borrows & BorrowSanitizer](./miri-tree-borrows-and-borrowsanitizer-2025-2026-rust-aliasing-provenance-and-cross-language-ffi-ub-detection-2026.md)

## 1. Executive Summary & 2026 Annual Project Goals Shift

In 2026, the Rust Project transitioned from six-month goal periods to **annual Project Goals** (`RFC 3935`, 66 accepted goals) ([RFC 3935](https://github.com/rust-lang/rfcs/blob/main/text/3935-Project-Goals-2026.md), [2026 Project Goals Highlights](https://goals.rust-lang.org/2026/highlights.html)). Two foundational type-system and borrow-checker goals sit at the center of Rust's 2026 roadmap:

1. **Stabilize and model Polonius Alpha** ([`goals.rust-lang.org/2026/polonius.html`](https://goals.rust-lang.org/2026/polonius.html), tracking `rust-lang/rust#145053`).
2. **Stabilize the next-generation trait solver** ([`goals.rust-lang.org/2026/next-solver.html`](https://goals.rust-lang.org/2026/next-solver.html), contact `lcnr`, Status: Accepted).

## 2. Architecture: Polonius Alpha vs. Legacy NLL & Next-Gen Trait Solver

- **Polonius Alpha (Location-Sensitive Borrow Checking)**: Legacy Non-Lexical Lifetimes (NLL) tracks loans across control-flow graphs in a location-insensitive way, causing famous false-positive rejections (most notably the "get-or-insert" `HashMap` pattern where returning a mutable reference in one branch keeps the map mutably borrowed in the `None` fallback branch). Polonius Alpha models loan liveness per program point without the full compile-time blowup of the early Datalog prototype, pairs compiler implementation with **CI testing**, and extends **`a-mir-formality`** to formally model and verify soundness before stabilization.
- **Next-Gen Trait Solver (`-Znext-solver`)**: Replaces `rustc`'s legacy trait solver with a unified, canonicalized, coinduction-aware solver designed to close longstanding soundness holes, eliminate divergence between coherence and typeck, and unblock higher-level features (const trait evaluation, async traits, expanded const generics).
- **Adjacent 2026 Systems-Rust Goals** ([Rust Project Goals Update, May 18, 2026](https://blog.rust-lang.org/2026/05/18/project-goals-2026-04/)):
  - **Pin Ergonomics**: Merged coercions between `&pin (mut|const) T` and `&(mut) T` when `T: Unpin`, `Drop::pin_drop`, and draft borrowck support for `&pin mut|const $place`.
  - **Field Projections**: Formalizing via `a-mir-formality` and stress-testing with Rust for Linux and Google's `crubit` C++ interop.
  - **Tooling & Safety**: `cargo-semver-checks` Cargo merge work, MIR move elimination, `build-std`, `cargo-script`, MemorySanitizer/ThreadSanitizer stabilization, and FLS release cadence.

## 3. Trade-Offs, Failure Modes & Current Caveats

- **Compile-Time & Complexity Budget**: Full location-sensitive Polonius historically regressed compile times on large MIR graphs; Polonius Alpha intentionally narrows the accepted subset first so `rustc-perf` stays within acceptable bounds before tackling harder cases ("What the alpha analysis does not accept").
- **Crater & Ecosystem Breakage on `-Znext-solver`**: Closing legacy trait-solver soundness bugs can break crates that accidentally relied on unsound inference or ambiguous impls; teams with heavy macro/generic traits should test nightly `-Znext-solver` early in CI.
- **Not Yet Stable by Default**: Both Polonius Alpha and the full next-gen trait solver remain active 2026 stabilization tracks rather than finished default-on features; avoid coupling production MSRV to nightly flags.

## 4. Concrete Relevance to Our Projects (`id`, `Fleet`, `Super`, `ROC Arcade`)

- **Cleaner Async & Cache/State Code**: Polonius Alpha removes awkward double-lookup workarounds in `id` blob caches, Iroh connection pools, and game entity lookup loops without reaching for `unsafe`.
- **Proactive CI Readiness**: Running a non-blocking weekly nightly job with `-Znext-solver` on `developing-today/code` surfaces any subtle trait-coherence or lifetime assumptions before Rust stabilizes the new solver.

## 5. Primary Citations

- [Stabilize and model Polonius Alpha — Rust Project Goals 2026](https://goals.rust-lang.org/2026/polonius.html)
- [Stabilize the next-generation trait solver — Rust Project Goals 2026](https://goals.rust-lang.org/2026/next-solver.html)
- [2026 Rust Project Goals Highlights](https://goals.rust-lang.org/2026/highlights.html)
- [Project Goals Update — April 2026 (May 18, 2026)](https://blog.rust-lang.org/2026/05/18/project-goals-2026-04/)
- [`RFC 3935`: Rust Project Goals 2026](https://github.com/rust-lang/rfcs/blob/main/text/3935-Project-Goals-2026.md)

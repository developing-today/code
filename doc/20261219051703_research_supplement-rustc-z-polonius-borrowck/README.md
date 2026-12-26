# Research Supplement: `rustc -Z polonius` Next-Generation Borrow Checker (I502-I504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b380` / `I502-I504` (Track I)
- **Primary Sources**:
  - Rust Nightly Compiler Docs, `rustc_session::config::Polonius`: https://doc.rust-lang.org/stable/nightly-rustc/rustc_session/config/enum.Polonius.html
  - Rust Nightly Compiler Docs, `rustc_borrowck::polonius`: https://doc.rust-lang.org/stable/nightly-rustc/rustc_borrowck/polonius/index.html
  - Inside Rust Blog, _Polonius update_ (October 6, 2023): https://blog.rust-lang.org/inside-rust/2023/10/06/polonius-update.html

## 1. Compiler Flag Modes (`-Z polonius`)

`rustc` exposes the next-generation Polonius borrow-checker analysis via `rustc_session::config::Polonius` (`-Z polonius=<mode>`):

- **`Off`**: Disables Polonius and runs only standard Non-Lexical Lifetimes (NLL).
- **`Legacy`**: Historical Datalog-based implementation using the external `polonius-engine` crate (`rustc_borrowck::polonius::legacy` fact generation).
- **`Next`**: In-tree prototype extending the NLL MIR borrow-checking infrastructure directly inside `rustc_borrowck::polonius`, avoiding Datalog engine overhead and OOM bottlenecks on large functions.

## 2. Core Model Differences vs. NLL

Polonius diverges from classic NLL along two axes:

1. **Regions as Sets of Loans**: Instead of representing a region as the set of CFG points where it is live, Polonius models origins/regions as **sets of loans** propagated through outlives constraints.
2. **Location-Sensitive Localized Constraint Graph**: Subtyping and outlives relations are tracked at specific MIR CFG locations (`PoloniusLocationTable`), allowing borrows that only escape along one branch (such as conditional early-return lookups from a `HashMap`) to be released on the non-escaping branch.

In `-Z polonius=next`, `DeferredLivenessSource` computes liveness on demand during outlives-graph traversal rather than eagerly across all locals, while `LiveLoans` and `LoanLivenessVisitor` record active loans over the localized constraint graph.

## 3. Architecture and Verification Notes

- Use `-Z polonius=next` on nightly to test whether a borrow-checker rejection is a classic NLL limitation (for example, Problem Case #3 conditional return of a mutable borrow) rather than a genuine aliasing hazard.
- Because Polonius interacts closely with higher-ranked outlives constraints and opaque `impl Trait` normalization, never depend on `-Z polonius` for stable-channel builds until the Rust Types Team stabilizes it.
  - Inside Rust Blog, _Polonius update_ (October 6, 2023): https://blog.rust-lang.org/inside-rust/2023/10/06/polonius-update.html

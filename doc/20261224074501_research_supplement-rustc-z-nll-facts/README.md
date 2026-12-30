# Rust Unstable Book: `-Z nll-facts`

- **Primary Source**: [The Rust Unstable Book -- `nll_facts`](https://doc.rust-lang.org/beta/unstable-book/compiler-flags/nll-facts.html) and [The Rust Unstable Book -- Compiler flags](https://doc.rust-lang.org/beta/unstable-book/compiler-flags.html)
- **Batch / Track**: `21513-b622` / Track I (`I820-I822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Purpose

The unstable `rustc` option `-Z nll-facts` (default: `no`) instructs the compiler to dump the relational facts generated during **Non-Lexical Lifetimes (NLL)** borrow checking into side files on disk. The companion flag `-Z nll-facts-dir` controls the target output directory where those fact files are written.

## 2. Compiler-Internal Status and Usage

1. **No Stabilization Tracking Issue**: As noted in the Rust Unstable Book, `nll_facts` has no tracking issue and is considered internal to `rustc`, intended for compiler developers and researchers inspecting borrow-check constraints rather than stable downstream build pipelines.
2. **External Analysis and Polonius**: By exporting the NLL input relations (control-flow edges, loan issuance/invalidation, outlives constraints, and variable liveness facts) to side files, developers can replay borrow-checker inputs through standalone Datalog/Polonius prototypes, minimize borrow-check regressions, and diff constraint sets across compiler revisions.
3. **Nightly-Only Ergonomics**: Requires a nightly `rustc` toolchain (`RUSTFLAGS="-Z nll-facts"`) and should be scoped to isolated reproduction crates because emitting per-function fact files across large workspaces generates substantial disk I/O.

## 3. Workflow Takeaways

- **Diagnostic Isolation**: Pair `-Z nll-facts` with `-Z nll-facts-dir=<path>` on a minimal reproduction crate when diagnosing subtle NLL or Polonius borrow-checking behavior.
- **No Runtime Impact**: The flag only dumps static analysis facts during compilation and does not change generated machine code or runtime semantics.

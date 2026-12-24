# Research Supplement: `rustc -Z crate-attr` (Crate-Root Attribute Injection)

- **Batch / Track**: `21513-b450` / Track I (`I595-I597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _The Rust Unstable Book -- Compiler Flags: `crate-attr`_, `https://doc.rust-lang.org/beta/unstable-book/compiler-flags/crate-attr.html` (tracking issue: `rust-lang/rust#138287`)

## 1. Purpose and Mechanism

The nightly `rustc` flag `-Z crate-attr` injects one or more inner attributes directly into the crate root from the compiler command line, equivalent to placing `#![...]` at the top of `lib.rs` or `main.rs` without modifying source files on disk.

- **Tracking Issue**: `rust-lang/rust#138287`.
- **Typical Usage**: Build systems, harnesses, and test runners can supply crate-wide feature gates, lint/diagnostic attributes, or crate-level configuration attributes (such as `#![recursion_limit = "..."]` or `#![feature(...)]`) dynamically via `RUSTFLAGS` or direct `rustc` invocations.

## 2. Build-System and Workspace Relevance

- **Non-Invasive Experiments**: Enables CI matrices and crater-style verification runs to test nightly features or stricter crate-level attributes across unmodified source trees.
- **Reproducibility Caution**: Because injected crate attributes alter compilation semantics outside version-controlled source files, any production or CI invocation using `-Z crate-attr` must record the exact flag list in build metadata and lock/config files to avoid silent divergence from local builds.

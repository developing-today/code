# Research Supplement: `rustc` Unstable Flag `-Z fewer-names`

- **Track / Slice**: Track I (`I637-I639`)
- **Batch**: `21513-b481` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _`fewer_names` -- The Rust Unstable Book_, `https://dev-doc.rust-lang.org/stable/unstable-book/compiler-flags/fewer-names.html`

## 1. Flag Definition and Default Behavior

- **Flag**: `-Z fewer-names[=yes|no]` (boolean unstable compiler flag, default: `no`).
- **Effect**: Directs `rustc` to **reduce memory use by retaining fewer names within compilation artifacts (LLVM-IR)**.

## 2. Memory vs. Diagnostics Trade-Off

During LLVM code generation, assigning descriptive string names to basic blocks, SSA temporaries, and local values makes emitted LLVM-IR (`--emit=llvm-ir`) far easier for compiler engineers and performance analysts to inspect, but allocates and interns substantial symbol-string memory across large crates and LTO graphs:

- **When Enabled (`-Z fewer-names=yes`)**: LLVM discards non-essential value/block names (falling back to compact numeric SSA slots), lowering peak compiler RSS and string-table overhead in memory-constrained or large-crate builds.
- **When Disabled (default `no` / explicit `-Z fewer-names=no`)**: Preserves richer human-readable names in LLVM-IR, which is essential for codegen tests (`// CHECK:` FileCheck patterns matching IR labels) and manual optimization audits.
- **Unstable Scope**: As a `-Z` flag, `-Z fewer-names` is nightly-only and intended for compiler benchmarking, memory-footprint experiments, and diagnostic control rather than stable public build contracts.

## 3. Specification-Generation Relevance

1. **Observability-vs-Memory Knobs in Compilers**: Separating semantic IR identity (numeric SSA indices) from optional human-readable metadata labels allows backends to shed string-table memory under pressure without altering generated machine code semantics.

# Research Supplement: `rustc` Unstable Flag `-Z human-readable-cgu-names`

- **Track / Slice**: Track I (`I634-I636`)
- **Batch**: `21513-b479` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _`human_readable_cgu_names` -- The Rust Unstable Book_, `https://dev-doc.rust-lang.org/stable/unstable-book/compiler-flags/human-readable-cgu-names.html` (CLI flag signature also documented via `rustc -Z help` / `rust-lang/rust#142646` `https://github.com/rust-lang/rust/issues/142646`)

## 1. Flag Definition and Default Behavior

- **Flag**: `-Z human-readable-cgu-names[=yes|no]` (boolean unstable compiler flag, default: `no`).
- **Effect**: Directs `rustc` to generate **human-readable, predictable names for codegen units (CGUs)** instead of the default hashed/compact CGU identifiers emitted during crate partitioning.

## 2. Why Predictable CGU Names Matter

During code generation, `rustc` partitions monomorphized items into one or more codegen units (controlled by `-C codegen-units=N` and incremental compilation settings). By default, CGU artifact filenames and internal unit names include compact hashes that keep paths short and avoid collisions across modules, but are opaque to humans and regression tests:

- **Compiler & Codegen Testing**: Predictable CGU names allow UI/codegen tests and llvm-ir/assembly inspection scripts to match specific module-derived CGU outputs reliably without brittle hash wildcards.
- **Build & Linker Profiling**: When inspecting per-CGU object files, bitcode, or compile-time flamegraphs, human-readable CGU names map each unit directly back to its originating module path rather than an opaque digest.
- **Unstable / Nightly-Only Scope**: Because `-Z human-readable-cgu-names` is an unstable `-Z` flag, it requires a nightly toolchain (or `RUSTC_BOOTSTRAP`) and is intended for compiler diagnostics, testing, and profiling rather than stable release builds where shorter hashed names avoid filesystem path-length limits.

## 3. Specification-Generation Relevance

1. **Deterministic Artifact Naming Toggle**: Exposing a dedicated debug/test flag to switch between compact hashed partition IDs and deterministic human-readable names is a clean pattern for build systems and code generators that must balance path-length safety in production with readable diffing in tests.

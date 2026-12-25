# Research Supplement: `rustc -Z mir-opt-level` and MIR Pipeline (I499-I501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b378` / `I499-I501` (Track I)
- **Primary Sources**:
  - The Rust Unstable Book, _mir-opt-level_: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/mir-opt-level.html
  - Rust Compiler Development Guide, _The MIR (Mid-level IR)_: https://rustc-dev-guide.rust-lang.org/mir/index.html
  - Rust Compiler Team Major Change Proposal `#319`, _`-Zmir-opt-level` Reform_: https://github.com/rust-lang/compiler-team/issues/319

## 1. MIR Structure (RFC 1211)

MIR (Mid-level Intermediate Representation, introduced in RFC 1211) is constructed from HIR and lives across `rustc_middle::mir`, `rustc_mir_build`, `rustc_mir_transform`, and `rustc_mir_dataflow`. It is a control-flow graph with no nested expressions and fully explicit types:

- **Basic Blocks (`Body::basic_blocks`)**: Sequences of `Statement`s (single successor) ending in a `Terminator` (potentially multiple successors).
- **Locals (`Body::local_decls`)**: Indexed as `_0` (`RETURN_PLACE`), `_1`, `_2`, ... mixing user variables (annotated with debuginfo and lexical `scope` blocks) and compiler temporaries.
- **Places, Projections, Rvalues, Operands**: `Place` combines a base `Local` with `ProjectionElem` steps (e.g., field projection `_1.f` or dereference `*_1`).

## 2. `-Z mir-opt-level` Semantics (MCP `#319`)

`-Z mir-opt-level` is an internal unstable compiler flag (no stabilization tracking issue) that controls which MIR optimization passes run independently of LLVM's `-C opt-level`:

- **`0`**: Disables MIR optimizations. Useful with `rustc +nightly file.rs -Z mir-opt-level=0 --emit mir` to inspect unoptimized MIR (preserving `StorageLive` and dead temporaries).
- **`1`**: Default when unspecified; runs compile-time-beneficial passes that must not degrade program debuggability.
- **`2`**: Enables MIR passes that improve or do not significantly regress compile time, without requiring debuggability preservation.
- **`3`**: Enables all non-experimental MIR passes, including passes that may increase compile time for runtime gains.

Still-developing or buggy passes are isolated behind `-Z experimental-mir-optimizations`, and individual passes can be toggled via `-Z mir-enable-passes=+PassName` / `-PassName` when bisecting miscompilations.

## 3. Architecture and Verification Notes

- Never rely on `-Z mir-opt-level` in production release profiles; treat it strictly as a compiler diagnostic and bisection tool alongside Miri (`-Zmiri-tree-borrows`) and `--emit mir`.
- When investigating a suspected misoptimization, bisect between `-Z mir-opt-level=0` and `-Z mir-opt-level=2` and isolate the specific pass with `-Z mir-enable-passes`.
  - The Rust Unstable Book, *mir-opt-level*: https://doc.rust-lang.org/beta/unstable-book/compiler-flags/mir-opt-level.html
  - Rust Compiler Development Guide, *The MIR (Mid-level IR)*: https://rustc-dev-guide.rust-lang.org/mir/index.html
  - Rust Compiler Team Major Change Proposal `#319`, *`-Zmir-opt-level` Reform*: https://github.com/rust-lang/compiler-team/issues/319

# Research Supplement: `rustc` Unstable Flag -- `-Z precise-enum-drop-elaboration`

- **Track / Cells**: Track I (`I802-I804`)
- **Batch**: `21513-b607` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - `rustc` unstable flag listing (`-Z help` via rust-lang/rust #142646): https://github.com/rust-lang/rust/issues/142646

## 1. Purpose and MIR Drop Elaboration Role

During Rust compilation, MIR (Mid-level Intermediate Representation) **drop elaboration** transforms abstract `Drop` terminators into concrete drop-flag checks and destructor calls based on static liveness and initialization dataflow analysis.

The unstable boolean compiler flag `-Z precise-enum-drop-elaboration=<bool>` controls whether `rustc` uses the more precise variant-aware drop elaboration algorithm when tracking initialization and partial moves across `enum` variants.

## 2. Mechanism and Codegen Impact

When precise enum drop elaboration is enabled:

1. **Variant-level tracking**: Dataflow analysis tracks initialization and drop obligations at the granularity of individual `enum` variants and their fields rather than falling back to coarse whole-enum drop flags whenever control flow branches through a `match` or `if let`.
2. **Reduced runtime drop flags**: Eliminating unnecessary stack-allocated boolean drop flags and redundant discriminant switches can shrink stack frame sizes (particularly in `async fn` state machines and `Future` types) and simplify downstream LLVM optimization.
3. **Diagnostic and bisection value**: Passing `-Z precise-enum-drop-elaboration=no` (or `false`) provides compiler engineers and bug-triage workflows with a clean toggle to bisect MIR drop-elaboration regressions, unexpected destructor ordering, or codegen size differences on nightly toolchains.

## 3. Stability and Usage Constraints

- **Nightly-only unstable option**: `-Z precise-enum-drop-elaboration` is an internal compiler development flag exposed under `-Z` and is not stabilized for general production builds.
- **Verification**: Any codegen or MIR audit referencing this flag should record the exact `rustc --version --verbose` commit hash alongside `-Z dump-mir=ElaborateDrops` diffs to isolate changes to the drop-elaboration pass.

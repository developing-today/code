# Research Supplement: `rustc` Profile-Guided Optimization (`PGO`) & `llvm-profdata`

- **Batch**: `21513-b124` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I160`-`I162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the instrumentation, merging, and profile-guided optimization pipeline from [The rustc book: Profile-guided Optimization](https://doc.rust-lang.org/rustc/profile-guided-optimization.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 How PGO Guides LLVM Optimization

- **Runtime Feedback Loop**: Standard ahead-of-time optimization guesses branch probabilities and hot/cold paths statically. `rustc` PGO collects real execution counts (branch frequencies, call targets, loop trip counts) from representative runs and feeds them back into LLVM to guide **inlining**, **machine-code layout** (keeping hot basic blocks contiguous for instruction-cache locality), and **register allocation**.

### 2.2 The Four-Step `rustc` / Cargo PGO Pipeline

1. **Instrumented Build**: Compile with `-C profile-generate=/path/to/pgo-data` (and release optimizations enabled, e.g., `-O` / `--release`) so the binary emits raw `.profraw` execution profiles.
2. **Representative Training Run**: Execute the instrumented binary against workloads that mirror production traffic patterns and hot paths; each run writes `.profraw` files into the target directory.
3. **Profile Merge**: Combine raw profile shards into a single indexed profile via `llvm-profdata merge -o merged.profdata /path/to/pgo-data` (matching the LLVM version bundled with the active `rustc` toolchain via the `llvm-tools` rustup component).
4. **Optimized Rebuild**: Recompile with `-C profile-use=./merged.profdata` using the **exact same `rustc` flags** (optimization level, target features, LTO/codegen-units) as Step 1 so LLVM can match profile counters to compiled functions cleanly.

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                                                 | Guardrail                                                                                             |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| Silent profile mismatch or degraded throughput  | Changing optimization flags, target CPU, or source code between `-C profile-generate` and `-C profile-use` | Keep identical `rustc` / Cargo flags across both builds and regenerate profiles when hot paths change |
| `llvm-profdata` format version errors           | Using a system `llvm-profdata` from a different LLVM major version than `rustc`                            | Install and invoke the `llvm-profdata` binary from the toolchain's `rustup component add llvm-tools`  |
| Overfitting to unrepresentative microbenchmarks | Training PGO on synthetic unit tests instead of realistic production inputs                                | Curate a representative benchmark corpus covering real branch distributions and cold error paths      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Profile-guided Optimization -- The rustc book](https://doc.rust-lang.org/rustc/profile-guided-optimization.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent profile mismatch or degraded throughput | Changing optimization flags, target CPU, or source code between `-C profile-generate` and `-C profile-use` | Keep identical `rustc` / Cargo flags across both builds and regenerate profiles when hot paths change |
  | `llvm-profdata` format version errors | Using a system `llvm-profdata` from a different LLVM major version than `rustc` | Install and invoke the `llvm-profdata` binary from the toolchain's `rustup component add llvm-tools` |
  | Overfitting to unrepresentative microbenchmarks | Training PGO on synthetic unit tests instead of realistic production inputs | Curate a representative benchmark corpus covering real branch distributions and cold error paths |

# Research Supplement: `rustc -C profile-use`

- **Batch / Track**: `21513-b517` / Track I (`I685-I687`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/rustc/codegen-options/index.html#profile-use
  - https://doc.rust-lang.org/rustc/profile-guided-optimization.html

## 1. Purpose and Syntax

The `-C profile-use=path` codegen option supplies an indexed LLVM Profile-Guided Optimization (PGO) data file (`.profdata`, merged from `.profraw` outputs via `llvm-profdata merge`) to `rustc` and LLVM so optimization passes can make decisions based on observed runtime execution frequencies.

```sh
RUSTFLAGS="-Cprofile-use=/tmp/pgo-data/merged.profdata -Cllvm-args=-pgo-warn-missing-function" \
  cargo build --release --target=<triple>
```

## 2. Compiler Optimizations Guided by Profile Data

When `-C profile-use` is active, LLVM uses branch-weight and function-entry counts to improve:

- **Inlining**: Aggressively inlines hot call sites while keeping cold error-handling paths out-of-line to reduce instruction-cache pressure.
- **Basic-Block Layout**: Reorders machine basic blocks so hot fall-through paths are contiguous in memory.
- **Register Allocation and Spill Placement**: Prefers spilling registers in cold blocks rather than hot loops.
- **Indirect Call Promotion**: Speculatively devirtualizes dominant targets of trait-object or function-pointer calls.

## 3. Constraints and Diagnostics

- **Mutual Exclusion**: `-C profile-use` cannot be combined with `-C profile-generate` in the same compilation.
- **Build Parity**: The `-C profile-use` build should match the optimization level, target triple, Cargo feature set, and LTO configuration of the `-C profile-generate` build so LLVM function hashes and control-flow graphs match.
- **Detecting Stale or Mismatched Profiles**: Add `-C llvm-args=-pgo-warn-missing-function` to surface functions that were not matched in the `.profdata` file, which helps catch outdated profiles or mismatched build flags.
- **Cross-Crate Consistency**: Passing `--target=<triple>` prevents Cargo from forwarding `RUSTFLAGS` to host build scripts and proc-macros, which would otherwise fail or warn when attempting to read target-specific `.profdata`.

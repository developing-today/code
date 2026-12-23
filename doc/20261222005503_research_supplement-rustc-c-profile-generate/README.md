# Research Supplement: `rustc -C profile-generate`

- **Batch / Track**: `21513-b515` / Track I (`I682-I684`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - https://doc.rust-lang.org/rustc/codegen-options/index.html#profile-generate
  - https://doc.rust-lang.org/rustc/profile-guided-optimization.html

## 1. Purpose and Syntax

The `-C profile-generate[=path]` codegen option instructs `rustc` and LLVM to emit instrumentation counters into compiled code for Profile-Guided Optimization (PGO). When the instrumented binary executes, the LLVM profiling runtime writes raw execution frequency data (`.profraw` files) to disk.

- `-C profile-generate`: Writes `.profraw` files into the process working directory at runtime.
- `-C profile-generate=/path/to/dir`: Writes `.profraw` files into `/path/to/dir` (creating the directory if needed).

## 2. Standard Two-Stage PGO Workflow

1. **Instrumented Build**: Compile with release optimizations plus profile generation:
   ```sh
   RUSTFLAGS="-Cprofile-generate=/tmp/pgo-data" cargo build --release --target=<triple>
   ```
2. **Workload Execution**: Run representative workloads against the instrumented binary. For multi-process or parallel test runs, set `LLVM_PROFILE_FILE="/tmp/pgo-data/default_%m_%p.profraw"` so concurrent processes do not overwrite each other's raw profiles.
3. **Profile Merging**: Aggregate raw profiles into an indexed `.profdata` file using `llvm-profdata` (distributed via the `llvm-tools` rustup component):
   ```sh
   llvm-profdata merge -o /tmp/pgo-data/merged.profdata /tmp/pgo-data
   ```
4. **Optimized Rebuild**: Recompile without `-C profile-generate`, supplying `-C profile-use`:
   ```sh
   RUSTFLAGS="-Cprofile-use=/tmp/pgo-data/merged.profdata" cargo build --release --target=<triple>
   ```

## 3. Constraints and Operational Caveats

- **Mutual Exclusion**: `-C profile-generate` and `-C profile-use` cannot be active in the same `rustc` invocation.
- **Target Triple Consistency**: Passing `--target=<triple>` to Cargo prevents `RUSTFLAGS` from instrumenting host build scripts (`build.rs`) and procedural macros when only the target binary should be profiled.
- **Non-Production Artifacts**: Instrumented binaries incur counter-update overhead and larger code size; never ship binaries built with `-C profile-generate` to production.
- **Version Alignment**: Always merge `.profraw` files with the `llvm-profdata` binary matching the exact LLVM version bundled with the `rustc` toolchain that generated them.

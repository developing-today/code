# Research Supplement: `rustc` Instrumentation-Based Code Coverage (`-C instrument-coverage`)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b290` / `code-producer-seat` / Track I (`I382`-`I384`)
- **Primary Source**: [Instrumentation-based Code Coverage - The rustc book](https://doc.rust-lang.org/rustc/instrument-coverage.html)

## 1. Compiler Instrumentation and Runtime Requirements

Passing `-C instrument-coverage` to `rustc` (for example, via `RUSTFLAGS="-C instrument-coverage" cargo test --tests`) enables LLVM source-based code coverage:

- **Counter Injection**: `rustc` injects calls to the LLVM intrinsic `llvm.instrprof.increment` at functions and branches and embeds a coverage map inside the compiled binary.
- **Profiler Runtime**: Requires the Rust profiler runtime (`llvm-tools-preview` for `llvm-profdata`/`llvm-cov` tooling); compiling without the profiler runtime errors out.
- **Automatic `v0` Symbol Mangling**: `-C instrument-coverage` automatically enables `-C symbol-mangling-version=v0` (overridable via `-Z unstable-options -C symbol-mangling-version=legacy`).
- **Optimization / Exclusion Controls**: Aggressive optimizations that eliminate covered functions can produce incompatible LLVM coverage maps, so non-default flag combinations should be validated early. Coverage can be disabled globally via `-C instrument-coverage=no` (`n`/`off`/`false`) or per function via `#[coverage(off)]` (nightly `#![feature(coverage)]`).

## 2. Profile Collection, Merging, and Report Generation

1. **Unique Raw Profile Filenames (`LLVM_PROFILE_FILE`)**: Running instrumented binaries writes `.profraw` files using the default pattern `default_%m_%p.profraw` (`%m` module signature, `%p` process ID). Always retain `%m` and `%p` when overriding `LLVM_PROFILE_FILE` so parallel test binaries do not overwrite each other's raw profiles.
2. **Merge and Index**: Combine and index raw profiles with `llvm-profdata merge -sparse default_*.profraw -o coverage.profdata`.
3. **Report / Show**: Generate summaries (`llvm-cov report`) or annotated source views (`llvm-cov show`) by supplying both the `.profdata` file and the exact instrumented test/application binaries, filtering out dependency sources with `--ignore-filename-regex=/.cargo/registry`.
4. **Doctest Coverage**: To include doc tests alongside unit/integration tests, drop `--tests` and pass `-C instrument-coverage` (and doctest flags) through `RUSTDOCFLAGS` as well.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the rustc book URL resolves and matches the coverage flags and workflow above.

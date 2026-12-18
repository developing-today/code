# Rust `rustc -C target-cpu` and `-C target-feature`: Codegen and Portability

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track I (`I301`-`I303`)
- **Batch**: `21513-b229` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Introspection

`rustc` compiles for a conservative baseline CPU for each target triple so binaries run across older hardware in that architecture family. Two `-C` codegen flags override this baseline:

- **`-C target-cpu=<cpu>`**: Targets a specific microarchitecture (e.g., `x86-64-v3`, `znver4`, `apple-m2`, or `native` for the build host's exact CPU), enabling its instruction set and instruction-scheduling model.
- **`-C target-feature=+feat1,-feat2`**: Enables (`+`) or disables (`-`) individual target-specific features (e.g., `+avx2,+fma`, `+aes`, `+crt-static`).
- **Discovery**: Inspect valid values for any target triple with:
  ```bash
  rustc --print target-cpus
  rustc --print target-features
  rustc --print cfg -C target-cpu=x86-64-v3
  ```

## 2. Portability and SIGILL Hazards

- **`-C target-cpu=native` is host-specific**: Binaries built with `native` emit instructions supported by the CI/build machine and crash with `SIGILL` (illegal instruction) if deployed to older CPUs (for example, AVX-512 build runner deploying to AVX2-only worker nodes).
- **Fleet Baseline Targeting**: For heterogeneous x86_64 server fleets, prefer well-defined psABI levels such as `-C target-cpu=x86-64-v2` (SSE4.2/POPCNT) or `-C target-cpu=x86-64-v3` (AVX2/BMI2/FMA) rather than `native`.
- **Whole-Crate Scope**: `-C target-feature` applies to every function compiled in that crate (including `#[inline]` code and auto-vectorized loops), so gating only one call site with `is_x86_feature_detected!` does **not** protect a binary compiled globally with `-C target-feature=+avx2`.

## 3. Runtime Dispatch vs. Compile-Time Flags

When distributing portable binaries that still need SIMD acceleration on modern CPUs:

1. Keep the crate's global `-C target-cpu` at the portable baseline.
2. Annotate specialized hot kernels with `#[target_feature(enable = "avx2")]` (unsafe to call without verification).
3. Dispatch at runtime using `std::arch::is_x86_feature_detected!("avx2")` (or `is_aarch64_feature_detected!`), falling back to a scalar/baseline implementation when unavailable.

## 4. `crt-static` and Cargo Configuration

- `+crt-static` / `-crt-static` under `-C target-feature` controls static vs. dynamic C runtime linkage (commonly used on `x86_64-unknown-linux-musl` or `x86_64-pc-windows-msvc`).
- Configure per-target flags in `.cargo/config.toml` under `[target.<triple>].rustflags` (or `CARGO_ENCODED_RUSTFLAGS`) rather than global `RUSTFLAGS`, so proc-macros and host `build.rs` scripts are not inadvertently compiled with cross-target CPU flags.

## 5. Primary Sources

- The rustc book, Codegen Options (`target-cpu`, `target-feature`): https://doc.rust-lang.org/rustc/codegen-options/index.html
- The rustc book, Print Options (`target-cpus`, `target-features`): https://doc.rust-lang.org/rustc/command-line-arguments/print-options.html

# Research Supplement: Cargo `cargo bench` -- Profiles, Targets & Harnesses

- **Batch**: `21513-b171` (`code-producer-seat`)
- **Track / Cells**: Track I (`I223`-`I225`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo-bench(1)`](https://doc.rust-lang.org/cargo/commands/cargo-bench.html), covering how `cargo bench` compiles and executes Rust benchmarks under the `bench` profile, how target filtering and `--no-run` work, and how `libtest` vs custom benchmark harnesses (`harness = false`) receive CLI arguments.

## 2. Profile Selection & Debugging Benchmarks (`I223`)

- **Default `bench` profile**: `cargo bench` builds targets using Cargo's `bench` profile (which inherits optimized release-like settings suitable for performance measurement) and compiles with `--test` for targets using the default `libtest` harness.
- **Debugging with `--profile=debug`**: When diagnosing panics or unexpected behavior inside a benchmark binary, pass `--profile=debug` to build the benchmark with debug symbols and unoptimized codegen before stepping through it under a debugger.

## 3. Target Selection & Compile-Only Checks (`I224`)

- **Granular target filtering**: By default `cargo bench` builds and executes all benchmark-eligible targets in the package. Use `--bench <name>` to run a single `benches/` target, `--benches` to run all `[[bench]]` targets, `--lib` / `--bins` / `--examples` to scope to specific crate targets, and `--no-run` to verify that all benchmark targets compile cleanly in CI without spending time executing measurements.

## 4. `libtest` vs Custom Harnesses (`harness = false`) (`I225`)

- **Default `libtest` vs custom harnesses**: Each `[[bench]]` target uses either the built-in `libtest` harness (requiring nightly `#[bench]`) or a custom harness (such as Criterion or Divan) enabled by setting `harness = false` in `Cargo.toml`.
- **Argument forwarding after `--`**: Arguments placed after `--` are forwarded directly to the compiled benchmark executable (either `libtest` or the custom harness). For `libtest` options, run `cargo bench -- --help`; note that Cargo passes `--bench` to the test binary when invoking `libtest`, and custom harnesses must accept or ignore `--bench` when invoked via `cargo bench`.

## 5. Actionable Engineering Takeaways

1. **Run `cargo bench --no-run` in standard CI**: Catches benchmark compilation regressions on every PR without noisy timing runs on shared runners.
2. **Use `harness = false` for stable-Rust benchmark suites**: Keeps performance suites compatible with stable toolchains while retaining `cargo bench --bench <name> -- <args>` ergonomics.
3. **Switch to `--profile=debug` when investigating benchmark failures**: Avoids inlined/optimized-out frames when running under `gdb` or `lldb`.

## 6. References

- [The Cargo Book: `cargo-bench(1)`](https://doc.rust-lang.org/cargo/commands/cargo-bench.html)

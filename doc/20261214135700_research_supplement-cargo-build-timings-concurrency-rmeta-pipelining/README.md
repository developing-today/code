# Research Supplement: Cargo `--timings` -- Build Concurrency & Pipelining Diagnostics

- **Batch**: `21513-b160` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I208`-`I210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Reporting build timings - The Cargo Book](https://doc.rust-lang.org/cargo/reference/timings.html) and [cargo build - The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-build.html), covering how Cargo's `--timings` flag records per-unit compilation durations and concurrency timelines to diagnose Rust workspace build bottlenecks.

## 2. Report Artifacts and Invocation (`I208`)

- **Command flag**: Passing `--timings` to `cargo build` (and related build commands such as `cargo check`, `cargo test`, `cargo rustc`, and `cargo bench`) tracks how long each compilation unit takes and samples concurrency over the life of the build.
- **Output files**: At the end of the build, Cargo writes `target/cargo-timings/cargo-timing.html` along with an additional timestamped HTML report so engineers can compare the latest run against previous builds.
- **Human-consumption contract**: The Cargo Book explicitly notes that these HTML reports are intended for human consumption only and do not constitute a stable machine-readable timing schema.

## 3. Reading Waterfall Charts & Pipelining (`I209`)

- **Critical-path identification**: The unit waterfall timeline exposes which crates serialize the dependency graph -- most commonly proc-macro crates, slow `build.rs` scripts, or monolithic library crates sitting in the middle of a workspace DAG.
- **Metadata vs. codegen pipelining**: When `rustc` emits crate metadata (`.rmeta`) before completing backend code generation, Cargo can launch dependent crates early; `--timings` makes the split between metadata emission and codegen visible so teams can see whether downstream crates are actually pipelining or stalling on proc-macros and link steps.

## 4. Concurrency Tracking & CI Bottleneck Triage (`I210`)

- **CPU utilization & job saturation**: The concurrency graph plots active compilation units and waiting units against wall-clock time, immediately revealing "long tail" builds where a single large binary or integration test target runs alone on 1 core while all other cores sit idle.
- **Targeted optimization levers**: Use `--timings` before and after splitting monolithic workspace crates, trimming heavy default features on shared dependencies, or auditing build scripts so improvements are measured rather than guessed.

## 5. Actionable Engineering & CI Takeaways

1. **Archive `target/cargo-timings/cargo-timing.html` on slow CI lanes**: Treat it as a first-line diagnostic artifact when workspace compile times regress.
2. **Do not build brittle parsers on top of `--timings` HTML**: Keep automated CI regression gates on structured metrics rather than scraping human-only HTML reports.
3. **Attack the narrow waist of the DAG first**: Focus crate-splitting and feature-pruning on units that block high fan-out downstream waves.

## 6. References

- [Reporting build timings - The Cargo Book](https://doc.rust-lang.org/cargo/reference/timings.html)
- [cargo build - The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-build.html)

# Cargo `--timings` Build Timing Reports

- **Batch**: `21513-b223` (`code-producer-seat`, Track I `I292`-`I294`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - The Cargo Book, _Build Timings & Unstable Features_ (`https://doc.rust-lang.org/beta/cargo/CHANGELOG.html`, `https://dokk.org/documentation/rust-cargo/0.59.0/reference/unstable.html`)

## 1. Purpose and Output Modes

Passing `--timings` to Cargo build commands (`cargo build --timings`, `cargo check --timings`, `cargo test --timings`) records per-unit compilation durations and job-concurrency telemetry over wall-clock time. By default, Cargo generates an interactive HTML report (`cargo-timing.html` plus a timestamped archive copy) in `target/cargo-timings/`. Nightly Cargo also supports `-Zsection-timings` to break down internal compiler sections and `--timings=html,json` for machine-readable CI telemetry.

## 2. Reading the Unit Graph

The primary timeline chart plots every Cargo compilation **unit** (a single `rustc` or `build.rs` invocation) along the horizontal time axis:

- **Unlocked dependency edges**: Hovering over a unit highlights the downstream units that became runnable as soon as that unit completed, exposing the build's true critical path.
- **Pipelined `rmeta` vs. codegen (lavender)**: For library crates, Cargo uses build pipelining so downstream crates can begin compiling as soon as `.rmeta` metadata is emitted while the dependency finishes codegen (highlighted in lavender). Binary targets do not display a separate codegen split.
- **Custom build scripts (orange)**: `build.rs` script executions are highlighted in orange; long `build.rs` steps frequently serialize downstream proc-macro or FFI crate subgraphs.

## 3. Reading the Concurrency Graph

The secondary chart tracks Cargo's job scheduling against host CPU utilization across three lines:

| Line         | Color | Meaning                                                 |
| ------------ | ----- | ------------------------------------------------------- |
| **Active**   | Green | Units currently executing under Cargo's jobserver       |
| **Waiting**  | Red   | Units ready to run but blocked on a free jobserver slot |
| **Inactive** | Blue  | Units still blocked waiting for upstream dependencies   |

Note that `rustc` coordinates internal parallel codegen units with Cargo through the POSIX/Windows **jobserver**, so total host CPU usage can remain high even when only a small number of Cargo units are active.

## 4. Practical Bottleneck Triage

1. **Wide Inactive plateau + thin Active tail**: A single monolithic crate or proc-macro is serializing the graph; split the bottleneck crate into a small interface crate plus implementation crates.
2. **Duplicate crate versions**: Inspect the unit table for the same crate compiled twice under different semver versions and unify versions via `cargo tree -d`.
3. **Feature bloat**: Trim unused default features on heavy transitive crates to shrink both `.rmeta` generation and lavender codegen tails.
4. **Combine with `--unit-graph`**: Pair `--timings` with `cargo build --unit-graph -Z unstable-options` when you need the exact static dependency DAG in JSON without running `rustc`.

- The Cargo Book, _Build Timings & Unstable Features_ (`https://doc.rust-lang.org/beta/cargo/CHANGELOG.html`, `https://dokk.org/documentation/rust-cargo/0.59.0/reference/unstable.html`)
  | Line | Color | Meaning |
  | --- | --- | --- |
  | **Active** | Green | Units currently executing under Cargo's jobserver |
  | **Waiting** | Red | Units ready to run but blocked on a free jobserver slot |
  | **Inactive** | Blue | Units still blocked waiting for upstream dependencies |

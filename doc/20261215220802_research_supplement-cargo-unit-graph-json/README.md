# Cargo `--unit-graph` JSON Dependency Graph

- **Batch**: `21513-b225` (`code-producer-seat`, Track I `I295`-`I297`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - The Cargo Book, _Unstable Features (`unit-graph`)_ (`https://doc.rust-lang.org/cargo/reference/unstable.html`)
  - Cargo Source, _`cargo/compiler/unit_graph.rs`_ (`https://docs.rs/cargo/latest/src/cargo/compiler/unit_graph.rs.html`)

## 1. Purpose and Invocation

`cargo <cmd> --unit-graph -Z unstable-options` (supported on build-oriented subcommands such as `cargo build`, `cargo check`, and `cargo test`) serializes Cargo's internal resolved compilation graph to stdout as JSON and exits immediately without invoking `rustc`.

Unlike `cargo metadata` (which describes package-level manifests and resolved package dependencies) or `cargo tree` (which renders a human-readable package/feature view), `--unit-graph` exposes the **exact compiler-invocation DAG** after target selection, profile application, feature unification, host vs. target splitting (e.g., proc-macros and `build.rs` scripts), and build-script execution edges.

## 2. Top-Level JSON Schema (`unit_graph.rs`)

The emitted JSON object contains three top-level fields:

- **`version`**: Schema version integer (`VERSION` in `cargo/compiler/unit_graph.rs`).
- **`units`**: Ordered array of serialized compilation units. Each unit carries its `pkg_id`, `target` (kind, crate types, name, src path), `profile`, `platform` (host vs. target triple), `mode` (e.g., `build`, `run-custom-build`, `check`, `test`), resolved `features`, and a `dependencies` list.
- **`roots`**: Array of integer indices into `units` identifying the top-level requested compilation units.

Each entry in a unit's `dependencies` array (`SerializedUnitDep`) references another node by `index` into `units` and records `extern_crate_name`. When nightly features are active, Cargo also populates optional dependency-edge flags: `public`, `noprelude`, and `nounused`.

## 3. Practical Build-System and CI Use Cases

1. **External build-system integration (Nix / Bazel / Buck2)**: Tools like `cargo-dyndrv` consume `--unit-graph` to translate Cargo's resolved feature and target split into fine-grained, per-unit hermetic build derivations without re-implementing Cargo's feature resolver.
2. **Duplicate-unit and host/target split auditing**: Inspecting `units` reveals exactly when a crate is compiled multiple times (for example, once for the host proc-macro target and once for the cross-compilation target, or with divergent feature sets).
3. **Static critical-path analysis**: Combining `--unit-graph` with `--timings` separates static graph structure from runtime `rustc` execution noise.

## 4. Stability Guardrail

`--unit-graph` remains an unstable option requiring `-Z unstable-options` (and nightly Cargo). Always assert the top-level `version` field in downstream parsers and treat optional nightly-only fields (`public`, `noprelude`, `nounused`) as nullable.
  - The Cargo Book, *Unstable Features (`unit-graph`)* (`https://doc.rust-lang.org/cargo/reference/unstable.html`)
  - Cargo Source, *`cargo/compiler/unit_graph.rs`* (`https://docs.rs/cargo/latest/src/cargo/compiler/unit_graph.rs.html`)

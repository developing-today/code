# Research Supplement: `cargo tree` -- Duplicates, Reverse Dependencies & Edge/Feature Diagnostics

- **Batch**: `21513-b110` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I142`-`I144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes dependency-graph inspection and feature-unification debugging flags in `cargo tree` from [`cargo tree` -- The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-tree.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Core Diagnostic Flags

- **`-d` / `--duplicates`**: Displays only dependencies that appear in multiple semver-incompatible versions (e.g., `1.0.0` and `2.0.0`) within the graph, and automatically implies `--invert` so each duplicate version traces back to the crates pulling it in. Combining with `-p <pkg>` scopes duplicate detection to a single package's subtree.
- **`-i <spec>` / `--invert <spec>`**: Inverts the dependency graph to show reverse dependencies -- every path explaining why `<spec>` is present in the build.
- **`-e <kinds>` / `--edges <kinds>`**: Filters displayed edge kinds via a comma-separated list (`all`, `normal`, `build`, `dev`, `features`, `no-normal`, `no-build`, `no-dev`, `no-proc-macro`).
- **Feature Attribution (`cargo tree -e features -i <crate>`)**: Traces the exact chain of upstream crates and features enabling each feature flag on `<crate>`.

### 2.2 De-Duplication (`(*)`) & Build-Graph Fidelity

- **De-Duplication Marker**: When a package's subtree has already been printed earlier in the output, subsequent occurrences append `(*)` and omit repeating its children; pass `--no-dedupe` when full repeated paths are needed for cross-referencing.
- **Approximating `cargo build` vs `cargo test`**: By default, `cargo tree` includes `dev-dependencies`, which can unify extra features not present in a production build. Use `cargo tree -e normal,build` (or `-e no-dev`) to inspect the production build graph, and `--depth workspace` to show only workspace-member dependencies.
- **Custom Formatting & Offline Use**: `--format "{p} {f}"` prints each package alongside its active features; `--offline` prevents network access in CI or air-gapped environments.

## 3. Architecture & Operational Guardrails

| Hazard                                                                  | Root Cause                                                                | Guardrail                                                                                                                       |
| ----------------------------------------------------------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Bloated binaries and slow compile times from duplicate crate versions   | Transitive dependencies pin incompatible semver majors of the same crate  | Run `cargo tree -d` in CI or release audits to locate and align older duplicate dependents                                      |
| Misdiagnosing production feature flags from default `cargo tree` output | Default `cargo tree` merges `[dev-dependencies]` into the displayed graph | Inspect production builds with `cargo tree -e normal,build` and trace surprise features via `cargo tree -e features -i <crate>` |
| Missing reverse-dependency paths hidden behind `(*)`                    | Default de-duplication suppresses repeated subtrees                       | Add `--no-dedupe` when auditing every path into a sensitive or duplicate dependency                                             |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [`cargo tree` -- The Cargo Book](https://doc.rust-lang.org/cargo/commands/cargo-tree.html)

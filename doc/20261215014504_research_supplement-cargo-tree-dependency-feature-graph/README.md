# Research Supplement: Cargo `cargo tree` -- Dependency & Feature Graph Diagnostics

- **Batch**: `21513-b184` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I241`-`I243`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo tree`](https://doc.rust-lang.org/cargo/commands/cargo-tree.html) and [The Cargo Book: Dependency Resolution](https://doc.rust-lang.org/cargo/reference/resolver.html), covering reverse-dependency inversion, duplicate-version auditing, and feature-unification debugging.

## 2. Detecting Duplicate Crates & Inverting the Graph (`I241`)

- **Duplicate detection (`-d` / `--duplicates`)**: Displays only dependencies that appear in multiple SemVer-incompatible versions (for example, `1.0.0` and `2.0.0`) and automatically implies `--invert`. Combining `-d` with `-p <pkg>` scopes the audit to a single package's subtree, pinpointing crates that inflate compile times and binary sizes.
- **Reverse dependency lookup (`-i <spec>` / `--invert <spec>`)**: Inverts the dependency graph rooted at `<spec>` to show every ancestor crate that pulls it in.
- **Deduplication markers (`(*)`)**: By default, repeated subtrees are collapsed with `(*)` after their first appearance; pass `--no-dedupe` to expand every occurrence when tracing full paths.

## 3. Edge Filtering & Feature Unification Tracing (`I242`)

- **Granular `--edges` (`-e`) kinds**: Accepts comma-separated values `all`, `normal`, `build`, `dev`, `features`, plus exclusion filters `no-normal`, `no-build`, and `no-dev`.
- **Explaining why a feature is enabled**: Running `cargo tree -e features -i <crate>` displays feature nodes alongside crate edges, tracing the exact chain from workspace root or command-line flags (`--features` / `--all-features`) to the activated feature on `<crate>`.
- **Custom output formatting**: `--format "{p} {f}"` prints each package alongside its active feature set for compact machine-grepable audits.

## 4. Workspace-Wide & Cross-Target Audits (`I243`)

- **Cross-platform coverage**: Combining `--workspace --target all --all-features` with `--duplicates` or `--edges features --invert <crate>` exposes platform-specific (`cfg(...)`) dependency edges and feature unifications that a single-host `cargo tree` invocation would miss.

## 5. Actionable Engineering Takeaways

1. **Run `cargo tree -e no-dev --duplicates` before releases**: Separates production-binary duplicate crates from test-only `dev-dependencies` so build-time optimization focuses on shipped code.
2. **Use `cargo tree -e features -i <crate>` to debug unintended `std` or heavy feature activation**: Pinpoints which transitive crate failed to set `default-features = false` in `no_std` or minimal builds.
3. **Include `--target all` in CI dependency checks**: Catches Windows/macOS/Linux-specific duplicate versions or unwanted feature edges early.

## 6. References

- [The Cargo Book: `cargo tree` Command Reference](https://doc.rust-lang.org/cargo/commands/cargo-tree.html)
- [The Cargo Book: Dependency Resolution (`cargo tree` workspace/target patterns)](https://doc.rust-lang.org/cargo/reference/resolver.html)

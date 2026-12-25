# Research Supplement: `cargo update` -- Targeted `Cargo.lock` Resolution & Determinism

- **Batch**: `21513-b166` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I217`-`I219`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo update`](https://doc.rust-lang.org/cargo/commands/cargo-update.html), detailing how `cargo update` updates `Cargo.lock` globally vs conservatively per package `SPEC`, how `--recursive` and `--precise` interact, and how `--workspace`, `--dry-run`, and `--locked`/`--offline`/`--frozen` govern reproducible dependency workflows.

## 2. Conservative Scoped Updates vs Full Refresh (`I217`)

- **Unscoped vs scoped behavior**: Running bare `cargo update` refreshes every dependency in `Cargo.lock` to the latest compatible version (creating `Cargo.lock` if absent). Passing one or more package specs (`cargo update foo bar`) triggers a _conservative update_: only the named `SPEC` is updated, its transitive dependencies move only if required to satisfy the updated `SPEC`, and all unrelated crates remain locked at their current versions.
- **Workspace-only sync (`-w` / `--workspace`)**: Updates only packages defined inside the workspace (plus any newly added dependencies not yet present in `Cargo.lock`), ideal after bumping internal workspace crate versions in `Cargo.toml` without disturbing third-party pins.

## 3. `--recursive`, `--precise`, and `--dry-run` (`I218`)

- **`--recursive`**: Combined with a package `SPEC`, forces transitive dependencies of `SPEC` to update alongside it. Cannot be combined with `--precise`.
- **`--precise <version|git-rev>`**: Pins a named package in `Cargo.lock` to an exact semver version (`cargo update foo --precise 1.2.3`) or a git revision (commit SHA or tag) for git dependencies. Cargo even permits targeting a yanked crate version when explicitly named via `--precise` (though discouraged).
- **`--dry-run`**: Prints the exact lockfile version transitions that would occur without modifying `Cargo.lock`, making it safe to audit upgrades before committing.

## 4. CI Determinism & Offline Flags (`I219`)

- **`--locked`**: Asserts that `Cargo.lock` exists and requires zero resolution changes; Cargo exits with an error if the lockfile is missing or would be altered -- essential in CI pipelines.
- **`--offline` & `--frozen`**: `--offline` blocks all network access and restricts resolution to locally downloaded crates (paired with prior `cargo fetch`); `--frozen` combines `--locked` and `--offline`.
- **`--ignore-rust-version`**: Bypasses `rust-version` MSRV checks during resolution when testing or auditing lockfile updates across toolchains.

## 5. Actionable Engineering Takeaways

1. **Default to scoped updates with `--dry-run`**: Review `cargo update <crate> --dry-run` before rewriting `Cargo.lock` to minimize diff churn and regression blast radius.
2. **Use `--precise` for surgical security pins or bisecting**: Pin a single transitive crate to an exact patch version or git SHA without relaxing `Cargo.toml` version ranges.
3. **Use `-w` after workspace version bumps**: Keep third-party lockfile entries untouched while refreshing internal crate versions.

## 6. References

- [The Cargo Book: `cargo update`](https://doc.rust-lang.org/cargo/commands/cargo-update.html)
- **Unscoped vs scoped behavior**: Running bare `cargo update` refreshes every dependency in `Cargo.lock` to the latest compatible version (creating `Cargo.lock` if absent). Passing one or more package specs (`cargo update foo bar`) triggers a *conservative update*: only the named `SPEC` is updated, its transitive dependencies move only if required to satisfy the updated `SPEC`, and all unrelated crates remain locked at their current versions.

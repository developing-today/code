# Research Supplement: Cargo `cargo report future-incompatibilities` & RFC 2834

- **Batch**: `21513-b189` (`code-producer-seat`)
- **Track / Cells**: Track I (`I247`-`I249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo report future-incompatibilities`](https://doc.rust-lang.org/cargo/commands/cargo-report-future-incompatibilities.html), [The Cargo Book: Future Incompat Report](https://doc.rust-lang.org/cargo/reference/future-incompat-report.html), [Rust RFC 2834 (`cargo-report-future-incompat`)](https://rust-lang.github.io/rfcs/2834-cargo-report-future-incompat.html), and [rust-lang/cargo#16400](https://github.com/rust-lang/cargo/issues/16400), detailing how Cargo surfaces breaking compiler-soundness lints inside transitive dependencies.

## 2. Bypassing `--cap-lints=allow` Without Breaking Builds (`I247`)

- **Why normal lints stay hidden in dependencies**: Cargo invokes `rustc` with `--cap-lints=allow` for non-path upstream dependencies so ordinary deprecation or style warnings in third-party crates do not break downstream builds.
- **Dedicated future-incompatibility reporting channel**: Under RFC 2834, Cargo enables `rustc`'s future-incompatibility checking mode alongside `--cap-lints=allow` and captures structured JSON diagnostic summaries (`--error-format=json`). Crucially, emitting a future-incompatibility report does **not** fail a build even when `-Dwarnings` is set -- it alerts developers proactively when a dependency relies on a compiler bug or soundness hole slated to become a hard error in a future Rust release.

## 3. Caching Reports & Inspecting Packages (`I248`)

- **On-disk persistence in `target/`**: Cargo records future-incompatibility reports inside `target/` so subsequent incremental rebuilds of the root crate can still surface the alert without recompiling unchanged upstream dependencies.
- **CLI inspection commands**:
  - `cargo report future-incompatibilities` (or `cargo report future-incompat`, optionally with `--id <N>` printed in the build notice) displays the stored report.
  - `cargo report future-incompat --package <spec>` (e.g., `-p my-dep@0.0.1`) scopes the output to a single dependency.
  - Passing `--future-incompat-report` on a build command prints the detailed diagnostics immediately instead of waiting for a separate `cargo report` invocation.

## 4. Remediation Workflow & Edition Distinction (`I249`)

- **Hard errors outside editions**: As noted in [rust-lang/cargo#16400](https://github.com/rust-lang/cargo/issues/16400), future-incompatibility reports typically cover soundness fixes or bug-dependent code that will become hard errors across _all_ editions in a future Rust version (unlike ordinary edition-scoped syntax changes).
- **Standard triage path**: First run `cargo update` to pull a patched version of the flagged transitive crate; if the dependency is unmaintained or pinned by an intermediate crate, inspect the exact lint via `cargo report future-incompat -p <crate>` and track or vendor an upstream fix before the target Rust release lands.

## 5. Actionable Engineering Takeaways

1. **Run `cargo report future-incompatibilities` in periodic maintenance CI jobs**: Catches impending transitive dependency breakage months before a toolchain upgrade turns the lint into a hard error.
2. **Pass `--future-incompat-report` in ephemeral CI containers**: Because `target/` is often discarded between CI runs, printing the report inline avoids losing the `--id` artifact.
3. **Prioritize `cargo update` over suppressing alerts**: Future-incompatibility lints cannot be silenced permanently once `rustc` promotes them to hard errors.

## 6. References

- [The Cargo Book: `cargo report future-incompatibilities`](https://doc.rust-lang.org/cargo/commands/cargo-report-future-incompatibilities.html)
- [The Cargo Book: Future Incompat Report](https://doc.rust-lang.org/cargo/reference/future-incompat-report.html)
- [Rust RFC 2834: `cargo-report-future-incompat`](https://rust-lang.github.io/rfcs/2834-cargo-report-future-incompat.html)
- [rust-lang/cargo#16400: Future Incompatibility Report Diagnostics Context](https://github.com/rust-lang/cargo/issues/16400)
- **Hard errors outside editions**: As noted in [rust-lang/cargo#16400](https://github.com/rust-lang/cargo/issues/16400), future-incompatibility reports typically cover soundness fixes or bug-dependent code that will become hard errors across *all* editions in a future Rust version (unlike ordinary edition-scoped syntax changes).

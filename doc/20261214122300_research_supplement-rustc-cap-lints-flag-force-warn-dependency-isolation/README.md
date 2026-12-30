# Research Supplement: `rustc` `--cap-lints` & `--force-warn` -- Lint Ceilings and Dependency Isolation

- **Batch**: `21513-b157` (`code-producer-seat`)
- **Track / Cells**: Track I (`I205`-`I207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The `rustc` Book: Lint Levels](https://doc.rust-lang.org/rustc/lints/levels.html), focusing on the `--cap-lints` command-line ceiling, how Cargo uses it to isolate downstream builds from upstream dependency lint failures, and how `--force-warn` interacts with `--cap-lints allow`.

## 2. `--cap-lints` Ceiling Semantics (`I205`)

`rustc` evaluates lint levels across source attributes (`#[allow(...)]`, `#![warn(...)]`, `#![deny(...)]`, `#![forbid(...)]`) and CLI flags (`-A`, `-W`, `-D`, `-F`, `--force-warn`, `--cap-lints`):

- **Hard ceiling on severity**: Passing `--cap-lints LEVEL` (where `LEVEL` is `allow`, `warn`, `deny`, or `forbid`) caps every lint's effective severity at `LEVEL` regardless of stricter in-source attributes or earlier flags. For example, `--cap-lints warn` downgrades `#![deny(warnings)]` and `#![forbid(...)]` to warnings, while `--cap-lints allow` suppresses warnings and lint errors alike.
- **No promotion**: `--cap-lints` only lowers severities that exceed the cap; it never raises an `allow` lint to `warn` or `deny`.

## 3. Cargo Dependency Isolation (`I206`)

- **Why dependencies do not break on compiler upgrades**: When Cargo compiles non-path/registry dependencies, it passes `--cap-lints allow` to `rustc`. Even if an upstream crate contains `#![deny(warnings)]` and a newer Rust compiler adds a new lint, downstream builds continue compiling cleanly instead of failing inside third-party code.
- **Workspace / local crates remain uncapped**: Local workspace members are compiled without `--cap-lints allow`, so `#![deny(...)]` and `-D` flags in `RUSTFLAGS` still fail local CI builds as intended.

## 4. `--force-warn` Exemption and CI Hazards (`I207`)

- **`--force-warn` bypasses `--cap-lints allow`**: Per the `rustc` book, `--cap-lints allow` does **not** override lints marked with `--force-warn`. This allows toolchain and CI operators to surface critical future-incompatibility or migration warnings even across capped crates without turning them into hard errors.
- **CI `RUSTFLAGS` caution**: Setting global `RUSTFLAGS="-D warnings"` applies to local targets and build scripts, whereas passing `--cap-lints warn` can be used in diagnostic or crater-style runs to audit all warnings without aborting compilation.

## 5. Actionable Engineering & Lint Takeaways

1. **Avoid `#![deny(warnings)]` in library crate roots**: Cargo's `--cap-lints allow` protects registry consumers, but local path/workspace consumers and tests still break on every compiler upgrade; enforce `-D warnings` in CI via `RUSTFLAGS` or `[lints]` instead.
2. **Use `--force-warn <lint>` when auditing capped builds**: Remember `--cap-lints allow` does not silence `--force-warn`, making it the right tool for non-fatal migration telemetry.
3. **Use `--cap-lints warn` for non-blocking full-workspace lint sweeps**: Collect every diagnostic in a single compiler pass without stopping on the first denied crate.

## 6. References

- [The `rustc` Book: Lint Levels (`--cap-lints`, `--force-warn`, and Priority)](https://doc.rust-lang.org/rustc/lints/levels.html)

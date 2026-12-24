# Research Supplement: Cargo `cargo install` -- Binary Roots, Lockfiles & Tracking

- **Batch**: `21513-b169` (`code-producer-seat`)
- **Track / Cells**: Track I (`I220`-`I222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [The Cargo Book: `cargo-install(1)`](https://doc.rust-lang.org/cargo/commands/cargo-install.html), detailing how `cargo install` builds and installs Rust executable crates (`[[bin]]` targets, or `[[example]]` targets when requested), resolves installation root directories and user-level configuration, enforces lockfile reproducibility, and tracks installed binaries.

## 2. Installation Root Precedence & Config Scope (`I220`)

- **Binary installation root precedence**: `cargo install` installs compiled executables into `<root>/bin`, resolving `<root>` in strict precedence order:
  1. `--root <dir>` CLI flag
  2. `CARGO_INSTALL_ROOT` environment variable
  3. `install.root` key in Cargo configuration
  4. `CARGO_HOME` environment variable
  5. `$HOME/.cargo` default fallback
- **User/system config scope**: Unlike project-scoped Cargo commands, `cargo install` operates at the user/system level and reads configuration from `$CARGO_HOME/config.toml` rather than a local directory's `.cargo/config.toml`, unless installing a local crate via `--path <PATH>`.

## 3. Lockfile Semantics & Reinstall Triggers (`I221`)

- **Packaged `Cargo.lock` vs `--locked`**: When installing a published crate, Cargo uses the packaged `Cargo.lock` by default if one is present (packages published with Cargo versions older than 1.37 do not include a `Cargo.lock`). Passing `--locked` asserts that a `Cargo.lock` exists and remains unchanged during dependency resolution, erroring if it is missing or needs updates.
- **Automatic reinstall detection**: Re-running `cargo install` for an already-installed crate automatically rebuilds and reinstalls it when any of the following changed: package version or source, set of installed binary names, chosen Cargo features, `--profile`, or `--target`. Use `--list` to inspect currently tracked installations, `--bin` to restrict which binaries are built, and `--offline`, `--ignore-rust-version`, or `--keep-going` as needed for CI or multi-crate installs.

## 4. Metadata Tracking vs `--no-track` (`I222`)

- **Install-root metadata tracking**: By default, Cargo records installed package metadata inside the installation root directory to power `--list`, automatic reinstall checks, and concurrent installation protection.
- **Trade-offs of `--no-track`**: Passing `--no-track` omits writing metadata tracking files (useful when packaging binaries into immutable container layers or distribution roots). However, `--no-track` refuses to overwrite an existing binary unless `--force` is also supplied and disables Cargo's concurrent-install lock protection for that root.

## 5. Actionable Engineering Takeaways

1. **Always pass `--locked` in CI and developer setup scripts**: Guarantees the installed CLI tool builds against the exact dependency graph tested by its publisher rather than resolving newer semver-compatible crates.
2. **Pin `--root` explicitly in containerized or hermetic builds**: Prevents accidental leakage from `CARGO_HOME` or ambient user `$HOME/.cargo/config.toml` settings.
3. **Avoid `--no-track` in shared mutable `$CARGO_HOME/bin` directories**: Without tracking metadata, concurrent installs can race and future upgrades require manual `--force` overrides.

## 6. References

- [The Cargo Book: `cargo-install(1)`](https://doc.rust-lang.org/cargo/commands/cargo-install.html)

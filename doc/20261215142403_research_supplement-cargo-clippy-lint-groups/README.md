# Cargo `cargo clippy`: Lint Groups, Severity Levels, `clippy.toml` Test Overrides, and CI Gating

- **Batch**: `21513-b209` (Track I, items `I274`-`I276`)
- **Refs**: `developing-today/code#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Rust Clippy Repository -- `rust-lang/rust-clippy`](https://github.com/rust-lang/rust-clippy)
  - [Testing Handbook -- Rust Static Analysis (`cargo clippy`)](https://appsec.guide/docs/languages/rust/static-analysis/)

## 1. Lint Group Taxonomy and Severity Levels (`I274`)

`cargo clippy` runs Rust's official static-analysis lint suite over Cargo targets, organizing lints into orthogonal groups and severity levels:

- **Severity levels**:
  - `allow` (`-A`): Suppresses diagnostics for the lint or group.
  - `warn` (`-W`): Emits diagnostics to stderr without failing the build.
  - `deny` (`-D`): Promotes diagnostics to hard errors with a non-zero exit status for CI enforcement.
- **Opt-in strictness groups**: Beyond the default lint set, teams selectively enable `clippy::pedantic` (stricter idiomatic checks), `clippy::nursery` (newer lints still under stabilization), and individual lints from `clippy::restriction` (opinionated constraints intended for opt-in selection rather than enabling as a whole group).

## 2. Target Coverage and `clippy.toml` Test Exemptions (`I275`)

- **Command-line flag separation**: Pass Clippy/rustc lint flags after `--`, for example `cargo clippy --all-targets -- -D warnings` or `cargo clippy -- -W clippy::pedantic -W clippy::nursery`.
- **Automatic fixes**: `cargo clippy --fix` applies machine-applicable suggestions (with `--allow-dirty` when running on a modified working tree).
- **Test-code ergonomics**: When enabling strict panic/unwrap restriction lints in production code, configure `clippy.toml` with `allow-expect-in-tests = true`, `allow-panic-in-tests = true`, and `allow-unwrap-in-tests = true` so unit tests remain readable without sprinkling `#[allow(...)]` attributes.

## 3. Machine-Readable CI Output (`I276`)

- `cargo clippy --message-format=json` emits structured compiler diagnostics suitable for downstream pipelines (for example, piping into `clippy-sarif` to upload SARIF code-scanning reports).
- Prefer localized `#[allow(clippy::<lint>)]` with a brief justification comment over disabling an entire group globally when an intentional exception is required.

## 4. CI Integration Checklist

- Run `cargo clippy --all-targets -- -D warnings` on the pinned toolchain to cover binaries, libraries, examples, benchmarks, and tests consistently.
- Selectively adopt `clippy::restriction` lints individually rather than `-W clippy::restriction` to avoid mutually contradictory rules.

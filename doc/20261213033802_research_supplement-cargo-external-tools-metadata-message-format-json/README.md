# Research Supplement: Cargo External Tools -- `cargo metadata`, `--message-format=json` & `package.metadata`

- **Batch**: `21513-b92` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I118`-`I120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Cargo's official integration interfaces for third-party tooling, IDEs, and custom subcommands from [External Tools -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/external-tools.html) and [The Manifest Format -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/manifest.html). It covers `cargo metadata` versioning, `--message-format=json` stream parsing rules, why custom subcommands shell out via `$CARGO` instead of linking the `cargo` crate, and `[package.metadata]` configuration storage.

## 2. Primary Specification & Grounded Mechanics

### 2.1 `cargo metadata` & Explicit `--format-version`

`cargo metadata` emits workspace layout, package manifests, target definitions, and the resolved dependency graph as stable, versioned JSON:

- **Pin `--format-version`**: Callers should **always** pass `--format-version 1` explicitly to prevent forward-incompatibility breaks if a future Cargo release changes the default schema version.
- **Rust Parsing**: Tools written in Rust should prefer the community `cargo_metadata` crate rather than hand-rolling partial JSON decoders.

### 2.2 `--message-format=json` Build Event Stream

Passing `--message-format=json` to Cargo build/check/test invocations emits newline-delimited JSON objects to `stdout`:

- **`reason` Field**: Distinguishes message kinds -- compiler diagnostics (errors/warnings), produced build artifacts, and build script outputs (such as native library linkage results).
- **`package_id` Field**: Uniquely identifies each package and can be passed directly back to Cargo via `--package <package_id>`.
- **Non-JSON Line Filtering**: `--message-format=json` only controls Cargo and `rustc` output; it **cannot** suppress arbitrary `stdout` printed by procedural macros or binaries executed under `cargo run`. Robust parsers must ignore lines that do not begin with `{`.

### 2.3 Custom Subcommands & `[package.metadata]`

- **Use `$CARGO`, Do Not Link `cargo` as a Library**: Custom subcommands (`cargo-<name>`) should invoke Cargo via the `CARGO` environment variable. Linking the `cargo` crate directly as a Rust library is discouraged because its internal API is unstable (may break without deprecation) and the linked library version can drift from the user's installed `cargo` binary.
- **`[package.metadata.<tool>]`**: Cargo ignores unknown keys inside `[package.metadata]` and `[workspace.metadata]` and passes them through verbatim in `cargo metadata` JSON (for example, `[package.metadata.docs.rs]`), giving external tools a warning-free home for manifest-level settings.

## 3. Tooling Integration Guardrails

| Hazard                                                | Root Cause                                                 | Guardrail                                                                                  |
| ----------------------------------------------------- | ---------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| Silent schema breakage on Cargo upgrades              | Calling `cargo metadata` without `--format-version`        | Always pass `--format-version 1` explicitly                                                |
| JSON parser crashes during `cargo check`/`run`        | Proc-macros or user binaries write plain text to `stdout`  | Filter `stdout` lines and parse only lines starting with `{`                               |
| Brittle builds and version skew in custom subcommands | Linking the `cargo` crate directly instead of shelling out | Invoke the binary at `$CARGO` and consume `cargo metadata` / `--message-format=json`       |
| Cargo unused-key warnings for tool config             | Placing custom keys at top level of `Cargo.toml`           | Namespace tool settings under `[package.metadata.<tool>]` or `[workspace.metadata.<tool>]` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [External Tools -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/external-tools.html)
- [The Manifest Format -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/manifest.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent schema breakage on Cargo upgrades | Calling `cargo metadata` without `--format-version` | Always pass `--format-version 1` explicitly |
  | JSON parser crashes during `cargo check`/`run` | Proc-macros or user binaries write plain text to `stdout` | Filter `stdout` lines and parse only lines starting with `{` |
  | Brittle builds and version skew in custom subcommands | Linking the `cargo` crate directly instead of shelling out | Invoke the binary at `$CARGO` and consume `cargo metadata` / `--message-format=json` |
  | Cargo unused-key warnings for tool config | Placing custom keys at top level of `Cargo.toml` | Namespace tool settings under `[package.metadata.<tool>]` or `[workspace.metadata.<tool>]` |

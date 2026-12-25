# Track I Research Supplement: Cargo `cargo verify-project`

- **Cells**: `I268`, `I269`, `I270`
- **Batch**: `21513-b205` (`code-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Purpose and Machine-Readable Output Contract (I268)

`cargo verify-project` parses the local `Cargo.toml` manifest (and workspace structure) to verify syntactic and schema validity without compiling crates, emitting a single JSON object on stdout:

- **Valid Workspace / Manifest**: Prints `{"success":"true"}` (note that `"true"` is encoded as a JSON string, not a JSON boolean) and exits with status `0`.
- **Invalid Workspace / Manifest**: Prints `{"invalid":"<human-readable error message>"}` and exits with status `1`.

Because the stdout format is stable JSON, tooling and pre-commit checks can inspect manifest health without scraping unstructured Cargo stderr logs.

## 2. Manifest Discovery and Determinism Flags (I269)

- **`--manifest-path <PATH>`**: Validates an explicit `Cargo.toml` rather than walking upward from the current working directory.
- **`--locked` / `--frozen` / `--offline`**:
  - `--locked` asserts that `Cargo.lock` exists and matches the manifest without modification.
  - `--frozen` enforces `--locked` plus forbids any network access.
  - `--offline` restricts Cargo to locally cached crates and index data without network calls.
- **`--config KEY=VALUE` / `+toolchain`**: Allows overriding Cargo configuration keys or selecting a rustup toolchain during verification.

## 3. Scope Boundaries vs. Other Cargo Inspection Commands (I270)

- **`cargo verify-project` vs. `cargo metadata`**: `verify-project` validates manifest/workspace correctness with minimal output; `cargo metadata` resolves and dumps the full dependency graph (and can be combined with `--no-deps` for faster local package inspection).
- **`cargo verify-project` vs. `cargo locate-project`**: `locate-project` only discovers and prints the path to `Cargo.toml` (`{"root":"..."}`) without performing full manifest validation.
- **Plumbing Context**: In Cargo's plumbing roadmap (`rust-lang/goals#264`), `cargo verify-project` represents a disk-manifest-oriented check distinct from full build-graph resolution.

## Sources

- The Cargo Book, _`cargo verify-project`_: https://doc.rust-lang.org/cargo/commands/cargo-verify-project.html
- Rust Project Goals, _Prototype a new set of Cargo "plumbing" commands_: https://goals.rust-lang.org/2025h1/cargo-plumbing.html
- The Cargo Book, *`cargo verify-project`*: https://doc.rust-lang.org/cargo/commands/cargo-verify-project.html
- Rust Project Goals, *Prototype a new set of Cargo "plumbing" commands*: https://goals.rust-lang.org/2025h1/cargo-plumbing.html

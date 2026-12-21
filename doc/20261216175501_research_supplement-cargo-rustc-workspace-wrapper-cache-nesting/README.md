# Research Supplement: Cargo `build.rustc-workspace-wrapper` and `RUSTC_WORKSPACE_WRAPPER`

- **Track / Cells**: Track I (`I343`-`I345`)
- **Batch**: `21513-b261`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

Cargo provides two distinct compiler-wrapper hooks: `build.rustc-wrapper` (`RUSTC_WRAPPER`) and `build.rustc-workspace-wrapper` (`RUSTC_WORKSPACE_WRAPPER`). Whereas `RUSTC_WRAPPER` wraps every `rustc` invocation across the entire dependency graph (ideal for build caches such as `sccache`), `RUSTC_WORKSPACE_WRAPPER` wraps **only workspace member crates** (or the single package in a non-workspace project) and incorporates the wrapper path into Cargo's artifact filename hash. This allows static analyzers and linters such as `cargo clippy` or custom compiler drivers to share compiled dependency artifacts with `cargo check` while keeping workspace-member outputs isolated.

## 2. Core Semantics and Precedence

1. **Configuration and Environment Variables**:
   - Config key: `build.rustc-workspace-wrapper` (string program path, default none).
   - Environment variables: `CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER` or `RUSTC_WORKSPACE_WRAPPER`.
   - Setting `RUSTC_WORKSPACE_WRAPPER=""` (empty string) explicitly overrides any configured wrapper and resets Cargo to invoke `rustc` directly for workspace members.
2. **Invocation Convention and Wrapper Nesting**:
   - Cargo executes the wrapper with the full `rustc` command-line arguments, where the first argument (`argv[1]`) is the path to the underlying `rustc` binary.
   - When **both** `RUSTC_WRAPPER` and `RUSTC_WORKSPACE_WRAPPER` are set, Cargo nests them in deterministic order for workspace members:
     - `$RUSTC_WRAPPER $RUSTC_WORKSPACE_WRAPPER $RUSTC <args...>`
   - Non-workspace dependencies still invoke `$RUSTC_WRAPPER $RUSTC <args...>`, avoiding unnecessary cache misses or linting overhead on third-party crates.
3. **Cache Isolation via Filename Hashing**:
   - Cargo hashes the workspace wrapper path into the artifact metadata/filename hash for workspace members. Consequently, running `cargo check` followed by `cargo clippy` (which uses `clippy-driver` as the workspace wrapper) reuses all compiled dependency `.rmeta`/`.rlib` artifacts while caching workspace-member outputs separately without thrashing.

## 3. Operational Limitations and Tooling Notes

- **No Inline Arguments**: The config/env value is a program path only; Cargo does not split extra CLI arguments out of `RUSTC_WORKSPACE_WRAPPER`. Tools that need wrapper-mode flags must either dispatch via a dedicated driver binary or read their own environment variables.
- **Workspace-Wide Scope**: `RUSTC_WORKSPACE_WRAPPER` applies to all workspace members built during an invocation, not solely the `-p <pkg>` primary package; deny-level lints in a workspace path dependency can still fail `cargo clippy --fix -p <member>`.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216175501_research_supplement-cargo-rustc-workspace-wrapper-cache-nesting/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- The Cargo Book -- Environment Variables (`RUSTC_WORKSPACE_WRAPPER`): `https://doc.rust-lang.org/cargo/reference/environment-variables.html`
- The Cargo Book -- Configuration (`build.rustc-workspace-wrapper`): `https://doc.rust-lang.org/cargo/reference/config.html`
- Cargo tracking issue `#8143` (`RUSTC_WORKSPACE_WRAPPER` design and stabilization): `https://github.com/rust-lang/cargo/issues/8143`

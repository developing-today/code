# Research Supplement: Cargo `package.links` Manifest Key & Build-Script Metadata

- **Batch**: `21513-b88` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I112`-`I114`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement documents Cargo's `package.links` manifest key and `cargo::metadata=KEY=VALUE` build-script protocol for coordinating native C/C++ library linkage across Rust `-sys` crates and their direct dependents. It covers Cargo's single-crate-per-native-library resolver invariant, `DEP_<LINKS>_<KEY>` environment variable propagation, `.cargo/config.toml` build-script overrides, and common misconfiguration pitfalls.

## 2. Primary Specification & Grounded Mechanics

### 2.1 The `package.links` Manifest Key

Per [The Cargo Book -- Build Scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html?highlight=links), a crate wrapping a native library declares `links = "<libname>"` under `[package]` in `Cargo.toml`.

- **Resolver Uniqueness Invariant**: Cargo enforces that **at most one package** in the resolved dependency graph may declare a given `links` value. This prevents duplicate native symbol collisions and conflicting C ABI versions when two transitive dependencies pull in incompatible `-sys` crate major versions (for example, `openssl-sys 0.9` vs a hypothetical `openssl-sys 0.10`).
- **Placement Rule**: `links` MUST be set on the `-sys` crate that actually links or builds the native library, **not** on downstream consumer crates. Setting `links` on a consumer crate does not enable reading a dependency's metadata and instead claims ownership of that native library name.
- **Build-Script Requirement**: A package that specifies `links` MUST have a build script (`build.rs` or `package.build`), unless overridden via `.cargo/config.toml`.

### 2.2 `cargo::metadata` and `DEP_<LINKS>_<KEY>` Propagation

When a `-sys` crate with `links = "foo"` emits `cargo::metadata=KEY=VALUE` (or legacy `cargo:KEY=VALUE`) from its `build.rs`:

- **Direct Dependents Only**: Cargo exposes `DEP_FOO_<KEY>=VALUE` as an environment variable to the `build.rs` of **direct** dependents of that `-sys` crate (normalizing `-` to `_` and uppercasing both `<LINKS>` and `<KEY>`). Transitive dependents two or more hops away do **not** automatically receive `DEP_<LINKS>_*` unless an intermediate crate re-exports or forwards it.
- **Typical Payloads**: Include directories (`DEP_FOO_INCLUDE`), root build/install paths (`DEP_FOO_ROOT`), compiled static library paths, or detected C library version strings (`DEP_FOO_VERSION_NUMBER`) used by downstream `bindgen` or `cc` build scripts.
- **Unstable Generalization (`metabuild` / Any Build Script Metadata)**: As tracked in [The Cargo Book -- Unstable Features](https://doc.rust-lang.org/cargo/reference/unstable.html) (Cargo tracking issue `#14903`), unstable support allows any build script to emit `cargo::metadata=key=value` exposed as `CARGO_DEP_<dep>_<key>`, while crates with `links` receive both `DEP_<links>_<key>` and `CARGO_DEP_<dep>_<key>`.

### 2.3 Overriding Build Scripts via `.cargo/config.toml`

For hermetic, air-gapped, or distro-packaged builds, `.cargo/config.toml` supports `[target.<triple>.<links>]` tables:

- Specifying `rustc-link-lib`, `rustc-link-search`, `rustc-flags`, `rustc-cfg`, and arbitrary custom metadata keys under `[target.<triple>.<links>]` **completely bypasses** running the `-sys` crate's `build.rs`.
- Any custom key in that override table is forwarded directly to direct dependents as `DEP_<LINKS>_<KEY>`, enabling reproducible system-library injection without modifying upstream `Cargo.toml` files.

## 3. Operational Failure Modes & Guardrails

| Failure Mode                                                 | Root Cause                                                                                                    | Mitigation                                                                                                                      |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| Resolver failure: `multiple packages link to native library` | Two SemVer-incompatible versions of a `-sys` crate appear in the workspace graph                              | Unify dependency versions in `[workspace.dependencies]` or patch via `[patch.crates-io]`                                        |
| Missing `DEP_<LINKS>_<KEY>` in `build.rs`                    | Consumer crate is a transitive dependent, or placed `links = ...` in the consumer instead of the `-sys` crate | Add a direct dependency on the `-sys` crate and keep `links` strictly on the `-sys` crate                                       |
| Stale rebuilds or non-hermetic host discovery                | `build.rs` probes host `pkg-config` without `cargo::rerun-if-env-changed`                                     | Emit explicit `cargo::rerun-if-env-changed` directives or provide `[target.<triple>.<links>]` overrides in `.cargo/config.toml` |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code or Cargo manifest behavior is modified by this docs-only supplement.

## 5. Sources

- [Build Scripts -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/build-scripts.html?highlight=links)
- [Unstable Features -- The Cargo Book](https://doc.rust-lang.org/cargo/reference/unstable.html)
  | Failure Mode | Root Cause | Mitigation |
  | --- | --- | --- |
  | Resolver failure: `multiple packages link to native library` | Two SemVer-incompatible versions of a `-sys` crate appear in the workspace graph | Unify dependency versions in `[workspace.dependencies]` or patch via `[patch.crates-io]` |
  | Missing `DEP_<LINKS>_<KEY>` in `build.rs` | Consumer crate is a transitive dependent, or placed `links = ...` in the consumer instead of the `-sys` crate | Add a direct dependency on the `-sys` crate and keep `links` strictly on the `-sys` crate |
  | Stale rebuilds or non-hermetic host discovery | `build.rs` probes host `pkg-config` without `cargo::rerun-if-env-changed` | Emit explicit `cargo::rerun-if-env-changed` directives or provide `[target.<triple>.<links>]` overrides in `.cargo/config.toml` |

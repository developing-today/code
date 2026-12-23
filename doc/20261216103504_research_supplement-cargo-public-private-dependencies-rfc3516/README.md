# Research Supplement: Cargo Public and Private Dependencies (`public-dependency`, RFC 1977 / RFC 3516)

- **Batch**: `21513-b247` (`offset-producer-seat`)
- **Track / Cells**: Track I (`I325`-`I327`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

In Rust libraries, exposing a type or trait from a dependency in the crate's public API makes any SemVer-incompatible bump of that dependency a breaking change for downstream consumers. RFC 1977 originally proposed distinguishing public vs. private dependencies together with dependency-resolver unification changes; RFC 3516 down-scoped and decoupled the manifest/lint surface from resolver changes to accelerate stabilization.

The unstable Cargo feature gate `cargo-features = ["public-dependency"]` (tracked in `rust-lang/rust#44663`) coordinates `Cargo.toml` declarations with `rustc`'s `--extern` visibility modifiers and the `exported_private_dependencies` lint.

## Manifest Syntax & Compiler Plumbing

1. **`public = <bool>` Field (default `false`)**:
   - Library dependencies in `[dependencies]` default to private (`public = false`).
   - Re-exported or API-exposed dependencies are explicitly marked:
     ```toml
     cargo-features = ["public-dependency"]

     [dependencies]
     serde = { version = "1.0", public = true }
     internal_helper = "0.4"
     ```
   - Supports `[workspace.dependencies]` inheritance and per-member override when `workspace = true` is used.
2. **`rustc --extern priv:...` Propagation**:
   - When compiling a library target, Cargo recursively walks `public = true` edges to identify the public dependency subgraph and passes the `priv` modifier on `--extern` for all remaining private dependencies.
3. **`exported_private_dependencies` Lint**:
   - `rustc` flags public items (function signatures, struct fields, trait bounds, re-exports) that leak types from dependencies marked `priv`.
   - Under RFC 3516, crates can opt into `lints.rust.exported_private_dependencies = "warn"` on pre-2024 editions, with stronger enforcement targeted for future edition compatibility.

## Ecosystem & Tooling Implications

- **SemVer Hygiene**: Makes accidental API leakage of internal dependencies detectable at compile time before publishing a breaking minor release.
- **Version-Alignment Tooling (`cargo add`)**: RFC 3516 enables `cargo add` to inspect public transitive dependencies (from registry index metadata or `.crate` manifests) and select compatible version requirements without forcing noisy automatic addition of facade crates.
- **Decoupled Resolver Scope**: By deferring global resolver "public type pool" unification out of RFC 3516, crates gain immediate API-leak diagnostics without blocking on resolver backtracking complexity.

## Primary Sources

- [Rust RFC 3516 -- Public/Private Dependencies](https://rust-lang.github.io/rfcs/3516-public-private-dependencies.html)
- [Rust Tracking Issue `#44663` -- RFC 1977 / RFC 3516 Public & Private Dependencies](https://github.com/rust-lang/rust/issues/44663)
- [The Cargo Book -- Unstable Features (`public-dependency`)](https://doc.rust-lang.org/nightly/cargo/reference/unstable.html#public-dependency)

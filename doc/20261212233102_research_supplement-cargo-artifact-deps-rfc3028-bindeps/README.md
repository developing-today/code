# Track I Supplement (I106-I108): Cargo Artifact Dependencies (RFC 3028 / -Z bindeps) & Build-Graph Trade-Offs

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Packaging, Toolchains & CI) -- `I106`, `I107`, `I108`
- **Created**: 2026-12-12T23:31:00Z

## 1. Scope & Motivation

Standard Cargo dependencies resolve only library (`lib`) targets. When a Rust
workspace needs a helper executable (such as a shim, code generator, or test
fixture binary) or a C-ABI library (`cdylib` / `staticlib`) built from another
crate, teams historically fall back to out-of-band `xtask` scripts, multi-step
`cargo build` invocations, or pre-installed host binaries. RFC 3028 (`-Z
bindeps`, tracking issue `rust-lang/cargo#9096`) introduces first-class
**artifact dependencies** so Cargo schedules, builds, and tracks rebuilds for
`bin`, `cdylib`, and `staticlib` crates directly in the dependency graph.

## 2. Manifest Syntax & Artifact Kinds (`I106`)

Under nightly `-Z bindeps`, a crate declares artifact dependencies in
`[dependencies]`, `[build-dependencies]`, or `[dev-dependencies]` using the
`artifact` key:

| Field      | Accepted Values                                                                                         | Effect                                                             |
| ---------- | ------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `artifact` | `"bin"`, `"bin:<name>"`, `"staticlib"`, `"cdylib"`, or array of kinds                                   | Tells Cargo which non-`lib` targets to compile and expose          |
| `lib`      | `true` / `false` (default `false` when `artifact` is set)                                               | Opts back into also linking the dependency's library crate         |
| `target`   | `"target"` or an explicit target triple (default: host for `build-dependencies`, target for normal/dev) | Controls cross-compilation target selection for the built artifact |

- **Dependency-Graph Freshness**: Because Cargo owns the artifact unit in the
  build graph, editing the helper binary's source automatically invalidates and
  rebuilds downstream dependents without manual two-step orchestration.

## 3. Cross-Compilation & Workspace Interactions (`I107`)

- **Host vs Target Artifacts**: Code generators invoked from `build.rs` belong
  in `[build-dependencies]` and build for the **host** architecture by default,
  while runtime helper binaries or embedded `cdylib`/`staticlib` plugins build
  for the **target** triple (or an explicit triple such as `wasm32-unknown-unknown`).
- **Publishing Constraints**: Just like normal dependencies, Cargo rejects
  publishing a crate that has an unpublished path-only artifact dependency in
  `[dependencies]` or `[build-dependencies]`; only `[dev-dependencies]` may omit
  a registry version.
- **`xtask` Contrast**: Unlike `cargo xtask` (which stays lightweight because
  workspace builds do not automatically compile the `xtask` crate), placing a
  heavy binary in `[dependencies]` or `[build-dependencies]` forces it onto the
  critical path of every dependent build.

## 4. Unstable Status & Stabilization Blockers (`I108`)

Artifact dependencies remain **nightly-only** (`-Z bindeps`) under tracking
issue `rust-lang/cargo#9096`. Documented open design items prior to
stabilization include:

- **Workspace Inheritance**: Supporting inheritance of artifact dependency
  metadata cleanly across `[workspace.dependencies]`.
- **`cargo check` & `cargo tree` Semantics**: Deciding whether `cargo check`
  should check or fully build artifact dependencies, and surfacing artifact
  edges in `cargo tree` (`rust-lang/cargo#14804`).
- **Single-Artifact Package Limit & Registry Index**: Cargo currently restricts
  a package to a single `cdylib`/`staticlib` target, and stabilizing `artifact`
  fields in registry manifests requires bumping `INDEX_V_MAX` for backwards
  compatibility.
- **Stable Fallback Pattern**: Until stabilized, production repositories on
  stable Rust should continue using `xtask` orchestration or dedicated
  workspace build recipes with explicit caching rather than relying on nightly
  `-Z bindeps` in CI release lanes.

## 5. Primary References

- Rust Cargo Tracking Issue #9096 (RFC 3028 Artifact Dependencies):
  https://github.com/rust-lang/cargo/issues/9096
- Cargo Nightly Reference -- Unstable Features (`#artifact-dependencies`):
  https://doc.rust-lang.org/nightly/cargo/reference/unstable.html#artifact-dependencies
- Rust RFC 3028 (`3028-cargo-binary-dependencies.md`):
  https://github.com/rust-lang/rfcs/pull/3028

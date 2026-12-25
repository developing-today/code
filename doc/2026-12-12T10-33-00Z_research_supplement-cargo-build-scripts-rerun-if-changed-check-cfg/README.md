# Track I Supplement (I73-I75): Cargo Build Scripts (build.rs) -- Change Detection, check-cfg & OUT_DIR Hygiene

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Cargo, Toolchains, Packaging & CI Engineering) -- `I73`, `I74`, `I75`
- **Created**: 2026-12-12T10:33:00Z

## 1. Scope & Motivation

Cargo compiles and runs a package's `build.rs` script before compiling the
package itself to generate bindings, compile bundled C/C++ sources, or emit
custom `cfg` flags. Poorly written `build.rs` scripts are one of the leading
causes of slow incremental rebuilds, unexpected `unexpected_cfgs` warnings, and
non-reproducible builds when they mutate files outside `OUT_DIR` or omit
`cargo::rerun-if-changed` directives.

## 2. Key Build-Script Directives (`I73`)

| Directive (`stdout`)                   | Semantics                                                                                                   | Hygiene Rule                                                                                                                           |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| **`cargo::rerun-if-changed=PATH`**     | Replaces Cargo's default "rerun if any file in the package changed" rule with an explicit watched path list | Once emitted, Cargo ONLY reruns `build.rs` when listed paths (or `build.rs` itself) change -- never forget to list every input file    |
| **`cargo::rerun-if-env-changed=NAME`** | Reruns `build.rs` when environment variable `NAME` changes                                                  | Not needed for env vars already read via `env!()` / `option_env!()` in crate source (Cargo tracks those automatically since Rust 1.46) |
| **`cargo::rustc-check-cfg=CHECK_CFG`** | Declares all valid custom `cfg` names/values to `rustc --check-cfg`                                         | Always emit `rustc-check-cfg` unconditionally for every custom `cfg` your script may emit via `cargo::rustc-cfg=...`                   |
| **`cargo::metadata=KEY=VALUE`**        | Exposes key-value pairs to downstream `build.rs` scripts via `DEP_<LINKS>_<KEY>`                            | Requires the `links` manifest key; enables build-script overrides in `.cargo/config.toml`                                              |
| **`OUT_DIR` Isolation**                | Scratch output directory assigned per build invocation                                                      | Build scripts MUST NOT modify any files outside `OUT_DIR` (breaks sandboxes, `cargo publish`, and parallel builds)                     |

Primary references:

- The Cargo Book -- Build Scripts (`build.rs`, Change Detection, `cargo::rustc-check-cfg`, `links`): https://doc.rust-lang.org/cargo/reference/build-scripts.html

## 3. Common Build-Script Pitfalls (`I74`)

- **Omitting `cargo::rerun-if-changed` Completely**: Without any
  `rerun-if-changed` directive, Cargo reruns `build.rs` whenever _any_ file in
  the package changes (including `README.md` or unrelated tests), invalidating
  downstream crates in a workspace.
- **Emitting `cargo::rustc-cfg` Without `cargo::rustc-check-cfg`**: Triggers
  `unexpected_cfgs` warnings on modern `rustc` whenever conditional compilation
  flags are emitted dynamically.
- **Heavy `[build-dependencies]` Inflating Clean & Cross-Compile Times**:
  Cargo tries to reuse dependencies shared between `[build-dependencies]` and
  `[dependencies]`, but during cross-compilation build scripts must compile for
  the host target separately; keep `[build-dependencies]` minimal.

## 4. Build-Script Guidelines for ID (`I75`)

1. **Always Emit Explicit `cargo::rerun-if-changed` Directives and Write Only
   to `OUT_DIR`**: Never mutate tracked source trees or rely on Cargo's default
   whole-package dirty check.
2. **Pair Every `cargo::rustc-cfg` with an Unconditional
   `cargo::rustc-check-cfg`**: Declare all possible values regardless of which
   branch is active on the current host.
3. **Avoid `build.rs` Entirely When Pure Rust or Checked-In Codegen Suffices**:
   Reserve `build.rs` for true build-time probes, FFI linking (`*-sys` crates),
   or deterministic schema generation.

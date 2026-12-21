# Track I Supplement (I109-I111): Cargo RUSTC_WRAPPER (sccache), Distributed Cache Keys & Incremental Trade-Offs

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track I (Build Systems, Packaging, Toolchains & CI) -- `I109`, `I110`, `I111`
- **Created**: 2026-12-13T00:05:00Z

## 1. Scope & Motivation

CI runners and fresh developer checkouts repeatedly compile identical Rust
dependency graphs from scratch because Cargo's `target/` directory is local and
sensitive to host paths. Wrapping `rustc` via Cargo's `RUSTC_WRAPPER` (or
`build.rustc-wrapper` in `.cargo/config.toml`) with `sccache` enables shared
compilation caching across local, S3, GCS, Azure, Redis, and GitHub Actions
backends -- provided teams respect Cargo's cacheability boundaries.

## 2. How `sccache` Computes Rust Cache Keys (`I109`)

- **Activation**: Configure `export RUSTC_WRAPPER=/path/to/sccache` or set
  `[build] rustc-wrapper = "/path/to/sccache"` in `.cargo/config.toml`.
- **Key Inputs**: `sccache` invokes `rustc --emit=dep-info` to discover input
  source files and `rustc --print file-names` to enumerate outputs, hashing the
  compiler binary, flags, environment, working directory, and dependency inputs.
- **Path Normalization (`SCCACHE_BASEDIRS`)**: Because `sccache` requires
  absolute paths to match by default, cross-machine or multi-worktree CI builds
  should set `SCCACHE_BASEDIRS` (to absolute directory paths only; relative
  paths prevent the server from starting) to strip checkout prefixes before
  hashing.

## 3. Non-Cacheable Crate Types & Incremental Compilation (`I110`)

| Crate / Mode                                                        | `sccache` Behavior                       | Recommended Mitigation                                                                                                                                                        |
| ------------------------------------------------------------------- | ---------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`rlib` / `lib` crates**                                           | Fully cached across builds               | Put core application logic in a `lib` crate                                                                                                                                   |
| **Linker-invoking crates (`bin`, `dylib`, `cdylib`, `proc-macro`)** | **Cannot be cached** by `sccache`        | Keep `bin` crates as thin wrappers around a cacheable `lib` crate                                                                                                             |
| **Incremental compilation (`CARGO_INCREMENTAL=1`)**                 | `sccache` exits with an error by default | Set `CARGO_INCREMENTAL=0` in CI; or use `SCCACHE_ALLOW_INCREMENTAL=1` (skip caching incremental crates) or `SCCACHE_ALLOW_INCREMENTAL=cache` (cache them for fresh checkouts) |

- **Incremental Cache Trade-Off**: Using `SCCACHE_ALLOW_INCREMENTAL=cache` helps
  fresh CI checkouts or new git worktrees reuse warm builds, but a cache hit
  leaves the local incremental directory untouched, which can make the next
  local edit rebuild slower than a clean `CARGO_INCREMENTAL=0` CI lane.

## 4. CI Deployment & Binary Distribution Hygiene (`I111`)

- **Prebuilt Binaries Over Source Builds**: Official `sccache` release binaries
  are built with Profile-Guided Optimization (PGO) and avoid spending CI minutes
  compiling `sccache` itself from source.
- **Jobserver Compatibility**: Cargo runs its own jobserver for `rustc`, so
  invoking `sccache` through `RUSTC_WRAPPER` integrates with Cargo's `-j`
  parallelism automatically without separate concurrency wrappers.

## 5. Primary References

- Mozilla `sccache` Repository & Usage Documentation:
  https://github.com/mozilla/sccache
- Mozilla `sccache` Rust Caching Internals (`docs/Rust.md`):
  https://github.com/mozilla/sccache/blob/main/docs/Rust.md

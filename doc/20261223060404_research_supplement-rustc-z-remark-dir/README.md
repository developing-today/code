# `rustc` Unstable Flag: `-Z remark-dir`

## Scope and Context

- **Batch / Track**: `21513-b571` / Track I (`I757-I759`)
- **Unstable Book**: [Rust Unstable Book: remark_dir](https://public-docs.ferrocene.dev/main/unstable-book/compiler-flags/remark-dir.html)
- **Compiler Implementation**: [rustc_session::config (config.rs)](https://doc.rust-lang.org/beta/nightly-rustc/src/rustc_session/config.rs.html)
- **CLI Flag Tracking**: [rust-lang/rust#142646](https://github.com/rust-lang/rust/issues/142646)

## Purpose and CLI Behavior

The nightly-only compiler flag `-Z remark-dir=<val>` specifies a target directory into which `rustc` writes LLVM optimization remarks rather than streaming them only to standard error. Separating remark output into dedicated files keeps compiler build logs readable during performance investigations and enables downstream tooling to parse optimization decisions (such as inlining, vectorization, or loop transformations) across multi-crate builds.

## Pairing with `-C remark`

`-Z remark-dir` controls **where** optimization remarks are written, not **whether** optimization remarks are enabled:

- Operators must enable remarks alongside `-Z remark-dir=<dir>` using `-C remark=<pass-list>` (for example, `-C remark=all`).
- In `rustc_session::config`, passing `-Z remark-dir` without enabling remarks emits an `early_warn` diagnostic: `using -Z remark-dir without enabling remarks using e.g. -C remark=all`.

## Practical Workflow and Constraints

- **Nightly Requirement**: Because `-Z remark-dir` is an unstable `-Z` flag, it requires a nightly `rustc` toolchain and is subject to change before stabilization.
- **Directory Hygiene**: Point `-Z remark-dir` at a dedicated, clean output directory per benchmark or profiling run so stale remark files from prior compilations are not mixed with fresh LLVM pass output.
- **Tooling Surface**: When invoking via `cargo rustc` or `RUSTFLAGS`, verify that `-Z` flags are passed only to `rustc` (not inadvertently forwarded where unsupported, as noted in CLI option audits such as `rust-lang/rust#142646`).

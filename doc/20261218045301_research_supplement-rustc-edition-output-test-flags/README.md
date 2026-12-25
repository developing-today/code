# `rustc` `--edition`, `--out-dir`, and `--cfg` Command-Line Arguments

Refs #21513, #18437, #20785

## Primary Source

- [The rustc book: Command-line Arguments](https://doc.rust-lang.org/rustc/command-line-arguments.html)

## Edition Selection (`--edition`)

- `--edition <YEAR>` selects the Rust language edition used to compile the crate (starting from `2015`, with subsequent editions such as `2018`, `2021`, and `2024`).
- Editions are opt-in per crate so crates compiled under different editions can interoperate seamlessly within the same dependency graph.
- When invoking `rustc` directly without Cargo, omitting `--edition` defaults to Rust 2015, so standalone scripts and custom build rules should pass `--edition` explicitly.

## Output Placement (`--out-dir`)

- `--out-dir <DIR>` directs `rustc` to write all emitted crate artifacts (binaries, libraries, metadata, or `--emit` outputs) into `<DIR>` using default crate-derived filenames.
- Keeping `--out-dir` explicit in custom build steps isolates generated artifacts from source directories and aligns with Cargo's target-directory layout.

## Conditional Compilation (`--cfg` vs. `--check-cfg`)

- `--cfg` activates conditional compilation flags in the compilation environment:
  - Single identifier: `--cfg 'verbose'` activates `#[cfg(verbose)]`.
  - Key-value pair: `--cfg 'feature="serde"'` activates `#[cfg(feature = "serde")]`.
- `--check-cfg` configures compile-time validation of expected `cfg` names and values (for example `--check-cfg 'cfg(verbose)'` or `--check-cfg 'cfg(feature, values("serde"))'`) without activating them, catching typos and stale conditional compilation predicates at compile time.

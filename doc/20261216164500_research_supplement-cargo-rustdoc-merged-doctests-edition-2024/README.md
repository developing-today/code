# Research Supplement: Cargo and Rustdoc Merged Doctests (Rust Edition 2024)

- **Track / Cells**: Track I (`I340`-`I342`)
- **Batch**: `21513-b259`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

Prior to Rust Edition 2024, `cargo test --doc` invoked `rustdoc --test` such that every documentation code block was compiled into a separate executable binary and spawned as an individual OS process. For crates with hundreds of doc examples, linker and process-spawn overhead dominated total test runtime.

Rust Edition 2024 (shipped with Rust 1.85 and refined in Rust 1.85.1) enables **merged doctests** by default: compatible documentation tests sharing the same edition are combined into a single generated Rust binary containing per-test modules (`mod test_1 { fn main() { ... } }`) and executed inside one unified test harness, drastically reducing compilation and process-creation overhead while retaining an automatic per-test fallback when the merged binary fails to compile.

## 2. Core Mechanics and Grouping Rules

1. **Edition-Keyed Batching**:
   - `rustdoc` groups eligible doctests by Rust edition (e.g., `edition2024` blocks together) and synthesizes a single crate containing each doctest wrapped in its own module namespace so helper items and imports do not collide across examples.
   - `main()` functions inside individual doctests do not block merging; `rustdoc` wraps each example in its own module with a `fn main()` (either user-supplied or auto-generated).
2. **Non-Mergeable Doctest Exclusion Rules**:
   - Examples annotated with `compile_fail` (expected to fail compilation).
   - Examples containing crate-level inner attributes (`#![...]`) that cannot safely be hoisted or isolated inside a module.
   - Examples failing initial `rustc` lexer/syntax pre-checks.
   - Examples annotated with `test_harness` (which supply their own test runner).
   - Invocations passing `--nocapture` or `--show-output` where stdout/stderr capture semantics differ.
   - Examples explicitly opted out via the `standalone_crate` code-block attribute (for tests that inspect `std::panic::Location`, rely on process-global state, or depend on separate-binary isolation).
3. **Automatic Compilation Fallback**:
   - If the synthesized merged binary fails to compile (for example due to an undetected syntax edge case or subtle interaction), `rustdoc` automatically falls back to compiling and running each doctest individually so genuine diagnostics remain isolated to the offending doc block.

## 3. Operational and CI Considerations for Rust Workspaces

- **Workspace Edition Migration**: Enabling `edition = "2024"` in a crate's `Cargo.toml` activates merged doctests automatically on `cargo test --doc`. Mixed-edition workspaces merge doctests per crate according to each crate's edition.
- **Process-Global State Isolation**: Doctests that mutate process-wide environment variables, current working directory, global loggers, or fixed-path temporary files previously succeeded only because each doctest ran in its own OS process. Under Edition 2024, such examples run in threads of one process and must either use isolated temp directories or opt out with `standalone_crate`.
- **Rust 1.85.1 Fix**: Rust 1.85.0 had an initial regression where the generated merged harness relied on internal compiler features; Rust 1.85.1 resolved stable execution so `cargo test --doc` runs merged doctests cleanly on stable toolchains without requiring nightly flags.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216164500_research_supplement-cargo-rustdoc-merged-doctests-edition-2024/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- Rust Project Goals 2024h2: Implement merged doctests (`https://goals.rust-lang.org/2024h2/merged-doctests.html`)
- Rust RFC 3672 (2024h2 Project Goals): `https://rust-lang.github.io/rfcs/3672-Project-Goals-2024h2.html`
- Guillaume Gomez (rustdoc team), "Doctests - How were they improved?" (`https://blog.guillaume-gomez.fr/articles/2024-08-17+Doctests+-+How+were+they+improved%3F`)
- Rust Users Forum discussion on Rust 1.85 / 1.85.1 Edition 2024 merged doctests (`https://users.rust-lang.org/t/question-about-doctest-speedup-in-rust-2024-edition/126431`)

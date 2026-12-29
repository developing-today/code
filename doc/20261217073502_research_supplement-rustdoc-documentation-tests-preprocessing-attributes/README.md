# Research Supplement: `rustdoc` Documentation Tests Preprocessing and Attributes

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code#21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Batch / Seat / Cells**: `21513-b288` / `code-producer-seat` / Track I (`I379`-`I381`)
- **Primary Source**: [Documentation tests - The rustdoc book](https://doc.rust-lang.org/rustdoc/documentation-tests.html)

## 1. Doctest Extraction and Preprocessing Algorithm

Running `rustdoc --test` (or `cargo test --doc`) extracts fenced code blocks from doc comments (`///`, `//!`) and executes them as tests. When no language tag is provided on a triple-backtick fence, `rustdoc` treats the block as Rust code. A regular doctest passes if it compiles and runs without panicking.

Before compilation, `rustdoc` applies a deterministic five-step preprocessing pipeline:

1. **Default lint allowances**: Inserts common `allow` attributes (`unused_variables`, `unused_assignments`, `unused_mut`, `unused_attributes`, `dead_code`) so concise examples do not fail on boilerplate lints.
2. **Crate-level doctest attributes**: Applies any attributes configured via `#![doc(test(attr(...)))]`.
3. **Crate attributes preserved**: Keeps leading `#![foo]` inner attributes at crate level.
4. **Crate injection**: Unless the example already declares `extern crate` or `#![doc(test(no_crate_inject))]` is active, inserts `extern crate <mycrate>;` (without `#[macro_use]`).
5. **Automatic `fn main()` wrapping**: If the example does not define `fn main`, wraps the remaining body in `fn main() { ... }`. To use `?` in a doctest, authors write an explicit `fn main() -> Result<(), Box<dyn std::error::Error>>` (relying on the `Termination` trait) or hide the wrapper lines with leading `# `.

## 2. Code-Fence Attributes and Rust 2024 Merging

Attributes follow the opening triple backticks (separated by commas, spaces, or tabs; optional parenthesized comments):

- **`ignore`**: Skips compilation and execution while keeping Rust syntax highlighting (use sparingly to avoid doc rot).
- **`no_run`**: Compiles the example to verify API/type compatibility without executing it (ideal for network, filesystem, or infinite-loop examples).
- **`should_panic`**: Requires the example to compile and then panic at runtime; failing to panic fails the doctest.
- **`compile_fail`**: Requires compilation to fail (useful for documenting type-safety or borrow-checker guarantees, noting that future Rust additions can make previously invalid code compile).
- **`standalone_crate`**: Opts an individual doctest out of the **Rust 2024 edition** default behavior of merging compatible doctests into a single compiled test binary for faster build times.
- **Non-Rust / custom CSS classes**: Use `text` (or `custom` with `class=...` / `.class`) so non-Rust blocks are not compiled as Rust doctests.

## 3. Verification Checklist (Integrator / Landing Side)

- Confirm this file is pure ASCII, additive, and contains no code changes.
- Verify the rustdoc book URL resolves and matches the preprocessing steps and attributes above.

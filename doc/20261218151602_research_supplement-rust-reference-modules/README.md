# Research Supplement: The Rust Reference -- Modules

- **Batch**: `21513-b352` (`code-producer-seat`)
- **Track / Cells**: Track D (`D466`-`D468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: The Rust Reference, _Modules_ -- https://doc.rust-lang.org/reference/items/modules.html

## 1. Inline vs. Out-of-Line Module Declarations and File Resolution (D466)

A Rust crate is a tree of modules rooted at the crate root (`src/lib.rs` or `src/main.rs`). Each `mod name` item introduces a child module in one of two syntactic forms:

1. **Inline Module (`mod name { ... }`)**:
   - Body is written directly inside braces; inner attributes (`#![...]`) inside the braces apply to the module itself.
2. **Out-of-Line Module (`mod name;`)**:
   - Compiler loads the module body from an external source file relative to the parent module's directory:
     - For a crate root (`lib.rs`, `main.rs`) or a `mod.rs` file: searches `<dir>/<name>.rs` and `<dir>/<name>/mod.rs`.
     - For a non-`mod.rs` file (e.g., `src/foo.rs`, Rust 2018+): searches `<dir>/foo/<name>.rs` and `<dir>/foo/<name>/mod.rs`.
     - For an inline `mod inner { mod child; }` nested inside a file: the inline module's name appends a directory component (`<parent_dir>/inner/child.rs` or `<parent_dir>/inner/child/mod.rs`).
   - **Ambiguity Error**: If **both** `<name>.rs` and `<name>/mod.rs` exist simultaneously, `rustc` rejects the build with a module-file ambiguity error.

## 2. The `#[path = "..."]` Attribute and Privacy Boundary (D467)

- **`#[path = "relative/path.rs"]`**:
  - Overrides the default filesystem lookup for an out-of-line `mod name;` (resolved relative to the directory of the file containing the `mod` declaration, or relative to an enclosing inline `#[path = "dir"] mod parent { ... }`).
  - When `#[path]` is placed on an inline `mod foo { mod bar; }`, child out-of-line modules resolve inside the specified directory.
- **Privacy & Item Visibility**:
  - Modules are the **sole privacy boundary** in Rust: all items are private to their defining module and its descendant modules by default.
  - Descendant modules always have full access to private items of all ancestor modules, whereas ancestor modules can only access `pub` (or `pub(super)` / `pub(in path)`) items of child modules.
  - `mod` declarations are NOT automatically discovered from the filesystem; an unreferenced `.rs` file is ignored by `rustc`.

## 3. Macro Scope and Spec-Gen Invariants (D468)

- **Textual `macro_rules!` Scoping**: Unlike path-based items, `macro_rules!` definitions follow lexical/textual order across `mod` declarations; a module's `macro_rules!` are visible to subsequent sibling modules only if the defining module carries `#[macro_use]` (or if the macro is re-exported with `pub(crate) use my_macro;`).
- **Module Tree & Compiler Test Targets**:
  1. Verify coexistence of `src/foo.rs` and `src/foo/mod.rs` fails compilation with an ambiguous module path error.
  2. Verify a child module can access a private `fn` or `struct` field of its parent module, while the parent cannot access a private item of the child.
  3. Verify `#[path = "alt/custom.rs"] mod bar;` loads `alt/custom.rs` relative to the declaring file's directory rather than `bar.rs`.
  4. Verify an inline `mod a { mod b; }` looks for `a/b.rs` or `a/b/mod.rs` rather than sibling `b.rs`.
- **Primary Source**: The Rust Reference, _Modules_ -- https://doc.rust-lang.org/reference/items/modules.html

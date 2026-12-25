# `rustc` `--extern` Crate Resolution & Direct vs. Transitive Dependencies

Refs #21513, #18437, #20785

## Primary Source

- [The rustc book: Command-line Arguments](https://doc.rust-lang.org/rustc/command-line-arguments.html)

## Purpose & Syntax

`--extern` specifies the location of a direct external Rust crate dependency and brings its crate name into scope for compilation:

- `--extern CRATENAME=PATH`: binds the external crate `CRATENAME` to the exact artifact at `PATH` (for example, an `.rlib` or `.so` / `.dylib` library).
- Example: `rustc a.rs --extern dep=dep/libdep.so -C rpath`.

## Extern Prelude & `extern crate` Relationship

- Passing `--extern` adds the given `CRATENAME` directly to the **extern prelude**, allowing Rust 2018+ code to reference `CRATENAME::...` without writing an explicit `extern crate CRATENAME;` item in the crate root.
- This behavior differs from `extern crate` in source code because `--extern` registers the crate at the compiler command-line boundary and controls which direct crates are visible in the extern prelude.

## Direct vs. Transitive Dependencies (`--extern` + `-L`)

`rustc` separates direct crate resolution from transitive dependency lookup:

- **Direct dependencies**: declared explicitly via `--extern CRATENAME=PATH` (or searched via `-L crate=PATH`).
- **Indirect (transitive) dependencies**: dependencies of dependencies are located through the `-L` library search path flag (`-L KIND=PATH`), where `KIND` can be:
  - `dependency`: search only for transitive dependencies in this directory.
  - `crate`: search only for this crate's direct dependencies in this directory.
  - `native`: search only for native libraries in this directory.
  - `framework`: search only for macOS frameworks in this directory.
  - `all`: search for all library kinds except frameworks (default when `KIND` is omitted).

## Build-System Implications

- Build tools such as Cargo pass `--extern` for every direct dependency in `[dependencies]` and `-L dependency=<dir>` for the shared artifact directory so transitive crates can be linked without leaking into the current crate's extern prelude.
- Separating `--extern` from `-L dependency=...` prevents accidental direct imports of transitive dependencies and ensures deterministic crate graph resolution when multiple versions of a transitive crate exist in the same target directory.

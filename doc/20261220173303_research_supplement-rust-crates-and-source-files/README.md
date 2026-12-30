# Research Supplement: The Rust Reference -- Crates and Source Files

- **Batch / Seat**: `21513-b453` (`offset-producer-seat`)
- **Cells**: `D601-D603` (Track D -- Rust Language Reference)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [Crates and source files - The Rust Reference](https://doc.rust-lang.org/reference/crates-and-source-files.html)

## 1. Compilation Model & Module Tree

- **Compile-Time vs. Run-Time Phase Distinction**: Rust separates static rules governing compilation success (syntax, type checking, lints) from dynamic run-time execution semantics.
- **Crate as Unit of Compilation**: Each `rustc` invocation consumes a single root `.rs` source file and produces a single binary crate artifact (executable or library). That root file forms the anonymous crate root module and pulls in additional `.rs` files via explicit `mod` items.
- **External Naming of Source Files**: A source file defines a module whose name and position in the module tree are determined from outside the file (either by the parent `mod` declaration or the crate name itself).
- **Optional File Prefixes**: Source files may begin with an optional UTF-8 BOM and an optional `#!` shebang line (ignored by the compiler) before crate-level inner attributes (`#![...]`).

## 2. Entry Points (`main`), `Termination`, and Crate Attributes

- **`main` Function Rules**: An executable crate's `main` function must take zero arguments, declare no trait or lifetime bounds or `where` clauses, and return a type implementing `std::process::Termination` (such as `()`, `!`, `Infallible`, `ExitCode`, or `Result<T, E>` where `T: Termination` and `E: Debug`). `main` may also be imported via `use ... as main;`.
- **`#![no_main]`**: Disables emitting the `main` entry symbol when another linked object supplies the entry point.
- **`#![crate_name = "..."]`**: Sets the crate name at the crate root; the name must be non-empty and contain only Unicode alphanumeric characters or `_` (`U+005F`).

## 3. Engineering Takeaways for `developing-today/code`

- Return `ExitCode` or `Result<(), E>` implementing `Termination` from CLI `main` entry points for structured exit-status propagation without ad-hoc `process::exit` calls that skip destructors.
- Keep crate-level lints and metadata (`#![crate_name]`, `#![deny(...)]`) concentrated in the crate root so workspace module files remain portable.

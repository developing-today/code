# The Rust Reference: Section 1 Introduction (Scope & Specification Role)

- **Story**: developing-today/code #21513 (Refs #18437, Refs #20785)
- **Batch**: `21513-b566` (`offset-producer-seat`)
- **Cells**: `D751`, `D752`, `D753`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`; awaiting integrator source verification and landing)

## Overview

Section 1 (_Introduction_) of **The Rust Reference** establishes the purpose, audience, and boundaries of the Reference relative to introductory tutorials, compiler documentation, and formal language specifications.

## Audience & Non-Tutorial Scope

- **Not a Learning Tutorial**: The Introduction explicitly notes that the Reference does not serve as an introduction to the Rust programming language; readers new to Rust are directed to introductory learning resources (_The Rust Programming Language_ book) rather than the Reference.
- **Primary Reference Role**: The book aims to document every construct of the stable Rust language (lexical structure, macros, crates, items, attributes, statements, expressions, patterns, types, memory model, and ABI/FFI rules) in a concise, structured form with grammar rules and rule identifiers (such as `[input.syntax]` and `[attributes.*]`).

## Specification Status & Contribution Model

- **Living Documentation**: The Reference is maintained alongside `rustc` and the Rust language team in its own GitHub repository (`rust-lang/reference`), where readers can report omissions, ambiguities, or discrepancies by opening an issue or submitting a pull request.
- **Rule Identifiers & Test Linkage**: Modern Reference chapters attach stable rule identifiers to paragraphs and link normative descriptions to compiler UI tests (`tests/ui/...`), bridging informal prose toward a testable language specification.
- **Scope Boundaries**: Unstable nightly-only language features and compiler flags are intentionally excluded from the Reference and documented separately in the Rust Unstable Book and `rustc` book.

## Primary Sources

- [The Rust Reference: Introduction](https://doc.rust-lang.org/reference/introduction.html)

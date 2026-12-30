# Research Supplement: The Rust Reference -- Glossary Terminology

- **Batch**: `21513-b563` (Track D, items `D748-D750`)
- **Primary Reference**:
  - [The Rust Reference: Glossary (Section 21.6)](https://doc.rust-lang.org/reference/glossary.html)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose of the Reference Glossary

Section 21.6 of The Rust Reference maintains the canonical definitions of core compiler, type-system, and memory-layout terms used across normative language rules. Anchoring design docs, lint diagnostics, and code-generation specs to these exact definitions prevents subtle drift between informal Rust jargon and formal compiler semantics.

## 2. Foundational Terms in the Reference Glossary

Key foundational concepts cataloged in `glossary.html` include:

- **Abstract Syntax Tree (AST)**: The structured tree representation produced by parsing token streams prior to macro expansion completion and lowering to HIR/MIR.
- **Alignment**: The byte-boundary requirement (always a power of two) that valid memory addresses for values of a given type must satisfy.
- **Application Binary Interface (ABI)**: The low-level calling convention, register allocation, stack layout, and type-representation contract governing cross-function and FFI calls.
- **Arity**: The number of arguments or parameters accepted by a function, tuple, or type constructor.
- **Array**: A fixed-length homogeneous sequence `[T; N]` whose size is known at compile time (distinct from dynamically sized slices `[T]`).
- **Associated Item**: An item (`const`, `fn`, or `type`) declared inside a trait or implementation block and scoped to that trait or type.
- **Blanket Implementation**: A generic `impl<T> Trait for T` (often constrained by bounds) that implements a trait for an entire family of types simultaneously, interacting closely with coherence and orphan rules.
- **Bound**: A trait or lifetime constraint placed on a generic parameter or `impl Trait` / `dyn Trait` type restricting the operations valid on values of that type.

## 3. Why Precise Terminology Matters for Tooling

Distinguishing closely related terms -- such as array (`[T; N]`) vs. slice (`[T]`), alignment vs. size/stride, and associated items vs. free items -- is essential when writing procedural macros, FFI bindings, and static analyzers. Misusing ABI or alignment assumptions causes undefined behavior at FFI boundaries, while overlooking blanket implementations causes unexpected coherence conflicts across workspace crates.

## 4. Relevance to developing-today/code

For Rust workspace libraries, procedural macros, and spec-gen tooling in `developing-today/code`:

1. Use Rust Reference glossary terms verbatim in architecture docs and lint messages (for example, distinguishing blanket implementations, trait bounds, and associated items).
2. Explicitly document ABI and alignment invariants on every `#[repr(...)]` FFI boundary struct.

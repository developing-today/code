# Research Supplement: Landin (1966) "The Next 700 Programming Languages"

- **Batch / Track**: `21513-b459` / Track A (`A610-A612`)
- **Tracking Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Peter J. Landin, "The Next 700 Programming Languages", _Communications of the ACM_, Vol. 9, No. 3, March 1966, pp. 157-166: https://doi.org/10.1145/365230.365257
  - Reference PDF (CMU): https://www.cs.cmu.edu/~crary/819-f09/Landin66.pdf

## 1. Core Thesis and Motivation

Opening from a contemporary survey citing roughly 1,700 special programming languages spread across more than 700 application areas, Landin argues that language design suffers from conflating domain-specific primitives with general-purpose expression structure. Rather than inventing a fresh, incompatible language for each domain, he proposes a single family framework -- **ISWIM** ("If You See What I Mean") -- parameterized by domain-specific primitive objects and operations while sharing a uniform applicative core.

## 2. Architectural Separation in ISWIM

1. **Applicative Core (Lambda-Calculus Basis)**: Expressions are reduced to a small set of applicative constructs (variables, abstraction, application, and local definitions), providing equational reasoning and referential transparency independent of any single domain.
2. **Domain-Specific Primitives**: Data types, constants, and primitive operators are supplied as a modular basis layer rather than hard-wired into the core syntax or evaluator.
3. **Syntactic Sugar and Surface Form**:
   - **`where`-clauses**: Postfix local definitions (`E where x = E1`) mirror mathematical notation and desugar directly into lambda application.
   - **Off-side rule**: Two-dimensional indentation defines expression grouping (every token of a sub-expression lies to the right of the first token of the preceding line's head), influencing later functional languages including Miranda, Haskell, and Roc-style layout conventions.

## 3. Enduring Design Principles for Spec-Gen and DSLs

- **Factor core vs. library**: Keep the core calculus minimal and orthogonal; push domain vocabulary into standard libraries or host-provided platforms.
- **Desugaring as specification**: Define ergonomic surface constructs by exact syntactic translation into the core calculus so semantics remain small and auditable.
- **Referential transparency**: Preserving substitution laws in the core enables equational refactoring, partial evaluation, and predictable compiler transformations.

## 4. Scope Note

- This supplement is additive and documentation-only (`doc/`).
- No source code or build files are modified.

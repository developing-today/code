# Research Supplement: Parnas (1972) -- On the Criteria To Be Used in Decomposing Systems into Modules

- **Batch**: `21513-b432` (`code-producer-seat`)
- **Track / Cells**: Track A (`A574-A576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - D. L. Parnas, "On the Criteria To Be Used in Decomposing Systems into Modules," _Communications of the ACM_, Vol. 15, No. 12, December 1972, pp. 1053-1058, DOI `10.1145/361598.361623` (https://dl.acm.org/doi/10.1145/361598.361623)
  - Public archival PDF: https://wstomv.win.tue.nl/edu/2ip30/references/criteria_for_modularization.pdf

## 1. Core Thesis

David L. Parnas argues that modularization is primarily a mechanism for improving **flexibility** (changeability), **comprehensibility**, and **independent development** (shortening development time). Crucially, two systems can compile to nearly identical runnable machine code yet differ dramatically in maintainability depending on how work assignments and module interfaces are drawn.

## 2. The KWIC Case Study: Flowchart vs. Information Hiding

Parnas compares two decompositions of a Key Word in Context (KWIC) indexing system:

1. **Decomposition 1 (Conventional / Flowchart-Driven)**: Modules correspond to major sequential processing steps -- Input, Circular Shift, Alphabetizing, Output, and Master Control -- sharing concrete in-core data structures (e.g., characters packed four to a word with an index array). Any change to the in-core line storage format forces modifications across virtually every module.
2. **Decomposition 2 (Information Hiding)**: Each module encapsulates a single **difficult design decision or decision likely to change**, revealing as little as possible about its internal representation through an abstract procedural interface (Line Storage, Input, Circular Shifter, Alphabetizer, Output, Master Control).

## 3. Parnas's Decomposition Criteria

Parnas distills concrete rules for selecting module boundaries:

- **Encapsulate Data Structures with Their Operations**: A data structure, its internal linkings, accessing procedures, and modifying procedures belong inside a single module rather than being shared across modules.
- **Hide Representation Details**: Character encodings, packing layouts, alphabetic orderings, and table representations should be hidden inside a module so representation changes stay local.
- **Hide Processing Sequences and Control Structures**: As far as practical, the order in which items are processed or whether derived structures (such as circular shifts) are computed eagerly vs. lazily should remain private to a module.
- **Decouple Modules from Subroutines**: A "module" is a work assignment / unit of encapsulation, not necessarily a single runtime subroutine; efficient assembly may inline or combine code across modules while preserving source-level information hiding.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm DOI and archival PDF URLs resolve and verify bibliographic metadata against CACM Vol. 15, No. 12 (Dec 1972).

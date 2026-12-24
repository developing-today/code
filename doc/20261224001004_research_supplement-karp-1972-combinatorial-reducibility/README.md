# Research Supplement: Richard M. Karp (1972) -- _Reducibility Among Combinatorial Problems_

- **Track / Cells**: Track A (`A805-A807`)
- **Batch**: `21513-b607` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Richard M. Karp, _Reducibility Among Combinatorial Problems_, in Raymond E. Miller and James W. Thatcher (eds.), _Complexity of Computer Computations_, The IBM Research Symposia Series, Plenum Press, New York, 1972, pp. 85-103: https://www2.eecs.berkeley.edu/Faculty/Homepages/karp.html
  - Bibliographic Reference (IISc DSA): https://gtl.csa.iisc.ac.in/dsa/node234.html

## 1. Formalizing P, NP, and Many-One Reducibility

Building directly on Cook (1971), Karp (1972) introduced the modern names **P** and **NP** and gave the crisp, verifier-based characterization of NP (Definition 4): **NP** is the class of languages derived from relations in **P** via polynomial-bounded existential quantification, proved equivalent (Theorem 1) to languages accepted by polynomial-time nondeterministic Turing machines.

Karp also tightened Cook's oracle-based polynomial-time Turing reducibility to **polynomial-time many-one reducibility** (Definition 3, now called **Karp reducibility**): a language `L` reduces to `M` (`L <= M`) if there exists a polynomial-time computable function `f` such that `x in L` if and only if `f(x) in M`. Karp observes that while Cook's 1971 theorem used the weaker oracle notion, Cook's proof already supports the stronger many-one statement (`L <= SATISFIABILITY` for every `L in NP`).

## 2. Polynomial Completeness and the 21 Canonical Problems

Karp defines a language `L` to be **(polynomial) complete** (Definition 5, modern **NP-complete**) if:

1. `L in NP`, and
2. `SATISFIABILITY <= L`.

Consequently (Corollary 1), `P = NP` if and only if any complete problem lies in `P`. Karp's **Main Theorem** establishes completeness across a tree of polynomial-time reductions spanning **21 fundamental combinatorial, graph-theoretic, packing, scheduling, and number problems**, starting from `SATISFIABILITY` and branching through:

- **Logic & Integer Programming**: `SATISFIABILITY`, `0-1 INTEGER PROGRAMMING`, `3-SAT`.
- **Graph & Network Problems**: `CLIQUE`, `SET PACKING`, `NODE COVER` (Vertex Cover), `SET COVERING`, `FEEDBACK NODE SET`, `FEEDBACK ARC SET`, `DIRECTED HAMILTON CIRCUIT`, `UNDIRECTED HAMILTON CIRCUIT`, `CHROMATIC NUMBER`, `CLIQUE COVER`, `STEINER TREE`, `MAX CUT`.
- **Partition, Covering & Arithmetic**: `EXACT COVER`, `HITTING SET`, `3-DIMENSIONAL MATCHING`, `KNAPSACK`, `JOB SEQUENCING`, `PARTITION`.

## 3. Enduring Systems and Spec-Gen Relevance

Karp's reduction tree transformed NP-completeness from an isolated theorem about propositional logic into a practical engineering diagnostic: when a scheduling, routing, resource-allocation, or constraint-packing specification encodes any of Karp's 21 structures (such as `SET COVERING`, `KNAPSACK`, or `0-1 INTEGER PROGRAMMING`), exact worst-case polynomial-time algorithms are unlikely to exist, directing system architects toward approximation algorithms, fixed-parameter tractable restrictions, or ILP/SAT solvers.

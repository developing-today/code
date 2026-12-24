# Research Supplement: Stephen A. Cook (1971) -- _The Complexity of Theorem-Proving Procedures_

- **Track / Cells**: Track A (`A802-A804`)
- **Batch**: `21513-b605` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Stephen A. Cook, _The Complexity of Theorem-Proving Procedures_, Proceedings of the Third Annual ACM Symposium on Theory of Computing (STOC '71), May 1971, pp. 151-158: https://www.cs.toronto.edu/~sacook/homepage/1971.pdf
  - ACM Digital Library DOI: https://doi.org/10.1145/800157.805047

## 1. Historical Context and Core Contribution

Cook's 1971 STOC paper established the theory of NP-completeness (independently proved by Leonid Levin in 1973, now known as the Cook-Levin theorem) without yet using the modern acronym "NP". Cook denotes the class of languages recognized deterministically in polynomial time as `L*` (modern **P**) and studies languages accepted by polynomial time-bounded nondeterministic Turing machines (modern **NP**).

To compare problem difficulty, Cook introduces **query machines** (multitape Turing machines equipped with a query tape and query/yes/no oracle states) and defines **P-reducibility** (polynomial-time Turing reducibility, later known as Cook reductions): a set `S` is P-reducible to `T` if `S` can be recognized in polynomial time by a deterministic query machine with an oracle for `T`.

## 2. Theorem 1 and the 3-Literal / Subgraph Reductions

1. **Theorem 1 (DNF Tautologies / SAT)**: Cook proves that if any set of strings `S` is accepted by a nondeterministic Turing machine within polynomial time, then `S` is P-reducible to `{DNF tautologies}` (equivalently, via negation, Boolean satisfiability in CNF). The proof encodes the entire polynomial-size space-time computation tableau of a nondeterministic Turing machine as a propositional formula.
2. **Splitting to 3 literals per term (`D3` / 3-SAT)**: Any conjunction term `R1 & R2 & ... & Rs` with `s > 3` is split by introducing a fresh variable `P` into `(P & R3 & ... & Rs) v (~P & R1 & R2)` until every term has at most three literals, preserving tautologyhood. Cook contrasts this with the 2-literal case (modern 2-SAT, in P), identifying the exact phase boundary between 2 and 3.
3. **Subgraph Isomorphism equivalence**: Cook reduces `D3` tautologies to the subgraph isomorphism problem by constructing a complete graph `G1` on `k` vertices (one per term) and a graph `G2` with one vertex per literal occurrence, connecting vertices from distinct terms whenever they are not complementary literals. The formula has a falsifying assignment if and only if `G1` embeds as a subgraph of `G2`.

## 3. Open Problems Noted in 1971 and Modern Implications

- **The `L*` vs. `{tautologies}` conjecture**: Cook conjectures that `{tautologies}` is not in `L*` (equivalent to `P != NP`), noting that a proof would be a major breakthrough in complexity theory.
- **Unplaced problems in 1971**: Cook explicitly records two natural problems he could not place in the same polynomial equivalence class: `{primes}` (primality testing, later proved in P by AKS in 2002) and `{isomorphic graph pairs}` (graph isomorphism, still open with respect to P and NP-completeness, with Babai's quasipolynomial-time algorithm).
- **Engineering impact**: Cook's tableau reduction underpins modern bounded model checking, SAT/SMT-based formal verification, and specification synthesis, where verification obligations are lowered directly to CNF SAT instances.

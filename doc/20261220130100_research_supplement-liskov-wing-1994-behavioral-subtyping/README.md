# Research Supplement: Liskov & Wing (1994) -- A Behavioral Notion of Subtyping

- **Batch**: `21513-b443` (`offset-producer-seat`)
- **Cells**: `A589-A591` (Track A -- Foundational Computer Science & Systems Literature)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Barbara Liskov and Jeannette M. Wing, "A Behavioral Notion of Subtyping," _ACM Transactions on Programming Languages and Systems (TOPLAS)_, Vol. 16, No. 6, pp. 1811-1841, November 1994 ([DOI: `10.1145/197320.197383`](https://doi.org/10.1145/197320.197383))
  - [DBLP Bibliography: Barbara Liskov](https://dblp.org/pid/l/BarbaraLiskov)

## 1. Core Thesis (The Liskov Substitution Principle)

Liskov and Wing formalize behavioral subtyping for object-oriented systems with mutable, aliased objects: if $\phi(x)$ is a property provable about objects $x$ of supertype $T$, then $\phi(y)$ should remain provable for objects $y$ of subtype $S$. Signature compatibility alone (method names and parameter/return types) is insufficient because subtypes can silently violate invariants or state-transition expectations relied upon by clients reasoning solely in terms of $T$'s specification.

## 2. Formal Proof Obligations

To establish that $S$ is a behavioral subtype of $T$ via an abstraction function $A$ mapping $S$'s value space to $T$'s value space:

1. **Signature Rule**:
   - Contravariance of method argument types, covariance of result types, and subtype exceptions must be a subset of supertype exceptions.
2. **Methods Rule (Pre/Postconditions)**:
   - Preconditions may only be weakened (supertype precondition implies subtype precondition).
   - Postconditions may only be strengthened (subtype postcondition implies supertype postcondition under the abstraction mapping $A$).
3. **Properties Rule (Invariants & History Constraints)**:
   - **State Invariants**: Every subtype state invariant must imply the supertype's state invariant.
   - **History Constraints**: Any reflexive, transitive predicate over consecutive states (e.g., monotonicity or immutability guarantees) satisfied by $T$ must also be preserved by all methods of $S$, including _extension methods_ added by $S$ that do not exist on $T$.

## 3. Why Mutable Aliasing Matters

In the presence of shared mutable references, an extra mutator introduced only on subtype $S$ can violate a supertype history constraint observed through an alias typed as $T$ (for example, adding a mutator to a subtype of an immutable bag). The history constraint rule explicitly closes this loophole without banning subtype extensions.

## 4. Verification & Design Takeaways for Spec-Gen

- Trait and interface contract test suites in Rust/TypeScript should encode supertype invariants and state-transition history constraints as shared property tests executed against every concrete implementation.
- API evolution checks should flag strengthened preconditions, weakened postconditions, or newly introduced mutators that break immutability or monotonicity invariants of a base abstraction.

# CALM Theorem, Monotonic Lattices, and Coordination-Free Convergence

- **Workstream**: `#21513` (Refs `#18437`, `#20785`)
- **Track / Cells**: Track H (`H46`, `H47`, `H48`)
- **Status**: Additive research supplement (touches no frozen `2026-12-02` track records)
- **Producer seat / batch**: `code-producer-seat` / `21513-b38`
- **Date (UTC)**: `2026-12-12T00:02:00Z`

## 1. Purpose and Scope

Local-first applications must remain available while offline and converge deterministically when peers reconnect, without requiring a central coordinator for everyday edits. This supplement connects the CALM theorem, join-semilattice CRDT foundations, Hydro's Rust lattice runtime, and Jepsen's consistency hierarchy to establish a crisp boundary between operations `pkgs/id` can execute coordination-free and invariants that genuinely require consensus.

## 2. Primary Precedents and Mechanisms

### H46: The CALM Theorem (Consistency As Logical Monotonicity)

- **Core Result**: Hellerstein and Alvaro proved that a distributed program has a consistent, coordination-free implementation if and only if it is _logically monotonic_ -- adding new facts/messages only grows the output and never retracts previously emitted conclusions ([Keeping CALM, arXiv:1901.01930](https://arxiv.org/abs/1901.01930)).
- **Where Coordination Is Unavoidable**: Non-monotonic operations -- such as global uniqueness checks ("claim username X if nobody else has"), bounded quota decrements ("prevent balance < 0"), or destructive garbage collection ("delete blob only if zero peers reference it") -- inherently require coordination or explicit conflict compensation.

### H47: Bounded Join-Semilattices and State-Based CRDTs

- **Mathematical Guarantee**: Shapiro et al. formalized state-based CRDTs as bounded join-semilattices whose merge operator (`join`) is commutative, associative, and idempotent (ACID-free Strong Eventual Consistency), tolerating arbitrary message reordering, duplication, and network partitions ([Shapiro et al., Inria RR-7506](https://inria.hal.science/inria-00555588/)).
- **Rust Lattice Composition (`Hydro`)**: The Hydro project demonstrates composing Rust lattice types (`SetUnion`, `MapUnion`, `Max`, `DomPair`) into streaming dataflows where monotonicity is checked at the type level, isolating coordination barriers explicitly ([hydro-project/hydro](https://github.com/hydro-project/hydro)).

### H48: Local-First Ideals and Consistency Model Boundaries

- **Local-First Principles**: Ink & Switch's seven ideals prioritize instant local writes, multi-device sync, offline work, and long-term user ownership -- all of which depend on keeping the core document mutation path monotonic and coordination-free ([Ink & Switch: Local-First Software](https://www.inkandswitch.com/local-first/)).
- **Consistency Map Clarity**: Jepsen's consistency hierarchy clarifies that Strong Eventual Consistency / Causal Consistency sit strictly below Linearizability; documenting which ID operations guarantee causal convergence versus which require leader/quorum serialization prevents subtle user-facing surprises ([Jepsen Consistency Models](https://jepsen.io/consistency)).

## 3. Comparative Design Matrix

| Operation Class in ID                  | Monotonic?                | Needs Coordination?         | Recommended Representation                  |
| :------------------------------------- | :------------------------ | :-------------------------- | :------------------------------------------ |
| Append immutable content blob / event  | Yes                       | No                          | Content-addressed set union                 |
| Add tag / link / annotation            | Yes                       | No                          | Observed-remove set (OR-Set)                |
| Edit note text / metadata concurrently | Yes (via causal lattice)  | No                          | Text CRDT / LWW-Element-Map                 |
| Claim globally unique human handle     | No (uniqueness check)     | Yes (or namespace-scoped)   | Scoped `peer_id/name` or consensus registry |
| Hard-delete / GC unreferenced blob     | No (global absence check) | Yes (epoch / lease barrier) | Tombstone first, coordinated GC sweep later |

## 4. Concrete Implications for `pkgs/id`

1. **Keep the hot authoring path 100% monotonic**: Notes, tags, links, and attachments should compose as join-semilattices so offline devices never block on remote consensus.
2. **Isolate non-monotonic invariants explicitly**: Namespace human-readable names per authority/key rather than enforcing global uniqueness, and separate logical tombstones (coordination-free) from physical garbage collection (epoch-gated).
3. **Property-test lattice laws**: Verify commutativity, associativity, and idempotency (`merge(a, b) == merge(b, a)`, `merge(a, a) == a`) on every replicated state type in `pkgs/id`.

## 5. Primary Sources (Verified HTTP 200)

1. Joseph M. Hellerstein & Peter Alvaro, _Keeping CALM: When Distributed Consistency is Easy_ (arXiv:1901.01930): https://arxiv.org/abs/1901.01930
2. Marc Shapiro et al., _A Comprehensive Study of Convergent and Commutative Replicated Data Types_ (Inria RR-7506): https://inria.hal.science/inria-00555588/
3. Kyle Kingsbury, _Jepsen: Consistency Models_: https://jepsen.io/consistency
4. Hydro Project, _Hydro / Lattice-Based Distributed Programming in Rust_ (GitHub): https://github.com/hydro-project/hydro
5. Martin Kleppmann et al., _Local-First Software_ (Ink & Switch): https://www.inkandswitch.com/local-first/

- **Core Result**: Hellerstein and Alvaro proved that a distributed program has a consistent, coordination-free implementation if and only if it is _logically monotonic_ -- adding new facts/messages only grows the output and never retracts previously emitted conclusions ([Keeping CALM, arXiv:1901.01930](https://arxiv.org/abs/1901.01930)).
  | Operation Class in ID | Monotonic? | Needs Coordination? | Recommended Representation |
  | :--- | :--- | :--- | :--- |
  | Append immutable content blob / event | Yes | No | Content-addressed set union |
  | Add tag / link / annotation | Yes | No | Observed-remove set (OR-Set) |
  | Edit note text / metadata concurrently | Yes (via causal lattice) | No | Text CRDT / LWW-Element-Map |
  | Claim globally unique human handle | No (uniqueness check) | Yes (or namespace-scoped) | Scoped `peer_id/name` or consensus registry |
  | Hard-delete / GC unreferenced blob | No (global absence check) | Yes (epoch / lease barrier) | Tombstone first, coordinated GC sweep later |

1. Joseph M. Hellerstein & Peter Alvaro, _Keeping CALM: When Distributed Consistency is Easy_ (arXiv:1901.01930): https://arxiv.org/abs/1901.01930
2. Marc Shapiro et al., _A Comprehensive Study of Convergent and Commutative Replicated Data Types_ (Inria RR-7506): https://inria.hal.science/inria-00555588/
3. Kyle Kingsbury, _Jepsen: Consistency Models_: https://jepsen.io/consistency
4. Hydro Project, _Hydro / Lattice-Based Distributed Programming in Rust_ (GitHub): https://github.com/hydro-project/hydro
5. Martin Kleppmann et al., _Local-First Software_ (Ink & Switch): https://www.inkandswitch.com/local-first/

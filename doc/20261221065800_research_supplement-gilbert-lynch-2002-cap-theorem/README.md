# Research Supplement: Gilbert & Lynch (2002) -- Brewer's Conjecture and the CAP Theorem

- **Track / Slice**: Track A (`A637-A639`)
- **Batch**: `21513-b479` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Seth Gilbert and Nancy Lynch, _Brewer's Conjecture and the Feasibility of Consistent, Available, Partition-Tolerant Web Services_, ACM SIGACT News, Vol. 33, No. 2, pp. 51-59, June 2002, DOI `10.1145/564585.564601` (Semantic Scholar: `https://www.semanticscholar.org/paper/Brewer%27s-conjecture-and-the-feasibility-of-web-Gilbert-Lynch/bbe7a291e74d12d0bcad6f623d8a13e084b83255`; Papers We Love summary: `https://paperswelove.org/papers/brewers-conjecture-and-the-feasibility-of-consiste-3ede9170/`)

## 1. Formalization of the Three Properties

Gilbert and Lynch formalize Eric Brewer's PODC 2000 conjecture for a distributed read/write data service in an asynchronous network model using three exact definitions:

- **Atomic Consistency (Linearizability)**: Every read and write operation appears to take effect atomically at some point between its invocation and response, matching a single global sequential order (Herlihy & Wing, 1990).
- **Availability**: Every request received by a non-failing node in the system must eventually result in a response (termination).
- **Partition Tolerance**: The network is allowed to lose arbitrarily many messages sent between nodes (splitting the system into disconnected components).

## 2. Asynchronous Impossibility Proof Sketch

The core theorem proves it is **impossible** in an asynchronous network to implement a read/write data object that guarantees atomic consistency, availability, and partition tolerance simultaneously:

1. Partition the nodes into two non-empty disjoint subsets $G_1$ and $G_2$, dropping all messages between $G_1$ and $G_2$.
2. Issue a write of a new value $v_1 \neq v_0$ (initial value) to a node in $G_1$. By **Availability**, the write must terminate and return even though no message can reach $G_2$.
3. After the write completes in real time, issue a read to a node in $G_2$. By **Availability**, the read must also terminate.
4. By **indistinguishability**, the execution observed by $G_2$ is identical to an execution in which the write in $G_1$ never occurred; therefore $G_2$ must return $v_0$, violating **Atomic Consistency** (linearizability).

## 3. Partially Synchronous Model and Relaxations

Gilbert and Lynch also analyze the **partially synchronous** model (where nodes have clocks or bounded message delays after some unknown stabilization time) and show how systems navigate the impossibility:

- **Sacrifice Availability during Partitions (CP)**: Block or reject operations on the minority side of a partition until communication resumes or a quorum is reached.
- **Sacrifice Atomic Consistency (AP)**: Return potentially stale values during partitions and converge later (e.g., eventual, causal, or session consistency).
- **Practical Extension (PACELC)**: Later work (Abadi, 2012) extends CAP by noting that even in the absence of partitions (`E`), distributed databases still trade off latency (`L`) against consistency (`C`).

## 4. Specification-Generation Relevance

1. **Precise Consistency Contracts**: Specs must explicitly state whether a replicated endpoint guarantees linearizability (requiring quorum/abort under partition) or weaker convergence semantics (allowing local reads under partition).
2. **Indistinguishability as a Verification Primitive**: Partition-indistinguishability counterexamples provide a minimal two-component test harness for verifying whether a protocol's safety invariants hold under arbitrary message drops.

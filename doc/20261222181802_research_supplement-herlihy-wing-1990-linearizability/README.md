# Research Supplement: Herlihy and Wing (1990) -- Linearizability: A Correctness Condition for Concurrent Objects

- **Programme**: `developing-today/code #20785` / `#21513` (`Refs #18437`)
- **Track / Items**: Track A (`A727-A729`)
- **Batch**: `21513-b547` (`code-producer-seat`)
- **Primary Source**:
  - Maurice P. Herlihy and Jeannette M. Wing (July 1990), _Linearizability: A Correctness Condition for Concurrent Objects_, ACM Transactions on Programming Languages and Systems (TOPLAS) 12(3): 463-492: https://cs.brown.edu/people/mph/HerlihyW90/p463-herlihy.pdf

## 1. Concurrent System Model and Histories (A727)

Herlihy and Wing (1990) model a concurrent system as a finite collection of sequential threads of control (**processes**) communicating through shared typed **objects** -- a unified abstraction spanning both shared-memory data structures and message-passing queues. Each object has a unique name and a type defining its valid states and primitive operations.

- **Events and Operations**: Execution is represented as a **history** `H`, a finite sequence of invocation (`inv(e)`) and response (`res(e)`) events written `[q inv/res A]` for object `q` and process `A`.
- **Subhistories**: The process subhistory `H | P` restricts `H` to events of process `P`; the object subhistory `H | x` restricts `H` to events on object `x`.
- **Real-Time Precedence (`<_H`)**: Operation `e0` precedes `e1` in `H` (`e0 <_H e1`) if `res(e0)` appears before `inv(e1)` in `H`. Operations unrelated by `<_H` are **concurrent**. If `H` is sequential, `<_H` is a total order.

## 2. Formal Definition of Linearizability (A728)

Intuitively, linearizability captures two requirements: (1) every operation appears to take effect instantaneously at some point between its invocation and its response, and (2) the global order preserves the real-time order of all non-concurrent operations.

Formally, a history `H` is **linearizable** if it can be extended (by appending zero or more matching response events for pending invocations) to a history `H'` such that:

- **L1 (Sequential Equivalence)**: `complete(H')` (dropping any remaining uncompleted pending invocations) is equivalent to some legal sequential history `S` (i.e., for every process `P`, `complete(H') | P = S | P`, and `S` satisfies each object's sequential specification).
- **L2 (Real-Time Order Preservation)**: `<_H` is a subset of `<_S` (whenever `e0` finished before `e1` began in real time, `e0` precedes `e1` in `S`).

An object is **linearizable** if all of its concurrent histories are linearizable with respect to its sequential specification.

## 3. Locality (Theorem 1) and Nonblocking Property (Theorem 2) (A729)

Herlihy and Wing prove two structural theorems that distinguish linearizability from weaker or non-local conditions such as sequential consistency and serializability:

### Theorem 1 -- Locality (Composability)

> `H` is linearizable if and only if, for every object `x`, the object subhistory `H | x` is linearizable.

- **Proof Idea**: Given a legal linearization order `<_x` for each object `x`, take the transitive closure `<` of the union of all `<_x` and `<_H`. If a cycle existed, choosing a minimal cycle shows it cannot stay within a single object `x` (which would violate `x`'s own linearizability) and cannot span multiple objects because cross-object edges arise solely from `<_H` real-time precedence, which is irreflexive and transitive. Thus `<` is a partial order whose topological sort yields a valid global sequential history `S`.
- **Practical Impact**: Engineers can design, specify, and verify each concurrent object independently and compose them into a larger system without breaking linearizability.

### Theorem 2 -- Nonblocking Property

> Linearizability is a **nonblocking** property: a pending invocation of a total operation is never required to wait for another pending invocation to complete.

- **Clarification**: Blocking or deadlock may still occur as artifacts of a particular lock-based implementation, but waiting is never forced by the linearizability correctness condition itself (unlike strict serializability or blocking transaction schedules).

## 4. Engineering Takeaways for Concurrency and Storage Specs

- **Specify Objects via Sequential Axioms + Linearization Points**: Leverage Theorem 1 (locality) by proving each shared component linearizable independently rather than reasoning over global interleaved schedules.
- **Distinguish Safety from Progress**: Verify linearizability (safety) separately from lock-free or wait-free progress guarantees, remembering that Theorem 2 confirms linearizability imposes no inherent blocking barrier on total operations.
- **Test Real-Time Stale Reads Explicitly**: Property-based checkers (e.g., Jepsen/Porcupine) should flag histories where a read returns stale state after a completed write -- the canonical violation of L2.

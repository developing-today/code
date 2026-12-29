# Research Supplement: Linearizability vs Serializability vs Strict Serializability

- **Batch**: `21513-b90` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A118`-`A120`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement clarifies the formal boundary between **Linearizability** (Herlihy & Wing, ACM TOPLAS 1990), **Serializability**, and **Strict Serializability** (external consistency), grounded in [Linearizability -- Wikipedia](https://en.wikipedia.org/wiki/Linearizability) and [Linearizability: Consistency & Transactions](https://www.vetoralabs.com/system-design/concepts/consistency/linearizability). It explains why linearizability and serializability are orthogonal (neither implies the other), why linearizability is **compositional (local)** while serializability is not, and how real-time ordering interacts with multi-object transactions.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Linearizability (Herlihy & Wing, 1990)

A concurrent history over single-object operations is **linearizable** if and only if:

1. Every operation appears to take effect instantaneously at a single **linearization point** strictly between its **invocation** and its **response**.
2. The resulting sequential order obeys the object's sequential specification.
3. **Real-Time Ordering Guarantee**: If operation `A` completes (responds) before operation `B` is invoked in real time, then `A` MUST precede `B` in the linearization order -- regardless of whether `A` and `B` were issued by different clients with no in-band communication.

- **Scope**: Single-object (individual register, key, lock, or queue) property.
- **Locality / Compositionality**: A crucial theorem of Herlihy & Wing (1990) is that linearizability is **local**: a system composed of multiple independently linearizable objects `X` and `Y` is automatically linearizable as a whole.

### 2.2 Serializability

A transactional history over multi-object transactions is **serializable** if its outcome is equivalent to _some_ serial execution order of the committed transactions.

- **No Real-Time Constraint**: Pure serializability permits reordering two non-overlapping transactions `T1` and `T2` even if `T1` finished before `T2` began, as long as the resulting serial schedule is valid. For example, a read-only transaction `T2` starting after `T1` committed may legally observe the state _before_ `T1` under pure serializability (stale reads are allowed).
- **Non-Compositional**: Two independently serializable databases `DB1` and `DB2` do **not** automatically form a serializable system when transactions span both (cycle `T1 -> T2` on `DB1` and `T2 -> T1` on `DB2`).

### 2.3 Strict Serializability (External Consistency)

**Strict Serializability** is the conjunction of **Serializability** (multi-object transactional atomicity/isolation) and **Linearizability** (real-time ordering): transactions appear to execute in a serial order consistent with the real-time precedence of non-overlapping transactions.

## 3. Comparative Matrix & Engineering Implications

| Model                      | Scope                     | Real-Time Recency?                                     | Compositional (Local)?         | Representative Systems                                                          |
| -------------------------- | ------------------------- | ------------------------------------------------------ | ------------------------------ | ------------------------------------------------------------------------------- |
| **Linearizability**        | Single object / key       | Yes (once write responds, all subsequent reads see it) | Yes                            | etcd (linearizable reads), ZooKeeper (writes + `sync`), Raft registers          |
| **Serializability**        | Multi-object transactions | No (stale serial order allowed)                        | No                             | PostgreSQL `SERIALIZABLE` (SSI) on a single node without external-time ordering |
| **Strict Serializability** | Multi-object transactions | Yes (real-time order preserved across transactions)    | Yes (for non-overlapping txns) | Google Spanner (TrueTime commit-wait), single-leader strict 2PL                 |

- **Design Takeaway**: Do not assume a linearizable key-value store gives multi-key transactional isolation (two separate linearizable writes to keys `A` and `B` can still be observed mid-flight by a reader), and do not assume a serializable database prevents stale reads across out-of-band client notifications unless it enforces strict serializability.

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Linearizability -- Wikipedia (Herlihy & Wing, ACM TOPLAS 1990)](https://en.wikipedia.org/wiki/Linearizability)
- [Linearizability -- Consistency & Transactions (Vetora)](https://www.vetoralabs.com/system-design/concepts/consistency/linearizability)
  A transactional history over multi-object transactions is **serializable** if its outcome is equivalent to _some_ serial execution order of the committed transactions.
- **No Real-Time Constraint**: Pure serializability permits reordering two non-overlapping transactions `T1` and `T2` even if `T1` finished before `T2` began, as long as the resulting serial schedule is valid. For example, a read-only transaction `T2` starting after `T1` committed may legally observe the state _before_ `T1` under pure serializability (stale reads are allowed).
  | Model | Scope | Real-Time Recency? | Compositional (Local)? | Representative Systems |
  | --- | --- | --- | --- | --- |
  | **Linearizability** | Single object / key | Yes (once write responds, all subsequent reads see it) | Yes | etcd (linearizable reads), ZooKeeper (writes + `sync`), Raft registers |
  | **Serializability** | Multi-object transactions | No (stale serial order allowed) | No | PostgreSQL `SERIALIZABLE` (SSI) on a single node without external-time ordering |
  | **Strict Serializability** | Multi-object transactions | Yes (real-time order preserved across transactions) | Yes (for non-overlapping txns) | Google Spanner (TrueTime commit-wait), single-leader strict 2PL |

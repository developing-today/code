# Research Supplement: Eswaran et al. (1976) -- The Notions of Consistency and Predicate Locks in a Database System

- **Batch**: `21513-b500` (`code-producer-seat`, Track A `A664-A666`)
- **Primary Source**: K. P. Eswaran, J. N. Gray, R. A. Lorie, I. L. Traiger, _The Notions of Consistency and Predicate Locks in a Database System_, Communications of the ACM, Vol. 19, No. 11, pp. 624-633, November 1976, DOI `10.1145/360363.360369` ([IBM Research](https://research.ibm.com/publications/the-notions-of-consistency-and-predicate-locks-in-a-database-system)).
- **Related Literature**: J. Gray (1978), _Notes on Data Base Operating Systems_; H. Berenson et al. (1995), _A Critique of ANSI SQL Isolation Levels_; P. A. Bernstein et al. (1987), _Concurrency Control and Recovery in Database Systems_.

## 1. Historical Significance and Core Contributions

Eswaran et al. (1976) laid the formal theoretical foundation for transactional concurrency control in relational database management systems. Developed during the IBM System R project, the paper established three enduring pillars:

1. **Formal definition of database consistency and serializability**: A database is consistent when it satisfies a set of integrity assertions; each individual transaction preserves consistency if run alone, and a concurrent schedule is consistent if it is equivalent to some serial execution of the transactions.
2. **Two-Phase Locking (2PL) theorem**: Proving that if every transaction is well-formed (locks entities before accessing them and eventually unlocks them) and two-phase (acquires all locks in a growing phase before releasing any lock in a shrinking phase), then any legal schedule is serializable -- and conversely, violating 2PL admits non-serializable schedules.
3. **The Phantom Problem and Predicate Locks**: Demonstrating that locking only existing physical records is insufficient for serializability when transactions insert or delete records, and proposing **predicate locks** over logical subsets of the database.

## 2. Two-Phase Locking and Schedule Correctness

A transaction is **well-formed** if it requests a lock on every entity before reading or writing it and unlocks every entity it locks before terminating. A transaction is **two-phase** if it never acquires a new lock after releasing any lock.

- **Sufficiency**: Any schedule of well-formed, two-phase transactions is equivalent to a serial schedule (ordered by each transaction's lock point).
- **Necessity**: If any transaction is not two-phase (releases a lock and later acquires another), there exists another well-formed, two-phase transaction that can interleave with it to produce an inconsistent, non-serializable schedule.
- **Strict 2PL in practice**: Holding write locks (or all locks) until commit/abort avoids cascading aborts when transactions roll back.

## 3. Physical vs. Logical Locking and the Phantom Problem

Even under strict 2PL on individual physical rows, a **phantom** anomaly occurs when:

1. Transaction `T1` scans all rows matching predicate `P` (e.g., `department = 'eng'`), locking every existing matching row.
2. Transaction `T2` inserts a new row satisfying `P` (which did not exist when `T1` acquired physical row locks) and commits.
3. Transaction `T1` re-executes the query or computes an aggregate over `P` and observes the newly inserted "phantom" row, violating serializability.

Eswaran et al. argue that transactions must therefore lock a **logical subset** of the database defined by a predicate `(R, P, a)` -- relation `R`, selection predicate `P`, and access mode `a` (shared/exclusive) -- rather than merely locking currently materialized tuples.

## 4. Implementation Trade-Offs and Modern Legacy

- **General predicate-lock satisfiability cost**: Checking whether two arbitrary boolean predicates `P1` and `P2` have a non-empty intersection (`P1 AND P2` satisfiable) is NP-complete in general and expensive in the lock manager hot path.
- **Practical approximations**: Because general predicate locking proved too costly, commercial and open-source databases evolved practical approximations directly inspired by this paper:
  - **Index-range / next-key / gap locking** (e.g., InnoDB/MySQL, SQL Server) locking ranges in B-tree indexes.
  - **SIREAD predicate locks in Serializable Snapshot Isolation (SSI)** (e.g., PostgreSQL) tracking coarse-grained relation/page/tuple predicate locks for rw-antidependency cycle detection without blocking writers.

## 5. References

1. K. P. Eswaran, J. N. Gray, R. A. Lorie, I. L. Traiger, _The Notions of Consistency and Predicate Locks in a Database System_, CACM 19(11), November 1976: https://research.ibm.com/publications/the-notions-of-consistency-and-predicate-locks-in-a-database-system

# Research Supplement: Virtual Synchrony in ISIS (Birman & Joseph, SOSP 1987) (A502-A504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b378` / `A502-A504` (Track A)
- **Primary Sources**:
  - Kenneth P. Birman and Thomas A. Joseph, _Exploiting Virtual Synchrony in Distributed Systems_, Proceedings of the 11th ACM Symposium on Operating Systems Principles (SOSP '87), December 1987, pp. 123-138: https://www.cs.cornell.edu/home/rvr/sys/p123-birman.pdf
  - DBLP Record (`SOSP 1987`): https://dblp.org/db/conf/sosp/sosp87

## 1. System Model and the Virtual Synchrony Abstraction

Developed in the ISIS toolkit at Cornell for processes with disjoint address spaces communicating over a LAN under a crash-stop failure model (a site crash halts all resident processes and loses volatile state), **virtual synchrony** provides a programming illusion in which distributed broadcasts, group membership changes, and failure notifications appear to occur atomically and in the same lock-step order everywhere.

Underneath that abstraction, ISIS executes communication highly concurrently and asynchronously so applications gain synchronous-style reasoning without paying full lock-step latency on every message.

## 2. The Three Atomic Multicast Primitives

ISIS layers higher-level replication, group RPC, and locking tools over three ordered broadcast primitives:

1. **`GBCAST` (Group Broadcast)**: Totally ordered relative to **all** other broadcasts (`ABCAST`, `CBCAST`, and other `GBCAST`s). Used for group membership updates and system-synthesized failure notifications ("failure GBCAST") delivered to surviving group members (and waiting clients) when a process crashes.
2. **`ABCAST` (Atomic / Total-Order Broadcast)**: Parameterized by a label; totally ordered relative to `GBCAST`s and all other `ABCAST`s sharing the same label (preserving sender FIFO order). Enables globally deterministic request disposition and replicated mutual-exclusion locks.
3. **`CBCAST` (Causal Broadcast)**: Preserves potential causality relative to `GBCAST`s and causally linked broadcasts without optimistic rollback. Asynchronous chains of `CBCAST`s cannot leave gaps across sender crashes, eliminating the need for application-level resynchronization timestamps.

## 3. Composing Primitives in Practice

A canonical ISIS pattern mixes `ABCAST` and `CBCAST`: a process acquires a distributed lock on a replicated resource using `ABCAST` (strong total order), then propagates updates to the locked resource asynchronously using lower-cost `CBCAST` while maintaining causal consistency across all replicas and group membership views.

## 4. Architecture and Verification Notes

- Virtual synchrony cleanly separates membership view consensus (`GBCAST`) from data-plane ordering (`CBCAST`/`ABCAST`), influencing later view-stamped replication and modern group-communication engines.
- Timeout-based failure detection in asynchronous networks can still conflate transient overload with crashes, so systems must bound split-brain behavior when network partitions occur.
  - Kenneth P. Birman and Thomas A. Joseph, *Exploiting Virtual Synchrony in Distributed Systems*, Proceedings of the 11th ACM Symposium on Operating Systems Principles (SOSP '87), December 1987, pp. 123-138: https://www.cs.cornell.edu/home/rvr/sys/p123-birman.pdf

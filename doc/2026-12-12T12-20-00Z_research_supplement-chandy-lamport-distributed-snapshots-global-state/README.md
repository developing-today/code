# Track A Supplement (A79-A81): Chandy-Lamport Distributed Snapshot Algorithm & Consistent Global States

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus & Fault Tolerance) -- `A79`, `A80`, `A81`
- **Created**: 2026-12-12T12:20:00Z

## 1. Scope & Motivation

Capturing a consistent global state across an asynchronous distributed system
without a shared physical clock and without pausing application traffic is
foundational to distributed checkpointing, deadlock detection, and termination
detection. K. Mani Chandy and Leslie Lamport (ACM TOCS, 1985) solved this using
lightweight control markers piggybacked onto existing FIFO communication
channels so each process records both its local state and the exact set of
in-transit messages.

## 2. Algorithm Rules & Correctness Properties (`A79`)

| Component / Rule                               | Protocol Behavior                                                                                                                                                                        | Invariant Guaranteed                                                                                  |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| **System Model**                               | Finite set of processes connected by directed, reliable, FIFO, finite-delay channels; no global clock                                                                                    | Ensures markers partition every channel's message stream into pre-snapshot and post-snapshot messages |
| **Marker-Sending Rule**                        | Immediately after process `p` records its local state (before sending any further application messages), `p` sends one `marker` on every outgoing channel                                | Prevents any post-snapshot message from arriving before the marker on a FIFO channel                  |
| **Marker-Receiving Rule (First Marker)**       | If process `q` has not recorded its state upon receiving a marker on channel `c`, `q` records its local state, records channel `c`'s state as empty, and follows the marker-sending rule | Initiates local capture lazily and guarantees zero causal inversions across the cut                   |
| **Marker-Receiving Rule (Subsequent Markers)** | If `q` already recorded its state, `q` records channel `c`'s state as the ordered sequence of messages received on `c` after `q` recorded its state and before the marker arrived        | Captures all in-transit messages so conservation properties (e.g., total tokens/funds) hold           |

Key reachability property:

- The recorded global state `S*` may never have occurred simultaneously in wall-clock
  time, but `S*` is guaranteed to be **reachable** from the initial global state
  `S_init` when recording began, and the final state `S_final` when recording
  completes is reachable from `S*`. Therefore, any **stable property** `P`
  (once true, remains true -- such as deadlock or loss of a token) satisfies:
  `P(S_init) => P(S*)` and `P(S*) => P(S_final)`.

Primary references:

- K. M. Chandy & L. Lamport (1985) -- Distributed Snapshots: Determining Global States of Distributed Systems (ACM TOCS Vol. 3, No. 1, pp. 63-75): https://lamport.azurewebsites.net/pubs/chandy.pdf
- Papers We Love -- Distributed Snapshots Archival Summary: https://paperswelove.org/papers/distributed-snapshots-determining-global-states-of-285e71bf/
- TLA+ Dr. TLA+ Series -- Global Snapshot Formal Specification Reference: https://github.com/tlaplus/DrTLAPlus/blob/master/GSnapshot/README.md

## 3. Common Implementation Pitfalls (`A80`)

- **Violating the FIFO Channel Assumption**: Running Chandy-Lamport markers over
  unordered UDP or multi-connection load-balanced pools allows post-snapshot
  messages to overtake markers, corrupting cut consistency. Use Lai-Yang
  coloring when channels are non-FIFO.
- **Evaluating Non-Stable Properties on a Snapshot**: A Chandy-Lamport snapshot
  cannot reliably test transient predicates (e.g., "is queue depth currently
  zero?") because `S*` is an equivalent interleaving rather than a physical
  instant.
- **Unbounded In-Transit Channel Logs**: Under high throughput or slow marker
  propagation, recording every in-transit message on busy channels spikes memory
  unless streams align barriers or bound inflight buffers.

## 4. Checkpointing & Global-State Guidelines for ID (`A81`)

1. **Enforce Strict FIFO Transport for Barrier-Based Checkpoints**: Multiplex
   checkpoint markers onto the same ordered TCP/stream channels as data frames
   (as in Apache Flink's Asynchronous Barrier Snapshotting).
2. **Restrict Global Snapshot Assertions to Stable Predicates**: Use Chandy-Lamport
   cuts for durable recovery checkpoints, deadlock detection, and garbage
   collection of unreachable distributed state -- never for transient metrics.
3. **Require Strongly Connected Graph Coverage**: Verify every process is
   reachable along directed channels from the initiator so no partition stalls
   snapshot completion indefinitely.
   | Component / Rule | Protocol Behavior | Invariant Guaranteed |
   | --- | --- | --- |
   | **System Model** | Finite set of processes connected by directed, reliable, FIFO, finite-delay channels; no global clock | Ensures markers partition every channel's message stream into pre-snapshot and post-snapshot messages |
   | **Marker-Sending Rule** | Immediately after process `p` records its local state (before sending any further application messages), `p` sends one `marker` on every outgoing channel | Prevents any post-snapshot message from arriving before the marker on a FIFO channel |
   | **Marker-Receiving Rule (First Marker)** | If process `q` has not recorded its state upon receiving a marker on channel `c`, `q` records its local state, records channel `c`'s state as empty, and follows the marker-sending rule | Initiates local capture lazily and guarantees zero causal inversions across the cut |
   | **Marker-Receiving Rule (Subsequent Markers)** | If `q` already recorded its state, `q` records channel `c`'s state as the ordered sequence of messages received on `c` after `q` recorded its state and before the marker arrived | Captures all in-transit messages so conservation properties (e.g., total tokens/funds) hold |

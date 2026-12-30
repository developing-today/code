# Research Supplement: Skeen (1981) -- Nonblocking Commit Protocols (Three-Phase Commit)

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track A (`A697-A699`)
- **Batch**: `21513-b524` (`code-producer-seat`)
- **Canonical Sources**:
  - Dale Skeen, "Nonblocking Commit Protocols", Proceedings of the 1981 ACM SIGMOD International Conference on Management of Data, pp. 133-142 (1981): https://doi.org/10.1145/582318.582339

## Overview

Dale Skeen (1981) formalized the **blocking vulnerability** of standard Two-Phase Commit (2PC) -- where a coordinator crash while participants sit in the uncertain `Prepared` state forces survivors to block indefinitely -- and introduced the **Three-Phase Commit (3PC)** protocol. Skeen proved that in a synchronous, non-partitioning network with fail-stop site failures, inserting an intermediate `PreCommit` state eliminates blocking by establishing a strict state-separation invariant across participants.

## Finite-State Automaton and Nonblocking Invariant

1. **Fundamental Nonblocking Theorem**: Skeen modeled commit protocols as communicating finite-state automata and proved a protocol is nonblocking (under site failures without network partitions) if and only if its state graph contains:
   - No state that is **adjacent** to both a `Commit` state and an `Abort` state, and
   - No **non-committable** state adjacent to a `Commit` state.
2. **Three Phases**:
   - **Phase 1 (`CanCommit` / `Vote`)**: Coordinator solicits votes; participants enter `Prepared` (`Uncertain`) upon voting `Yes`.
   - **Phase 2 (`PreCommit`)**: If all vote `Yes`, coordinator broadcasts `PreCommit`. Upon receiving `PreCommit`, participants enter the **committable** `PreCommitted` state and reply `ACK`. No participant can reach `Commit` until every live participant has acknowledged `PreCommit` (or been ruled failed).
   - **Phase 3 (`DoCommit`)**: Once `PreCommit` ACKs arrive, coordinator logs `Commit` and broadcasts `DoCommit`.
3. **Termination Protocol**: If the coordinator crashes, a newly elected recovery coordinator queries surviving participants' states: if any survivor is `PreCommitted` or `Committed`, it drives the transaction to `Commit`; if all survivors are `Uncertain` or `Aborted`, it safely drives `Abort` (since no failed site could have committed without first passing through `PreCommit` globally).

## Limitations in Practice

- **Network Partition Vulnerability**: As Skeen himself subsequently proved (Skeen & Stonebraker 1983), 3PC violates atomicity under **network partitions** (one partition containing only `Uncertain` nodes aborts while another containing a `PreCommitted` node commits). Consequently, modern distributed databases achieve nonblocking atomic commit by replicating the transaction coordinator via consensus (Paxos Commit / Raft-backed 2PC) rather than deploying 3PC.

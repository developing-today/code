# Research Supplement: Garcia-Molina (1982) -- Elections in a Distributed Computing System

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track A (`A694-A696`)
- **Batch**: `21513-b522` (`code-producer-seat`)
- **Canonical Sources**:
  - Hector Garcia-Molina, "Elections in a Distributed Computing System", IEEE Transactions on Computers, Vol. C-31, No. 1, pp. 48-59 (January 1982): https://doi.org/10.1109/TC.1982.1675885

## Overview

Garcia-Molina (1982) formally defined the **distributed leader-election problem** in crash-prone and partitionable networks and introduced two classic coordinator election protocols: the **Bully Algorithm** (for synchronous, non-partitioning networks with fail-stop nodes) and the **Invitation Algorithm** (for networks that can suffer communication partitions and later heal into merged groups).

## Core Algorithms

1. **Bully Algorithm (Crash-Only Model)**:
   - Every node has a unique, totally ordered priority ID.
   - When node `P` detects that the current coordinator has timed out, `P` sends `ELECTION` messages to all nodes with higher IDs.
   - If no higher-ID node responds within a bounded timeout `T`, `P` declares itself coordinator and broadcasts `COORDINATOR` to all lower-ID nodes.
   - If a higher-ID node responds (`OK`), `P` steps back and waits for the winner's `COORDINATOR` announcement; the highest-ID live node "bullies" lower nodes out of leadership.
   - Worst-case message complexity is $O(N^2)$ when the lowest-ID node triggers an election; best-case is $O(N)$ when the second-highest node triggers it.
2. **Invitation Algorithm (Partitionable Networks)**:
   - Because network partitions make a single global coordinator impossible without blocking minority partitions, the Invitation Algorithm organizes nodes into dynamically numbered **groups**, each with its own local coordinator.
   - Coordinators periodically probe peer coordinators (`AreYouCoordinator`) and, upon discovering another live group after a partition heals, issue `INVITATION` messages to merge groups under a fresh group identifier and a single merged coordinator.

## Modern Relevance and Limitations

- **Synchrony Dependency**: The Bully Algorithm relies on accurate failure detection (bounded message delay + processing time); in asynchronous networks, slow links or GC pauses cause split-brain dual coordinators, motivating quorum-based consensus protocols (Paxos, Raft) for safety-critical state replication.

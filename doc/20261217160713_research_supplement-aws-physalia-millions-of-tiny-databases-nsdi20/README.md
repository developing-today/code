# Amazon Physalia (NSDI '20): Millions of Tiny Databases

- **Track / Cells**: Track A (`A406`, `A407`, `A408`)
- **Batch**: `21513-b306`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Paper**: Marc Brooker, Tao Chen, Fan Ping (AWS), _Millions of Tiny Databases_, USENIX NSDI 2020
- **Reference Summaries**:
  - http://muratbuffalo.blogspot.com/2020/03/millions-of-tiny-databases.html
  - https://blog.carlosgaldino.com/physalia-millions-of-tiny-databases.html

## Architectural Problem

Amazon Elastic Block Store (EBS) replicates block volumes using chain replication (`client -> primary -> replica`). When a storage node fails or becomes partitioned, EBS needs a strongly consistent transactional key-value configuration master to coordinate re-replication and membership transitions. Using a single large consensus cluster across an Availability Zone creates an unacceptably wide blast radius during network partitions or correlated infrastructure faults.

## Core Design: Cell-Scoped Tiny Paxos Databases

Physalia inverts the monolithic consensus cluster model by running **millions of tiny, independent transactional key-value databases**, each serving a small subset of EBS volumes:

- **7-node Paxos cells**: Each tiny database runs as a 7-node Paxos replication group, balancing fault tolerance against quorum latency and operational overhead.
- **Infrastructure- and topology-aware placement**: Cell members are placed deliberately close to the specific EC2 clients and EBS storage nodes they coordinate, while spreading replicas across distinct failure domains (racks, power, network switches).
- **Partition-localized availability**: Because a client, its EBS volume replicas, and its Physalia cell share local network fate where appropriate, a distant network partition elsewhere in the Availability Zone does not disrupt healthy volumes.
- **Bounded blast radius**: A software bug, overload spike, or hardware failure affecting one cell cannot cascade across millions of unrelated volumes.

## Multi-Layered Verification Strategy

Physalia's paper emphasizes practical formal and simulation-based testing integrated into daily engineering workflows:

1. **SimWorld deterministic simulation**: An in-IDE deterministic network and failure simulator allowing engineers to write unit tests in fewer than 10 lines of Java that execute in under 100 ms while injecting packet loss, reordering, node crashes, and corruption.
2. **Exhaustive protocol and linearizability testing**: TLC-inspired exhaustive packet-loss and reordering tests targeting Paxos edge cases, paired with **Jepsen** linearizability checks against real multi-node executions.
3. **TLA+ / TLC formal specifications**: Written not only for automated state-space model checking of safety invariants, but also maintained as living protocol documentation for the engineering team.

## Key Engineering Takeaways

- Partitioning consensus state into fine-grained, topology-aligned cells converts global availability hazards into localized, independent failure units.
- Fast deterministic simulation (`< 100 ms` unit-test feedback loops) dramatically increases how frequently engineers exercise distributed fault paths compared to slow cluster integration tests alone.
- **Paper**: Marc Brooker, Tao Chen, Fan Ping (AWS), _Millions of Tiny Databases_, USENIX NSDI 2020

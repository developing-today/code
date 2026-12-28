# Research Supplement: The LOCUS Distributed Operating System (Walker et al., SOSP 1983) (A496-A498)

- **Batch**: `21513-b374` (`code-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: B. Walker, G. Popek, R. English, C. Kline, & G. Thiel, _The LOCUS Distributed Operating System_, Proceedings of the 9th ACM Symposium on Operating Systems Principles (SOSP 1983), pp. 49-70, https://www.cs.princeton.edu/courses/archive/fall03/cs518/papers/locus.pdf

## 1. Network Transparency and Single-Tree Unix Naming

Built at UCLA and deployed operationally across 17 VAX-11/750 machines over Ethernet, LOCUS was a Unix-compatible distributed operating system designed around **high network transparency**: the cluster appeared to users and programs as a single computer, hiding machine boundaries during normal operation.

- **Global Naming Tree**: A single tree-structured filesystem hierarchy spans all machines in the cluster. Files and programs can be relocated dynamically across nodes with no change to pathnames or application semantics.
- **Transparent Distributed Execution**: Processes can execute remotely with identical filesystem and IPC visibility as local processes.
- **Measured Remote Overhead**: Even in a heavily optimized kernel implementation, accessing a remote page cost roughly 2x the CPU overhead of local access, and a remote `open` carried significantly higher latency than a fully local `open`.

## 2. Three Logical Roles and Replication Semantics

LOCUS separates every file operation (`open`, `create`, `read`, `write`, `commit`, `close`, `unlink`) across three logical site roles:

| Role                                   | Responsibility                                                                                                                         |
| -------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| **US (Using Site)**                    | Hosts the client process; operates strictly on logical pages rather than raw disk blocks.                                              |
| **CSS (Current Synchronization Site)** | Coordinates all `open` requests for a file group, enforcing synchronization policy and selecting the most efficient available replica. |
| **SS (Storage Site)**                  | Holds a physical copy of the file and commits updates via shadow pages.                                                                |

### Key Storage & Availability Mechanisms

- **Directory-Granularity Replication**: Because directories experience high read-to-write ratios and naming resolution traverses them constantly, LOCUS replicates directories at whole-directory granularity (rather than per-entry).
- **Shadow-Page Atomic Commit**: Because Unix workloads frequently overwrite entire files and shadow paging simplifies atomic commit/abort, LOCUS commits file changes via shadow pages; background propagation updates other replicas while CSS preserves a mutually consistent view.
- **Partitioned Operation & Dynamic Merge**: LOCUS permits continued operation inside network partitions (so long as a copy is reachable) and provides dynamic merge reconciliation when partitions heal, alongside nested transactions for high reliability.

## 3. Lasting Systems Takeaways

1. **Separating synchronization coordination (CSS) from data storage (SS) and client page access (US)** foreshadowed modern metadata-server architectures (GFS, Ceph, HDFS) where a coordinator selects optimal replicas without proxying bulk data.
2. **Whole-directory replication optimizes path-lookup locality**: replicating read-heavy namespace metadata avoids remote RPC stalls on every `open()`.
3. **Network transparency has an irreducible latency boundary**: even at 2x local page CPU cost, remote `open()` amplification requires caching and locality-aware placement.

- **Primary Source**: B. Walker, G. Popek, R. English, C. Kline, & G. Thiel, _The LOCUS Distributed Operating System_, Proceedings of the 9th ACM Symposium on Operating Systems Principles (SOSP 1983), pp. 49-70, https://www.cs.princeton.edu/courses/archive/fall03/cs518/papers/locus.pdf
  | Role | Responsibility |
  | --- | --- |
  | **US (Using Site)** | Hosts the client process; operates strictly on logical pages rather than raw disk blocks. |
  | **SS (Storage Site)** | Holds a physical copy of the file and commits updates via shadow pages. |

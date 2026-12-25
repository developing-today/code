# Research Supplement: Cheriton (1988) -- The V Distributed System

- **Batch**: `21513-b396` (Track A, cells `A526-A528`)
- **Primary Sources**:
  - D. R. Cheriton, "The V Distributed System," _Communications of the ACM_, vol. 31, no. 3, pp. 314-333, March 1988 (DOI: <https://doi.org/10.1145/42392.42400>)
  - University of Wisconsin-Madison CS mirror PDF: <https://research.cs.wisc.edu/areas/os/Qual/papers/v-kernel.pdf>
  - Semantic Scholar record: <https://www.semanticscholar.org/paper/The-V-distributed-system-Cheriton/06e8ce01455933090c8875f8dfea5bc2d411243d>

## 1. Distributed Microkernel Architecture

Developed at Stanford University for clusters of workstations connected by a high-performance local network, V is structured into four layers:

- **Distributed Kernel**: A relatively small kernel running on each network node; separate kernel copies cooperate to present a single-system abstraction of processes in address spaces communicating through a base set of IPC primitives, keeping machine boundaries largely transparent at the process level.
- **Service Modules**: Value-added servers built atop kernel primitives (for example, the V file server implementing a UNIX-like filesystem over raw disk access).
- **Run-Time Libraries & Commands**: Conventional language/OS interfaces (such as C `stdio` and Pascal I/O) allowing programs from non-distributed systems to be ported with little or no source modification by relinking against V libraries.

## 2. Low-Latency IPC, Process Groups, and Remote Execution

- **Request-Response IPC**: V prioritizes low network latency with a lightweight request-response IPC protocol, exploiting processor registers for fast local and network message passing.
- **Process Groups**: V introduces first-class process groups identified from the same ID space as process identifiers; a group can span any number of hosts, and a single process can belong to multiple groups, supporting multicast and replicated services.
- **Preemptable Remote Execution**: Idle workstations operate as a shared pool of processors without interfering with local workstation owners.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the paper URLs resolve.

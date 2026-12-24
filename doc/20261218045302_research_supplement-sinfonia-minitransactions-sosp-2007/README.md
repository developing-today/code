# Sinfonia: A New Paradigm for Building Scalable Distributed Systems (SOSP 2007)

Refs #21513, #18437, #20785

## Primary Sources

- [Sinfonia SOSP 2007 Presentation (Aguilera, SIGOPS)](https://www.sigops.org/s/conferences/sosp/2007/talks/sosp064-aguilera.pdf)
- [Google Research Publication Record: Aguilera, Merchant, Shah, Veitch, Karamanolis, SOSP 2007, pp. 159-174](https://research.google/pubs/sinfonia-a-new-paradigm-for-building-scalable-distributed-systems-2/)

## Core Paradigm

Sinfonia (HP Labs / VMware, SOSP 2007) recasts the problem of designing fault-tolerant distributed infrastructure protocols (cluster file systems, lock managers, group communication services) into designing shared data structures over a distributed data-sharing service.

- **Memory nodes**: Data is stored across memory nodes, each exporting a flat, linear, unstructured byte address space (no schema or file-system hierarchy imposed by Sinfonia).
- **Minitransactions**: Lightweight, short-lived ACID transactions over unstructured address ranges across multiple memory nodes, structured around compare items (for optimistic cache validation / conditional checks), read items, and write items.

## Streamlined Two-Phase Commit & Fault Tolerance

- **Coordinator crash resilience**: Application nodes sit outside Sinfonia's control and may crash permanently, so standard blocking 2PC can stall forever while 3PC is too expensive. Sinfonia uses a streamlined 2PC where a transaction is committed if and only if all participant memory nodes log a "yes" vote (shifting commit determination to participants and piggybacking execution onto phase 1 to minimize network round-trips).
- **Memory node replication**: Memory nodes can be mirrored for higher availability, and Sinfonia supports transactionally consistent full backups and configurable fault-tolerance trade-offs.

## Case Studies & Trade-Offs

- **`SinfoniaFS`**: A fault-tolerant, scalable cluster file system exporting an NFS interface where each NFS operation executes as a single minitransaction (validate cached metadata via compare items, then apply modifications via write items).
- **`SinfoniaGCS`**: A totally ordered group communication service where each member maintains a private queue in Sinfonia; broadcasts copy messages to queues and thread them into global order, while membership joins/leaves acquire a lease, update the member list, and release the lease.
- **Trade-offs**: Minitransactions eliminate custom distributed protocol and timeout bugs and provide a single transaction log for debugging, but the flat linear address space requires developers to lay out data structures carefully to avoid contention (direct compare-and-swap maps cleanly, whereas increments require optimistic caching and retry).

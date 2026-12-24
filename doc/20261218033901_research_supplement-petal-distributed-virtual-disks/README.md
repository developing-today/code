# Petal: Distributed Virtual Disks (Lee & Thekkath, ASPLOS 1996)

Refs #21513, #18437, #20785

## Primary Sources

- [Petal: Distributed Virtual Disks (ASPLOS 1996 PDF)](https://read.seas.harvard.edu/~kohler/class/aosref/lee96petal.pdf)
- [DBLP Record: Lee & Thekkath, ASPLOS 1996, pp. 84-92](https://dblp.org/rec/conf/asplos/LeeT96)

## Architecture & Abstraction

Petal (DEC Systems Research Center) provides a globally accessible, fault-tolerant, block-level distributed storage layer that presents clients (such as file systems like Frangipani or databases) with a collection of **virtual disks** rather than a high-level distributed file system.

- **Sparse 64-bit address space**: Each virtual disk exposes a large virtual block address space (2^64 bytes) decoupled from the underlying physical servers and drives, allowing transparent capacity expansion and server replacement.
- **Chained declustering**: Replicates data across servers to maintain availability across component failures while balancing load.
- **Global state via Paxos**: Uses a Paxos-based consensus protocol to maintain consistent cluster membership and global configuration state across Petal servers.

## Virtual-to-Physical Address Translation

Petal translates virtual disk addresses to physical disk locations through a three-level mapping hierarchy:

1. **Virtual Disk Directory (`VDir`)**: Maps a virtual disk identifier to its corresponding global map.
2. **Global Map (`GMap`)**: Maps virtual disk offsets to the responsible Petal server(s) and redundancy group.
3. **Physical Map (`PMap`)**: Maintained locally on each server to translate `(virtual disk ID, offset)` pairs to actual local physical disk addresses.

## Online Reconfiguration & Performance

- **Refined reconfiguration**: A naive reconfiguration that flips server mappings for an entire virtual disk before relocating blocks forces nearly every client read to miss and stall until data is moved. Petal's refined reconfiguration algorithm coordinates mapping updates incrementally so clients continue reading and writing during server additions, removals, or failures.
- **Reported prototype performance**: Up to 3,150 I/O requests/sec and 43.1 MB/sec aggregate bandwidth on the 1996 DEC Alpha cluster prototype.

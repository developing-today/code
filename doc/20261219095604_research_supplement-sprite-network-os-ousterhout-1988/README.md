# Research Supplement: The Sprite Network Operating System (Ousterhout et al., 1988)

- **Batch**: `21513-b389` (Track A, cells `A517-A519`)
- **Primary Sources**:
  - J. K. Ousterhout, A. R. Cherenson, F. Douglis, M. N. Nelson, and B. B. Welch, "The Sprite Network Operating System," _IEEE Computer_, Vol. 21, No. 2, February 1988, pp. 23-36 (DOI 10.1109/2.16): <https://www.computer.org/csdl/magazine/co/1988/02/r2023/13rRUwInvDH>
  - Course archive PDF (UCSD CSE 221): <https://cseweb.ucsd.edu/~voelker/cse221/papers/sprite-ieee-computer88.pdf>
  - Course archive PDF (JHU CS 718): <https://www.cs.jhu.edu/~huang/cs718/spring18/readings/sprite.pdf>

## 1. Design Goals and Hardware Drivers

Developed at UC Berkeley for networked Sun-2 and Sun-3 workstations, Sprite targeted three hardware shifts: local-area networks, large physical memories, and multiprocessor workstations. Its core goal was network transparency matching Berkeley Unix semantics so applications behave identically regardless of which workstation executes them or where files and I/O devices reside.

## 2. Core Architectural Mechanisms

1. **Prefix Tables for Namespace Management**: Although the file system is partitioned into administrative _domains_ hosted on separate servers, users see a single unified hierarchy. Each workstation maintains a dynamic _prefix table_ mapping path prefixes to server tokens, simplifying reconfiguration without static per-host mount tables.
2. **Coherent Client and Server File Caching**: Both clients and servers cache file blocks in large physical memories under a server-coordinated cache-consistency protocol, delivering local-memory read/write speeds while preserving single-machine Unix sharing semantics across workstations.
3. **Shared Address Spaces**: Beyond classic Unix `fork` (shared read-only code, private data/stack), Sprite introduced a shared fork allowing parent and child processes to share a heap/data segment (all-or-nothing) alongside kernel sleep/wakeup primitives for multiprocessor synchronization.
4. **Transparent Process Migration (`Proc_Migrate`)**: Idle workstations can host migrated processes (processes sharing a heap migrate together). To preserve complete transparency, Sprite assigns each process a _home machine_ and forwards location-dependent kernel calls back to the home node.
5. **Multithreaded Kernel and Kernel-to-Kernel RPC**: Sprite's kernel uses fine-grained locking for multiprocessors and a kernel-to-kernel RPC facility based on Birrell and Nelson's implicit-acknowledgment protocol (where each request or response implicitly acknowledges the preceding message).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the IEEE Computer and archive PDF URLs resolve.

- J. K. Ousterhout, A. R. Cherenson, F. Douglis, M. N. Nelson, and B. B. Welch, "The Sprite Network Operating System," _IEEE Computer_, Vol. 21, No. 2, February 1988, pp. 23-36 (DOI 10.1109/2.16): <https://www.computer.org/csdl/magazine/co/1988/02/r2023/13rRUwInvDH>

1. **Prefix Tables for Namespace Management**: Although the file system is partitioned into administrative _domains_ hosted on separate servers, users see a single unified hierarchy. Each workstation maintains a dynamic _prefix table_ mapping path prefixes to server tokens, simplifying reconfiguration without static per-host mount tables.
2. **Transparent Process Migration (`Proc_Migrate`)**: Idle workstations can host migrated processes (processes sharing a heap migrate together). To preserve complete transparency, Sprite assigns each process a _home machine_ and forwards location-dependent kernel calls back to the home node.

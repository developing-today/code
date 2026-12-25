# FARSITE: Federated, Available, and Reliable Storage for an Incompletely Trusted Environment (OSDI 2002)

- **Track / Cells**: Track A (`A445`, `A446`, `A447`)
- **Batch**: `21513-b335` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.usenix.org/conference/osdi-02/farsite-federated-available-and-reliable-storage-incompletely-trusted-environment
- **Authors**: Atul Adya, William J. Bolosky, Miguel Castro, Gerald Cermak, Ronnie Chaiken, John R. Douceur, Jon Howell, Jacob R. Lorch, Marvin Theimer, and Roger P. Wattenhofer (Microsoft Research, OSDI 2002)

## 1. System Model and Trust Architecture

FARSITE presents the logical abstraction of a single centralized file server while running physically across a fleet of untrusted desktop workstations.

- **Availability and reliability**: Achieved via randomized replicated storage of encrypted file content across independent machines.
- **Confidentiality and integrity**: File contents are protected cryptographically, while directory metadata and file integrity are maintained by Byzantine-fault-tolerant (BFT) directory groups.
- **Scalable namespace delegation**: When a directory group of `RD` replicas becomes overloaded, a BFT quorum of at least `ceil((2 * RD + 1) / 3)` members signs a delegation certificate transferring part of its namespace subtree to another directory group, discovered by clients via distributed hints.

## 2. Four-Class Lease Protocol for Consistency

To avoid routing every local read/write through BFT consensus while preserving single-writer/multi-reader semantics, directory groups loan post-hoc-verifiable control to clients through four lease classes:

1. **Content leases**: Read/write or read-only leases governing file data consistency and preventing stale reads.
2. **Name leases**: Govern filename creation and lookup ownership within a directory.
3. **Mode leases**: Coordinate Windows/POSIX sharing modes (open/deny flags).
4. **Access leases**: Track active file handles so deletion/unlinking waits until open handles close.

## 3. Crash Recovery and Replicated Group Time

- **Append durability**: Appending a new block does not require logging the block payload itself; writing the block and atomically updating the file length and content hash suffices (partially written tail blocks roll back to empty on crash).
- **Replicated time**: Timed operations advance via BFT-replicated member time updates so directory groups trigger lease expirations and scheduled tasks deterministically without relying on a single trusted clock.

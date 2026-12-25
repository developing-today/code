# Research Supplement: Andrew File System (AFS, Howard et al., ACM TOCS 1988)

- **Batch**: `21513-b351` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A466`-`A468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: J. H. Howard, M. L. Kazar, S. G. Menees, D. A. Nichols, M. Satyanarayanan, R. N. Sidebotham, and M. J. West, _Scale and Performance in a Distributed File System_, ACM Transactions on Computer Systems (TOCS), Vol. 6, No. 1, pp. 51-81, February 1988 -- https://dl.acm.org/doi/10.1145/35037.35059

## 1. Vice/Venus Architecture and Whole-File Caching (A466)

The Andrew File System (AFS-2 / Vice-2), built at Carnegie Mellon University to scale to 5,000+ workstations across a unified global namespace (`/afs`), departed sharply from stateless block-level protocols (such as NFSv2) through two core architectural choices:

1. **Trusted Vice Servers vs. Untrusted Venus Client Cache Managers**:
   - **Vice** runs on dedicated file servers storing authoritative files, directories, and access-control lists (directory-level ACLs).
   - **Venus** runs on each client workstation, intercepting `open()`/`close()` calls via the VFS layer and caching **entire files** (and directories) on the workstation's local disk.
   - Once a file is cached in Venus, all `read()` and `write()` system calls hit the local disk directly at local filesystem speed with **zero network RPCs**.
2. **Volume Abstraction**:
   - Files are grouped into administrative **volumes** (smaller than a disk partition, typically one user home directory or project tree) supporting per-volume quotas, copy-on-write read-only clones for widely shared binaries, atomic backup snapshots, and live migration across Vice servers without changing pathnames.

## 2. Callbacks, Close-to-Open Consistency, and Scaling Gains (A467)

- **From Polling (AFS-1) to Server Callbacks (AFS-2)**:
  - In AFS-1, Venus contacted Vice on every `open()` (`TestAuth`) to check whether a cached file's timestamp had changed; this made Vice CPU utilization the primary scalability bottleneck (~10-15 active clients per server).
  - In AFS-2, Vice grants a **callback promise** when serving a file: Vice promises to notify Venus (`BreakCallback` RPC) if another client modifies that file. While a callback is valid, Venus serves repeated `open()` calls **without contacting Vice at all**.
  - Because most files in Unix workloads are read-mostly and rarely write-shared, callbacks cut server CPU load and RPC traffic dramatically, enabling ~50+ active Andrew-benchmark clients per Vice server (roughly 3x-5x the client-to-server ratio of NFSv2 and AFS-1).
- **Close-to-Open Consistency Semantics**:
  - Local writes remain private to the writing workstation until `close()`, at which point Venus flushes the entire modified file back to Vice; Vice breaks outstanding callbacks on all other caching clients.
  - Concurrent writers follow **last-closer-wins** semantics at whole-file granularity (no byte-range write interleaving across clients).
  - Clients with already-open file descriptors continue reading their cached snapshot until they re-`open()` the file after the callback break.

## 3. Failure Recovery and Spec-Gen Invariants (A468)

- **Callback State Recovery**: Callback promises are soft state held in Vice memory; if a Vice server restarts or a network partition occurs, clients detect server epoch change / lease expiration and re-validate cached entries before reuse.
- **Directory-Level Path Resolution**: Moving pathname traversal from Vice into Venus (caching directories and resolving components locally using 96-bit `Fid = (VolumeId, VnodeId, Uniquifier)`) eliminated the other major Vice CPU bottleneck.
- **Distributed Cache Protocol Test Targets**:
  1. Verify a second `open()` on an unmodified file with a live callback triggers zero `FetchStatus` / `TestAuth` RPCs to Vice.
  2. Verify `write()` on Client A is invisible to Client B until Client A executes `close()`, at which point Vice issues `BreakCallback` to Client B.
  3. Verify Client B's subsequent `open()` after `BreakCallback` fetches the new version from Vice, whereas an already-open descriptor on Client B continues reading its prior snapshot.
  4. Verify Vice restart invalidates all prior client callbacks and forces revalidation on next `open()`.
- **Primary Source**: J. H. Howard, M. L. Kazar, S. G. Menees, D. A. Nichols, M. Satyanarayanan, R. N. Sidebotham, and M. J. West, *Scale and Performance in a Distributed File System*, ACM Transactions on Computer Systems (TOCS), Vol. 6, No. 1, pp. 51-81, February 1988 -- https://dl.acm.org/doi/10.1145/35037.35059

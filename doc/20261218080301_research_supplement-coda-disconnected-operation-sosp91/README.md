# Disconnected Operation in the Coda File System (SOSP 1991 / TOCS 1992)

- **Track / Cells**: Track A (`A448`, `A449`, `A450`)
- **Primary Sources**:
  - J. J. Kistler and M. Satyanarayanan, "Disconnected Operation in the Coda File System," _Proceedings of the 13th ACM SOSP_ (Nov. 1991) and _ACM Transactions on Computer Systems_ 10(1), pp. 3-25 (Feb. 1992): https://web.eecs.umich.edu/~prabal/teaching/eecs582-w13/readings/coda.pdf
  - DBLP bibliographic record: https://dblp.org/pid/12/56

## Architectural Summary

Coda extends the Andrew File System (AFS) client-server architecture to preserve high availability across both server failures and voluntary or involuntary client disconnection (such as portable workstations detached from the network). Coda pairs **server replication** (first-class replicas on trusted Vice servers) with **disconnected operation** on untrusted client caches (second-class replicas managed by the user-level **Venus** cache manager).

### 1. Client Structure and Venus State Machine

- **Vnode / MiniCache / Venus split**: Application system calls traverse the kernel Vnode interface into the kernel **MiniCache**. Cache hits return immediately; misses upcall to the user-level **Venus** daemon, keeping complex cache and replication logic portable and debuggable outside the kernel.
- **Volume granularity**: The shared Unix namespace is partitioned into subtrees called **volumes**, mapped to a Volume Storage Group (VSG). The reachable subset of servers at any moment is the Accessible Volume Storage Group (AVSG).
- **Three Venus states**:
  1. **Hoarding**: Normal connected operation. Venus uses callback-based whole-file caching and actively hoards user-prioritized and recently referenced files in anticipation of disconnection, balancing connected performance against disconnected survival.
  2. **Emulation**: Entered when the AVSG becomes empty. Venus serves requests strictly from local non-volatile storage, acting as a pseudo-server and recording all mutating operations in a persistent **Client Modification Log (CML)**.
  3. **Reintegration**: Entered upon reconnection to an AVSG member. Venus replays the compacted CML to the servers, synchronizes its cache with the AVSG, and returns to Hoarding.

### 2. Optimistic vs. Pessimistic Replica Control

- **Optimistic choice**: Rather than using pessimistic locks or leases (which block writes during partitions or expire and revoke access while disconnected), Coda adopts **optimistic replica control** for disconnected clients. Reads and writes proceed locally during emulation, and conflicts are detected and resolved upon reintegration.
- **Trust model**: Servers remain trusted while clients are untrusted; therefore, servers validate every replayed CML update during reintegration.
- **Conflict handling**: Because empirical Unix workloads exhibit low write-sharing across users, most reintegrations succeed transparently; conflicting updates are flagged for manual or application-specific repair rather than silently overwritten.

## Design Implications for Local-First & Distributed Storage

- **Whole-file caching + callback promises** reduce metadata chatter while connected and provide a clean unit of offline availability, at the cost of cache-miss stalls on unhoarded files and local disk exhaustion risk during long disconnections.
- **Persistent operation logging (CML) with log optimization** (e.g., superseding repeated stores to the same file or canceling create-then-unlink pairs) minimizes replay bandwidth and server load on reconnection.
- **Weak connectivity extensions**: Later Coda work added a **write-disconnected** state using rapid cache validation and trickle reintegration to bridge low-bandwidth links without full disconnection.
  - J. J. Kistler and M. Satyanarayanan, "Disconnected Operation in the Coda File System," _Proceedings of the 13th ACM SOSP_ (Nov. 1991) and _ACM Transactions on Computer Systems_ 10(1), pp. 3-25 (Feb. 1992): https://web.eecs.umich.edu/~prabal/teaching/eecs582-w13/readings/coda.pdf

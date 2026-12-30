# Research Supplement: Lampson & Sturgis (1979) Crash Recovery in a Distributed Data Storage System

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track A (`A691-A693`)
- **Batch**: `21513-b520` (`code-producer-seat`)
- **Canonical Sources**:
  - Butler W. Lampson and Howard E. Sturgis, "Crash Recovery in a Distributed Data Storage System", Xerox Palo Alto Research Center (1979): https://www.microsoft.com/en-us/research/publication/crash-recovery-in-a-distributed-data-storage-system/
  - Butler W. Lampson, "Atomic Transactions", Chapter 11 in Distributed Systems -- Architecture and Implementation (Springer LNCS 105, 1981): https://link.springer.com/chapter/10.1007/3-540-10571-9_11

## Overview

Lampson and Sturgis (1979) introduced the foundational fault model and layered architecture for atomic transactions across unreliable disks and distributed servers. Their paper formalized **stable storage** built from imperfect physical storage, **intentions lists** for idempotent redo recovery, and a **two-phase commit** coordinator protocol that preserves all-or-nothing atomicity across independent storage servers despite crashes and message loss.

## Layered Storage and Failure Model

1. **Failure Taxonomy**: Distinguishes _desired_ events (normal reads/writes), _expected_ errors (bad sectors, lost messages, processor crashes that lose volatile memory), and _undesired_ disasters (uncorrelated simultaneous decay of mirrored media).
2. **Careful Storage**: Wraps raw disk pages with read-after-write verification and retry loops to detect transient write faults.
3. **Stable Storage**: Pairs two careful pages (`P1`, `P2`) on independent failure domains. A `StablePut` writes `P1`, verifies it, then writes `P2`. A crash during `StablePut` leaves at least one intact copy (either old or new), enabling a `Cleanup` procedure to restore consistency and providing atomic single-page updates.

## Atomic Transactions and Intentions Lists

- **Intentions List**: Rather than mutating target pages in place before commit, a worker records intended writes in a durable intentions list stored in stable storage.
- **Idempotence (`CarryOut`)**: Applying an intentions list is idempotent; if a server crashes mid-application, recovery replays the intentions list from the beginning and reaches the identical final state before erasing the list.
- **Distributed Commit**: A coordinator collects `Prepared` votes once every participant has durably written its intentions list to stable storage. After writing its own durable `Committed` record, the coordinator drives `CarryOut` across workers until acknowledged; any crash prior to the durable `Committed` decision aborts cleanly by discarding intentions lists.
